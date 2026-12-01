use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use tokio::sync::{mpsc, oneshot, Semaphore};

use crate::{migrations, niches, Result, StorageError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbOptions {
    pub cache_mib: u32,
    pub read_connections: u32,
    pub write_queue_capacity: usize,
    /// Upper bound on the summed weight (≈ records) of operations grouped into
    /// one write transaction.
    pub batch_weight: usize,
}

impl Default for DbOptions {
    fn default() -> Self {
        DbOptions {
            cache_mib: 16,
            read_connections: 3,
            write_queue_capacity: 1000,
            batch_weight: 250,
        }
    }
}

type Finisher = Box<dyn FnOnce(Option<String>) + Send>;
/// Receives the writer connection, or the error that prevented the operation
/// from running (failed `BEGIN`/`SAVEPOINT`), so every caller gets a real reply.
type WriteFn = Box<dyn FnOnce(std::result::Result<&Connection, &str>) -> (bool, Finisher) + Send>;

enum Message {
    Op { weight: usize, run: WriteFn },
    Checkpoint(oneshot::Sender<Result<()>>),
    Shutdown,
}

#[derive(Debug, Default)]
pub struct WriterStatsInner {
    ops: AtomicU64,
    records: AtomicU64,
    commits: AtomicU64,
    failed_ops: AtomicU64,
    busy_micros: AtomicU64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WriterStats {
    pub ops: u64,
    pub records: u64,
    pub commits: u64,
    pub failed_ops: u64,
    pub busy_ms: u64,
    pub queue_len: usize,
    pub queue_capacity: usize,
}

struct ReadPool {
    conns: Mutex<Vec<Connection>>,
    permits: Arc<Semaphore>,
}

struct Inner {
    path: PathBuf,
    options: DbOptions,
    tx: mpsc::Sender<Message>,
    readers: ReadPool,
    stats: Arc<WriterStatsInner>,
    writer: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Drop for Inner {
    /// The last handle releases the writer connection so the file can be
    /// reopened. Prefer [`Database::close`] from async code; this path exists
    /// for tests and forgotten shutdowns.
    fn drop(&mut self) {
        let (closed, _) = mpsc::channel(1);
        drop(std::mem::replace(&mut self.tx, closed));
        let handle = self
            .writer
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        // A write closure could own the last handle; never join from inside
        // the writer thread itself.
        let Some(h) = handle.filter(|h| h.thread().id() != std::thread::current().id()) else {
            return;
        };
        // Joining on a Tokio worker stalls the runtime (the writer may itself
        // be waiting on work scheduled onto that runtime). Park the join on a
        // dedicated thread and wait for it there instead.
        if tokio::runtime::Handle::try_current().is_ok() {
            let done = std::sync::mpsc::channel();
            let (tx, rx) = done;
            let _ = std::thread::Builder::new()
                .name("ynh-db-join".into())
                .spawn(move || {
                    let _ = h.join();
                    let _ = tx.send(());
                });
            let _ = rx.recv_timeout(Duration::from_secs(30));
        } else {
            let _ = h.join();
        }
    }
}

/// Cheap-to-clone handle to the database.
#[derive(Clone)]
pub struct Database {
    inner: Arc<Inner>,
}

fn apply_common_pragmas(conn: &Connection, cache_mib: u32) -> Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.execute_batch(&format!(
        "PRAGMA foreign_keys = ON;
         PRAGMA cache_size = -{};
         PRAGMA temp_store = FILE;
         PRAGMA mmap_size = 0;",
        u64::from(cache_mib.max(1)) * 1024
    ))?;
    conn.set_prepared_statement_cache_capacity(64);
    Ok(())
}

impl Database {
    /// Opens (creating if needed) the database, runs migrations, seeds built-in
    /// niches and starts the writer thread.
    pub fn open(path: impl AsRef<Path>, options: DbOptions) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let mut writer = Connection::open(&path)?;
        let mode: String = writer.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            tracing::warn!(mode, "SQLite WAL mode unavailable; falling back");
        }
        apply_common_pragmas(&writer, options.cache_mib)?;
        writer.execute_batch(
            "PRAGMA synchronous = NORMAL;
             PRAGMA journal_size_limit = 67108864;
             PRAGMA wal_autocheckpoint = 1000;",
        )?;
        migrations::migrate(&mut writer)?;
        niches::seed_builtin(&writer)?;

        let mut conns = Vec::new();
        for _ in 0..options.read_connections.max(1) {
            conns.push(open_reader(&path, options.cache_mib)?);
        }

        let (tx, rx) = mpsc::channel(options.write_queue_capacity.max(1));
        let stats = Arc::new(WriterStatsInner::default());
        let thread_stats = stats.clone();
        let batch_weight = options.batch_weight.max(1);
        let handle = std::thread::Builder::new()
            .name("ynh-db-writer".into())
            .spawn(move || writer_loop(writer, rx, batch_weight, thread_stats))?;

        Ok(Database {
            inner: Arc::new(Inner {
                path,
                readers: ReadPool {
                    permits: Arc::new(Semaphore::new(conns.len())),
                    conns: Mutex::new(conns),
                },
                options,
                tx,
                stats,
                writer: Mutex::new(Some(handle)),
            }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    pub fn options(&self) -> &DbOptions {
        &self.inner.options
    }

    /// Opens a dedicated read-only connection (e.g. for long-running exports) that
    /// does not occupy a pooled reader.
    pub fn open_dedicated_reader(&self) -> Result<Connection> {
        open_reader(&self.inner.path, self.inner.options.cache_mib)
    }

    /// Runs `f` inside the writer's transaction (isolated by a savepoint).
    /// `weight` approximates the number of records written and drives batching.
    /// Awaiting the send provides backpressure when the queue is full.
    pub async fn write<T, F>(&self, weight: usize, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    {
        let (reply_tx, reply_rx) = oneshot::channel::<Result<T>>();
        let run: WriteFn = Box::new(move |conn| {
            let result = match conn {
                Ok(conn) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(conn)))
                    .unwrap_or_else(|_| Err(StorageError::Task("write operation panicked".into()))),
                Err(e) => Err(StorageError::Commit(e.to_string())),
            };
            let ok = result.is_ok();
            let finisher: Finisher = Box::new(move |commit_error| {
                let _ = reply_tx.send(match commit_error {
                    Some(e) => Err(StorageError::Commit(e)),
                    None => result,
                });
            });
            (ok, finisher)
        });
        self.inner
            .tx
            .send(Message::Op {
                weight: weight.max(1),
                run,
            })
            .await
            .map_err(|_| StorageError::WriterClosed)?;
        reply_rx.await.map_err(|_| StorageError::WriterClosed)?
    }

    /// Runs a read-only query on a pooled connection on the blocking thread pool.
    pub async fn read<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    {
        let permit = self
            .inner
            .readers
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| StorageError::WriterClosed)?;
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || {
            let conn = inner
                .readers
                .conns
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pop()
                .ok_or_else(|| StorageError::Task("reader pool empty".into()))?;
            struct Return<'a> {
                pool: &'a ReadPool,
                conn: Option<Connection>,
            }
            impl Drop for Return<'_> {
                fn drop(&mut self) {
                    if let Some(c) = self.conn.take() {
                        self.pool
                            .conns
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(c);
                    }
                }
            }
            let guard = Return {
                pool: &inner.readers,
                conn: Some(conn),
            };
            let result = f(guard.conn.as_ref().expect("connection present"));
            drop(guard);
            drop(permit);
            result
        })
        .await
        .map_err(|e| StorageError::Task(e.to_string()))?
    }

    /// Requests a passive WAL checkpoint from the writer thread.
    pub async fn checkpoint(&self) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.inner
            .tx
            .send(Message::Checkpoint(tx))
            .await
            .map_err(|_| StorageError::WriterClosed)?;
        rx.await.map_err(|_| StorageError::WriterClosed)?
    }

    pub fn writer_stats(&self) -> WriterStats {
        let s = &self.inner.stats;
        let cap = self.inner.tx.max_capacity();
        WriterStats {
            ops: s.ops.load(Ordering::Relaxed),
            records: s.records.load(Ordering::Relaxed),
            commits: s.commits.load(Ordering::Relaxed),
            failed_ops: s.failed_ops.load(Ordering::Relaxed),
            busy_ms: s.busy_micros.load(Ordering::Relaxed) / 1000,
            queue_len: cap - self.inner.tx.capacity(),
            queue_capacity: cap,
        }
    }

    /// Flushes queued writes, checkpoints the WAL and stops the writer thread.
    /// Later writes fail with `WriterClosed`.
    pub async fn close(&self) {
        let _ = self.inner.tx.send(Message::Shutdown).await;
        let handle = self
            .inner
            .writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(h) = handle {
            let _ = tokio::task::spawn_blocking(move || h.join()).await;
        }
    }
}

fn open_reader(path: &Path, cache_mib: u32) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI,
    )?;
    apply_common_pragmas(&conn, cache_mib)?;
    conn.execute_batch("PRAGMA query_only = ON;")?;
    Ok(conn)
}

fn writer_loop(
    conn: Connection,
    mut rx: mpsc::Receiver<Message>,
    batch_weight: usize,
    stats: Arc<WriterStatsInner>,
) {
    let mut last_checkpoint = Instant::now();
    let mut pending: Option<Message> = None;
    loop {
        let first = match pending.take() {
            Some(m) => m,
            None => match rx.blocking_recv() {
                Some(m) => m,
                None => break,
            },
        };
        let mut batch: Vec<(usize, WriteFn)> = Vec::new();
        let mut weight = 0usize;
        match first {
            Message::Checkpoint(reply) => {
                let _ = reply.send(checkpoint(&conn, "PASSIVE"));
                last_checkpoint = Instant::now();
                continue;
            }
            Message::Shutdown => break,
            Message::Op { weight: w, run } => {
                weight += w;
                batch.push((w, run));
            }
        }
        while weight < batch_weight {
            match rx.try_recv() {
                Ok(Message::Op { weight: w, run }) => {
                    weight += w;
                    batch.push((w, run));
                }
                Ok(other) => {
                    pending = Some(other);
                    break;
                }
                Err(_) => break,
            }
        }
        let started = Instant::now();
        run_batch(&conn, batch, &stats);
        stats
            .busy_micros
            .fetch_add(started.elapsed().as_micros() as u64, Ordering::Relaxed);

        if rx.is_empty() && last_checkpoint.elapsed() > Duration::from_secs(30) {
            if let Err(e) = checkpoint(&conn, "PASSIVE") {
                tracing::warn!(error = %e, "WAL checkpoint failed");
            }
            last_checkpoint = Instant::now();
        }
    }
    // optimize may write statistics, so it runs before the final checkpoint.
    let _ = conn.execute_batch("PRAGMA optimize;");
    if let Err(e) = checkpoint(&conn, "TRUNCATE") {
        tracing::warn!(error = %e, "final WAL checkpoint failed");
    }
    tracing::info!("database writer stopped");
}

fn checkpoint(conn: &Connection, mode: &str) -> Result<()> {
    conn.query_row(&format!("PRAGMA wal_checkpoint({mode})"), [], |_| Ok(()))?;
    Ok(())
}

fn run_batch(conn: &Connection, batch: Vec<(usize, WriteFn)>, stats: &WriterStatsInner) {
    let mut finishers: Vec<Finisher> = Vec::with_capacity(batch.len());
    if let Err(e) = conn.execute_batch("BEGIN IMMEDIATE") {
        let msg = e.to_string();
        stats
            .failed_ops
            .fetch_add(batch.len() as u64, Ordering::Relaxed);
        for (_, run) in batch {
            let (_, fin) = run(Err(&msg));
            fin(None);
        }
        return;
    }
    let mut records = 0u64;
    for (w, run) in batch {
        if let Err(e) = conn.execute_batch("SAVEPOINT op") {
            stats.failed_ops.fetch_add(1, Ordering::Relaxed);
            let (_, fin) = run(Err(&e.to_string()));
            finishers.push(fin);
            continue;
        }
        let (ok, fin) = run(Ok(conn));
        if ok {
            let _ = conn.execute_batch("RELEASE op");
            records += w as u64;
        } else {
            stats.failed_ops.fetch_add(1, Ordering::Relaxed);
            let _ = conn.execute_batch("ROLLBACK TO op; RELEASE op");
        }
        finishers.push(fin);
    }
    let commit_error = conn.execute_batch("COMMIT").err().map(|e| {
        let _ = conn.execute_batch("ROLLBACK");
        e.to_string()
    });
    if commit_error.is_none() {
        stats.commits.fetch_add(1, Ordering::Relaxed);
        stats.records.fetch_add(records, Ordering::Relaxed);
    }
    stats
        .ops
        .fetch_add(finishers.len() as u64, Ordering::Relaxed);
    for fin in finishers {
        fin(commit_error.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn write_and_read_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("t.db"), DbOptions::default()).unwrap();
        db.write(1, |c| {
            c.execute(
                "INSERT INTO application_settings(key, value, updated_at) VALUES ('a', '1', 0)",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
        let v: String = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT value FROM application_settings WHERE key='a'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .await
            .unwrap();
        assert_eq!(v, "1");
    }

    #[tokio::test]
    async fn failed_op_does_not_affect_batch_neighbours() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("t.db"), DbOptions::default()).unwrap();
        let mut handles = Vec::new();
        for i in 0..50 {
            let db = db.clone();
            handles.push(tokio::spawn(async move {
                db.write(1, move |c| {
                    c.execute(
                        "INSERT INTO application_settings(key, value, updated_at) VALUES (?1, 'x', 0)",
                        [format!("k{i}")],
                    )?;
                    if i % 10 == 0 {
                        return Err(StorageError::Invalid("boom".into()));
                    }
                    Ok(())
                })
                .await
            }));
        }
        let mut failures = 0;
        for h in handles {
            if h.await.unwrap().is_err() {
                failures += 1;
            }
        }
        assert_eq!(failures, 5);
        let n: i64 = db
            .read(|c| {
                Ok(
                    c.query_row("SELECT COUNT(*) FROM application_settings", [], |r| {
                        r.get(0)
                    })?,
                )
            })
            .await
            .unwrap();
        assert_eq!(n, 45);
        assert!(db.writer_stats().commits >= 1);
        db.checkpoint().await.unwrap();
        db.close().await;
        assert!(matches!(
            db.write(1, |_| Ok(())).await,
            Err(StorageError::WriterClosed)
        ));
    }

    #[tokio::test]
    async fn panicking_write_reports_an_error_and_spares_its_batch() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("t.db"), DbOptions::default()).unwrap();
        let mut handles = Vec::new();
        for i in 0..20 {
            let db = db.clone();
            handles.push(tokio::spawn(async move {
                db.write(1, move |c| {
                    c.execute(
                        "INSERT INTO application_settings(key, value, updated_at) VALUES (?1, 'x', 0)",
                        [format!("p{i}")],
                    )?;
                    assert!(i != 7, "simulated bug");
                    Ok(())
                })
                .await
            }));
        }
        let mut panicked = 0;
        for h in handles {
            match h.await.unwrap() {
                Ok(()) => {}
                Err(StorageError::Task(m)) if m.contains("panicked") => panicked += 1,
                Err(e) => panic!("unexpected error: {e}"),
            }
        }
        assert_eq!(panicked, 1);
        let n: i64 = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT COUNT(*) FROM application_settings WHERE key LIKE 'p%'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .await
            .unwrap();
        assert_eq!(n, 19, "the panicking op is rolled back to its savepoint");
        db.write(1, |_| Ok(())).await.expect("writer still alive");
    }

    #[tokio::test]
    async fn readers_are_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("t.db"), DbOptions::default()).unwrap();
        let r = db.read(|c| Ok(c.execute("DELETE FROM niches", [])?)).await;
        assert!(r.is_err());
    }

    #[test]
    fn reopen_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        drop(Database::open(&path, DbOptions::default()).unwrap());
        let db = Database::open(&path, DbOptions::default()).unwrap();
        let conn = db.open_dedicated_reader().unwrap();
        assert_eq!(
            migrations::current_version(&conn).unwrap(),
            migrations::latest_version()
        );
    }

    #[test]
    fn dropping_last_handle_releases_the_writer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        for _ in 0..20 {
            let db = Database::open(&path, DbOptions::default()).unwrap();
            drop(db.clone());
            drop(db);
            let conn = Connection::open(&path).unwrap();
            conn.busy_timeout(Duration::ZERO).unwrap();
            conn.execute_batch("BEGIN EXCLUSIVE; COMMIT;").unwrap();
        }
    }
}
