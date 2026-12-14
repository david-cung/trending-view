//! Storage benchmark CLI.
//!
//! ```text
//! cargo run --release -p ynh-storage --bin ynh-bench -- \
//!     --db /tmp/bench.db --channels 1000000 --videos-per-channel 2 --batch 5000
//! ```
//!
//! Generates a deterministic synthetic dataset (resumable: existing rows are
//! skipped by uniqueness constraints) and reports insert throughput, database
//! size and query latency percentiles as JSON. Run under `/usr/bin/time -l`
//! (macOS) or `/usr/bin/time -v` (Linux) to capture peak RSS.

use std::time::Instant;

use ynh_storage::analytics::AnalysisSource;
use ynh_storage::query::{
    query_channels, query_videos, ChannelQuery, ChannelSort, VideoQuery, VideoSort,
};
use ynh_storage::{maintenance, synthetic, Database, DbOptions};

struct Args {
    db: String,
    channels: u64,
    videos_per_channel: u64,
    batch: u64,
    iterations: usize,
    load_cache_mib: u32,
    skip_generate: bool,
}

fn parse_args() -> Args {
    let mut a = Args {
        db: "bench.db".into(),
        channels: 100_000,
        videos_per_channel: 2,
        batch: 5000,
        iterations: 50,
        load_cache_mib: 256,
        skip_generate: false,
    };
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < argv.len() {
        let val = argv.get(i + 1).cloned().unwrap_or_default();
        match argv[i].as_str() {
            "--db" => a.db = val,
            "--channels" => a.channels = val.parse().expect("--channels"),
            "--videos-per-channel" => {
                a.videos_per_channel = val.parse().expect("--videos-per-channel")
            }
            "--batch" => a.batch = val.parse().expect("--batch"),
            "--iterations" => a.iterations = val.parse().expect("--iterations"),
            "--load-cache-mib" => a.load_cache_mib = val.parse().expect("--load-cache-mib"),
            "--skip-generate" => {
                a.skip_generate = true;
                i += 1;
                continue;
            }
            other => panic!("unknown argument {other}"),
        }
        i += 2;
    }
    a
}

fn percentiles(mut samples: Vec<f64>) -> serde_json::Value {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pick = |p: f64| samples[((samples.len() as f64 - 1.0) * p).round() as usize];
    serde_json::json!({
        "p50_ms": pick(0.50),
        "p95_ms": pick(0.95),
        "max_ms": pick(1.0),
        "n": samples.len(),
    })
}

fn time<F: FnMut()>(iterations: usize, mut f: F) -> serde_json::Value {
    f(); // warm-up
    let samples = (0..iterations)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    percentiles(samples)
}

/// Times `f` and records the JSON byte size of one result (IPC-shaped payload).
fn time_with_payload<T, F>(iterations: usize, mut f: F) -> serde_json::Value
where
    T: serde::Serialize,
    F: FnMut() -> T,
{
    let sample = f();
    let payload_bytes = serde_json::to_vec(&sample).map(|b| b.len()).unwrap_or(0);
    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let t = Instant::now();
        let _ = f();
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let mut out = percentiles(samples);
    if let serde_json::Value::Object(map) = &mut out {
        map.insert("payload_bytes".into(), serde_json::json!(payload_bytes));
    }
    out
}

fn main() {
    let args = parse_args();
    // Opening through Database runs migrations exactly like the app does.
    let db = Database::open(&args.db, DbOptions::default()).expect("open database");
    let path = db.path().to_path_buf();
    drop(db);

    let mut report = serde_json::Map::new();
    if !args.skip_generate {
        // Bulk loading only: a larger page cache keeps index pages resident
        // while inserting millions of rows. Queries below use app settings.
        let mut conn = rusqlite::Connection::open(&path).expect("open writer");
        conn.execute_batch(&format!(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-{};",
            u64::from(args.load_cache_mib) * 1024
        ))
        .unwrap();
        let existing: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM channels WHERE source = 'synthetic'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap() as u64;
        let todo = args.channels.saturating_sub(existing);
        let step = (args.channels / 20).max(1);
        let mut next_report = step;
        let gen = synthetic::generate(
            &mut conn,
            existing,
            todo,
            args.videos_per_channel,
            args.batch,
            |done| {
                if done >= next_report {
                    eprintln!("generated {done} / {todo} channels");
                    next_report = done + step;
                }
            },
        )
        .expect("generate");
        report.insert("generate".into(), serde_json::to_value(gen).unwrap());
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;")
            .unwrap();
    }

    let unassigned: bool = rusqlite::Connection::open(&path)
        .and_then(|c| {
            c.query_row("SELECT NOT EXISTS(SELECT 1 FROM channel_niches)", [], |r| {
                r.get(0)
            })
        })
        .expect("check niche assignments");
    if !args.skip_generate || unassigned {
        let conn = rusqlite::Connection::open(&path).expect("open writer");
        conn.execute_batch(&format!(
            "PRAGMA foreign_keys=ON; PRAGMA cache_size=-{};",
            u64::from(args.load_cache_mib) * 1024
        ))
        .unwrap();
        let t = Instant::now();
        let assigned = synthetic::assign_niches(&conn).expect("assign niches");
        if assigned > 0 {
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;")
                .unwrap();
            report.insert(
                "assign_niches".into(),
                serde_json::json!({ "rows": assigned, "seconds": t.elapsed().as_secs_f64() }),
            );
        }
    }

    // Same connection settings as the application's read pool.
    let db = Database::open(&path, DbOptions::default()).expect("reopen database");
    let reader = db.open_dedicated_reader().expect("open reader");
    let n = args.iterations;

    let first_page = |sort| ChannelQuery {
        sort,
        limit: 100,
        ..Default::default()
    };
    report.insert(
        "channels_by_subscribers_page1".into(),
        time_with_payload(n, || {
            query_channels(&reader, &first_page(ChannelSort::Subscribers)).unwrap()
        }),
    );
    report.insert(
        "channels_by_views_page1".into(),
        time_with_payload(n, || {
            query_channels(&reader, &first_page(ChannelSort::Views)).unwrap()
        }),
    );
    // Deep keyset pagination: cost of fetching page 50 given the cursor of page 49.
    let mut cursor = None;
    for _ in 0..49 {
        let page = query_channels(
            &reader,
            &ChannelQuery {
                cursor,
                limit: 100,
                ..Default::default()
            },
        )
        .unwrap();
        cursor = page.next_cursor;
    }
    report.insert(
        "channels_keyset_page50".into(),
        time(n, || {
            query_channels(
                &reader,
                &ChannelQuery {
                    cursor,
                    limit: 100,
                    ..Default::default()
                },
            )
            .unwrap();
        }),
    );
    report.insert(
        "channels_filter_subs_range".into(),
        time(n, || {
            query_channels(
                &reader,
                &ChannelQuery {
                    min_subscribers: Some(1000),
                    max_subscribers: Some(50_000),
                    country: Some("VN".into()),
                    limit: 100,
                    ..Default::default()
                },
            )
            .unwrap();
        }),
    );
    report.insert(
        "channels_fts_search".into(),
        time(n, || {
            query_channels(
                &reader,
                &ChannelQuery {
                    search: Some("pokemon hist".into()),
                    limit: 100,
                    ..Default::default()
                },
            )
            .unwrap();
        }),
    );
    report.insert(
        "videos_by_views_page1".into(),
        time_with_payload(n, || {
            query_videos(
                &reader,
                &VideoQuery {
                    sort: VideoSort::Views,
                    limit: 100,
                    ..Default::default()
                },
            )
            .unwrap()
        }),
    );
    report.insert(
        "videos_by_views_page1_with_descriptions".into(),
        time_with_payload(n.min(10), || {
            query_videos(
                &reader,
                &VideoQuery {
                    sort: VideoSort::Views,
                    limit: 100,
                    include_descriptions: true,
                    ..Default::default()
                },
            )
            .unwrap()
        }),
    );
    report.insert(
        "videos_fts_search_sorted".into(),
        time_with_payload(n, || {
            query_videos(
                &reader,
                &VideoQuery {
                    search: Some("mystery".into()),
                    sort: VideoSort::Views,
                    limit: 100,
                    ..Default::default()
                },
            )
            .unwrap()
        }),
    );
    report.insert(
        "videos_small_channel_hits".into(),
        time(n.min(10), || {
            ynh_storage::analytics::small_channel_hits(
                &reader,
                10_000,
                1_000_000,
                None,
                50,
                AnalysisSource::Synthetic,
            )
            .unwrap();
        }),
    );
    let a = |name: &str| format!("analytics_{name}");
    report.insert(
        a("country_distribution"),
        time(n.min(5), || {
            ynh_storage::analytics::country_distribution(
                &reader,
                None,
                50,
                AnalysisSource::Synthetic,
            )
            .unwrap();
        }),
    );
    report.insert(
        a("subscriber_bands"),
        time(n.min(5), || {
            ynh_storage::analytics::subscriber_bands(&reader, None, AnalysisSource::Synthetic)
                .unwrap();
        }),
    );
    report.insert(
        a("niche_distribution"),
        time(n.min(5), || {
            ynh_storage::analytics::niche_distribution(&reader, AnalysisSource::Synthetic).unwrap();
        }),
    );
    let now = ynh_domain::time::now_ts();
    report.insert(
        a("publication_frequency_52w"),
        time(n.min(5), || {
            ynh_storage::analytics::publication_frequency(
                &reader,
                None,
                None,
                52,
                now,
                AnalysisSource::Synthetic,
            )
            .unwrap();
        }),
    );
    report.insert(
        "overview_counts".into(),
        time(n.min(10), || {
            ynh_storage::analytics::overview(&reader).unwrap();
        }),
    );
    let stats = maintenance::file_stats(&reader, &path).unwrap();
    report.insert("file_stats".into(), serde_json::to_value(stats).unwrap());
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::Value::Object(report)).unwrap()
    );
}
