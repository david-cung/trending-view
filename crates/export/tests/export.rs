use std::sync::atomic::AtomicBool;

use ynh_domain::{flags, Channel, DataSource};
use ynh_export::{export, ExportError, ExportFormat, ExportOptions, ExportScope};
use ynh_storage::query::{ChannelQuery, VideoQuery};
use ynh_storage::{records, synthetic, Database, DbOptions};

fn dataset(channels: u64) -> (tempfile::TempDir, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.db");
    drop(Database::open(&path, DbOptions::default()).unwrap());
    let mut conn = rusqlite::Connection::open(&path).unwrap();
    synthetic::generate(&mut conn, 0, channels, 2, 1000, |_| {}).unwrap();
    (dir, conn)
}

#[test]
fn csv_export_streams_all_rows_and_sanitizes() {
    let (dir, conn) = dataset(1203);
    let mut evil = Channel::stub(
        "UCevilevilevilevilevil00",
        "=HYPERLINK(\"http://x\")",
        DataSource::Synthetic,
    );
    evil.flags = flags::DETAILS_FETCHED;
    records::upsert_channel(&conn, &evil, 1).unwrap();
    let out = dir.path().join("channels.csv");
    let mut calls = 0;
    let n = export(
        &conn,
        &ExportScope::Channels(ChannelQuery::default()),
        ExportFormat::Csv,
        &out,
        &ExportOptions::default(),
        &AtomicBool::new(false),
        |_| calls += 1,
    )
    .unwrap();
    assert_eq!(n, 1204);
    assert!(calls >= 3, "progress reported per page");
    let mut reader = csv::Reader::from_path(&out).unwrap();
    let titles: Vec<String> = reader
        .records()
        .map(|r| r.unwrap()[1].to_string())
        .collect();
    assert_eq!(titles.len(), 1204);
    assert!(titles.contains(&"'=HYPERLINK(\"http://x\")".to_string()));
    assert!(!out.with_extension("csv.partial").exists());
}

#[test]
fn json_export_is_valid_and_keeps_nulls() {
    let (dir, conn) = dataset(50);
    let out = dir.path().join("videos.json");
    let n = export(
        &conn,
        &ExportScope::Videos(VideoQuery::default()),
        ExportFormat::Json,
        &out,
        &ExportOptions {
            include_descriptions: true,
        },
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(n, 100);
    let parsed: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(parsed.len(), 100);
    assert!(
        parsed.iter().any(|v| v["likes"].is_null()),
        "missing likes exported as null, not 0"
    );
    assert!(parsed[0].get("description").is_some());
}

#[test]
fn xlsx_export_and_selected_scope() {
    let (dir, conn) = dataset(40);
    let out = dir.path().join("sel.xlsx");
    let n = export(
        &conn,
        &ExportScope::Channels(ChannelQuery {
            ids: Some(vec![1, 2, 3]),
            ..Default::default()
        }),
        ExportFormat::Xlsx,
        &out,
        &ExportOptions::default(),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(n, 3);
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(&bytes[..2], b"PK", "xlsx is a zip container");
}

#[test]
fn cancellation_removes_partial_file() {
    let (dir, conn) = dataset(20);
    let out = dir.path().join("c.csv");
    let err = export(
        &conn,
        &ExportScope::Channels(ChannelQuery::default()),
        ExportFormat::Csv,
        &out,
        &ExportOptions::default(),
        &AtomicBool::new(true),
        |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, ExportError::Cancelled));
    assert!(!out.exists());
    assert!(!dir.path().join("c.csv.partial").exists());
}
