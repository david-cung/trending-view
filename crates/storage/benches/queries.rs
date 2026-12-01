//! Criterion micro-benchmarks for hot storage paths on a 20k-channel synthetic
//! dataset. For multi-million-row measurements use the `ynh-bench` binary.

use criterion::{criterion_group, criterion_main, Criterion};
use ynh_storage::query::{query_channels, query_videos, ChannelQuery, VideoQuery};
use ynh_storage::{synthetic, Database, DbOptions};

fn bench(c: &mut Criterion) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bench.db");
    drop(Database::open(&path, DbOptions::default()).unwrap());
    let mut conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")
        .unwrap();
    synthetic::generate(&mut conn, 0, 20_000, 2, 5000, |_| {}).unwrap();

    c.bench_function("insert_1000_channels_batched", |b| {
        let mut next = 1_000_000u64;
        b.iter(|| {
            synthetic::generate(&mut conn, next, 1000, 0, 1000, |_| {}).unwrap();
            next += 1000;
        })
    });
    c.bench_function("channels_page_by_subscribers", |b| {
        b.iter(|| {
            query_channels(
                &conn,
                &ChannelQuery {
                    limit: 100,
                    ..Default::default()
                },
            )
            .unwrap()
        })
    });
    c.bench_function("channels_fts_prefix", |b| {
        b.iter(|| {
            query_channels(
                &conn,
                &ChannelQuery {
                    search: Some("poke".into()),
                    limit: 100,
                    ..Default::default()
                },
            )
            .unwrap()
        })
    });
    c.bench_function("videos_page_by_views", |b| {
        b.iter(|| {
            query_videos(
                &conn,
                &VideoQuery {
                    limit: 100,
                    ..Default::default()
                },
            )
            .unwrap()
        })
    });
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = bench
}
criterion_main!(benches);
