use rusqlite::types::Value;
use ynh_domain::{flags, Channel, ContentType, DataSource, Video};
use ynh_storage::analytics::{self, AnalysisSource};
use ynh_storage::query::{
    query_channels, query_videos, ChannelQuery, ChannelSort, VideoQuery, VideoSort,
};
use ynh_storage::records::{upsert_channel, upsert_video};
use ynh_storage::{migrations, synthetic, Database, DbOptions, StorageError};

const SYNTHETIC_ANALYSIS: AnalysisSource = AnalysisSource::Synthetic;

fn open() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path().join("t.db"), DbOptions::default()).unwrap();
    (dir, db)
}

fn full_channel(id: &str, subs: Option<i64>) -> Channel {
    let mut c = Channel::stub(id, format!("Channel {id}"), DataSource::YoutubeDataApi);
    c.flags = flags::DETAILS_FETCHED;
    c.subscriber_count = subs;
    c.view_count = Some(1000);
    c
}

fn video(id: &str, channel: &str, views: Option<i64>, details: bool) -> Video {
    Video {
        youtube_id: id.into(),
        channel_youtube_id: channel.into(),
        channel_title: Some("Stub title".into()),
        title: format!("Video {id}"),
        description: None,
        thumbnail_url: None,
        duration_seconds: details.then_some(300),
        view_count: views,
        like_count: None,
        comment_count: None,
        published_at: Some(1_700_000_000),
        content_type: ContentType::Video,
        default_language: None,
        default_audio_language: None,
        category_id: None,
        flags: if details { flags::DETAILS_FETCHED } else { 0 },
        source: DataSource::YoutubeDataApi,
    }
}

const CH: &str = "UCaaaaaaaaaaaaaaaaaaaaaa";

#[tokio::test]
async fn us_adult_filter_requires_both_signals_and_keeps_keyset_paging() {
    let (_dir, db) = open();
    db.write(8, |c| {
        let mut channel = full_channel(CH, Some(15_000));
        channel.source = DataSource::YtDlp;
        upsert_channel(c, &channel, 1)?;
        for (id, title, description, source, audio_language, views) in [
            (
                "aaaaaaaaa01",
                "[TEST] Animated job interview",
                "Takes place in the United States",
                DataSource::YtDlp,
                Some("EN_us"),
                1_000,
            ),
            (
                "aaaaaaaaa02",
                "[TEST] Office comedy at an HOA meeting",
                "",
                DataSource::YtDlp,
                None,
                1_000,
            ),
            (
                "aaaaaaaaa03",
                "[TEST] Workplace comedy",
                "An animated sketch",
                DataSource::YtDlp,
                None,
                9_000,
            ),
            (
                "aaaaaaaaa04",
                "[TEST] Fourth of July fireworks",
                "",
                DataSource::YtDlp,
                None,
                9_000,
            ),
            (
                "aaaaaaaaa05",
                "[TEST] Nursery rhymes",
                "An office comedy in the United States",
                DataSource::YtDlp,
                None,
                9_000,
            ),
            (
                "aaaaaaaaa06",
                "[TEST] Workplace comedy at an HOA meeting",
                "",
                DataSource::YtDlp,
                Some("es"),
                9_000,
            ),
            (
                "aaaaaaaaa07",
                "[TEST] Workplace comedy at an HOA meeting",
                "",
                DataSource::YoutubeDataApi,
                None,
                9_000,
            ),
            (
                "aaaaaaaaa08",
                "[MOCK] Workplace comedy at an HOA meeting",
                "",
                DataSource::Mock,
                None,
                9_000,
            ),
        ] {
            let mut item = video(id, CH, Some(views), true);
            item.title = title.into();
            item.description = (!description.is_empty()).then(|| description.into());
            item.source = source;
            item.default_audio_language = audio_language.map(str::to_string);
            upsert_video(c, &item, 1)?;
        }
        Ok(())
    })
    .await
    .unwrap();

    db.read(|c| {
        let mut query = VideoQuery {
            us_adult_only: true,
            max_channel_subscribers: Some(49_999),
            min_views: Some(1_000),
            published_after: Some(1_600_000_000),
            limit: 1,
            ..Default::default()
        };
        let first = query_videos(c, &query)?;
        assert_eq!(first.rows[0].youtube_id, "aaaaaaaaa02");
        query.cursor = first.next_cursor;
        assert!(query.cursor.is_some());
        let second = query_videos(c, &query)?;
        assert_eq!(second.rows[0].youtube_id, "aaaaaaaaa01");
        let row = &second.rows[0];
        let evidence = row.us_adult_evidence.as_ref().unwrap();
        assert!(evidence.adult_topic.contains("job interview"));
        assert!(evidence.us_context.contains("United States"));
        assert!(row.description.is_none());
        query.cursor = second.next_cursor;
        assert!(query_videos(c, &query)?.rows.is_empty());

        query.cursor = None;
        query.search = Some("animated".into());
        let found = query_videos(c, &query)?.rows;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].youtube_id, "aaaaaaaaa01");
        query.max_channel_subscribers = Some(14_999);
        assert!(query_videos(c, &query)?.rows.is_empty());

        let unfiltered = query_videos(c, &VideoQuery::default())?;
        assert!(unfiltered
            .rows
            .iter()
            .any(|v| v.source == "youtube_data_api_v3"));
        assert!(unfiltered
            .rows
            .iter()
            .all(|v| v.us_adult_evidence.is_none()));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn channel_and_video_upserts_deduplicate() {
    let (_d, db) = open();
    let (first, second, stub_after_full) = db
        .write(3, |c| {
            let a = upsert_channel(c, &full_channel(CH, Some(500)), 100)?;
            let b = upsert_channel(c, &full_channel(CH, Some(600)), 200)?;
            // A later stub must not erase known statistics.
            let s = upsert_channel(
                c,
                &Channel::stub(CH, "stub", DataSource::YoutubeDataApi),
                300,
            )?;
            Ok((a, b, s))
        })
        .await
        .unwrap();
    assert!(first.inserted);
    assert!(!second.inserted);
    assert_eq!(first.id, second.id);
    assert_eq!(first.id, stub_after_full.id);

    let (subs, title, count): (Option<i64>, String, i64) = db
        .read(|c| {
            Ok(c.query_row(
                "SELECT subscriber_count, title, (SELECT COUNT(*) FROM channels) FROM channels",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(subs, Some(600));
    assert_eq!(title, format!("Channel {CH}"));
    assert_eq!(count, 1);

    let ids = db
        .write(2, |c| {
            let a = upsert_video(c, &video("aaaaaaaaaaa", CH, None, false), 100)?;
            let b = upsert_video(c, &video("aaaaaaaaaaa", CH, Some(42), true), 200)?;
            let s = upsert_video(c, &video("aaaaaaaaaaa", CH, None, false), 300)?;
            Ok((a, b, s))
        })
        .await
        .unwrap();
    assert!(ids.0.inserted && !ids.1.inserted && !ids.2.inserted);
    let views: Option<i64> = db
        .read(|c| Ok(c.query_row("SELECT view_count FROM videos", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(views, Some(42), "stub must not overwrite statistics");
}

#[tokio::test]
async fn missing_statistics_stay_null() {
    let (_d, db) = open();
    db.write(2, |c| {
        upsert_channel(c, &full_channel(CH, None), 1)?;
        upsert_video(
            c,
            &video("bbbbbbbbbbb", "UCbbbbbbbbbbbbbbbbbbbbbb", None, true),
            1,
        )?;
        Ok(())
    })
    .await
    .unwrap();
    let nulls: i64 = db
        .read(|c| {
            Ok(c.query_row(
                "SELECT (SELECT COUNT(*) FROM channels WHERE subscriber_count IS NULL)
                      + (SELECT COUNT(*) FROM videos WHERE view_count IS NULL AND like_count IS NULL)",
                [],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    // CH (hidden subs) + auto-created stub channel + the video.
    assert_eq!(nulls, 3);
    // Missing values sort after known values in descending order.
    let page = db
        .read(|c| {
            query_channels(
                c,
                &ChannelQuery {
                    limit: 10,
                    ..Default::default()
                },
            )
        })
        .await
        .unwrap();
    assert!(page.rows.iter().all(|r| r.subscriber_count.is_none()));
}

#[tokio::test]
async fn keyset_pagination_visits_every_row_once() {
    let (dir, db) = open();
    let path = dir.path().join("t.db");
    let mut conn = rusqlite::Connection::open(&path).unwrap();
    synthetic::generate(&mut conn, 0, 1234, 1, 500, |_| {}).unwrap();
    drop(conn);

    for sort in [
        ChannelSort::Subscribers,
        ChannelSort::Views,
        ChannelSort::Published,
        ChannelSort::VideoViews,
    ] {
        for ascending in [false, true] {
            let mut seen = std::collections::HashSet::new();
            let mut cursor = None;
            let mut prev_key: Option<i64> = None;
            loop {
                let q = ChannelQuery {
                    sort,
                    ascending,
                    cursor,
                    limit: 100,
                    ..Default::default()
                };
                let page = db.read(move |c| query_channels(c, &q)).await.unwrap();
                for r in &page.rows {
                    assert!(seen.insert(r.id), "duplicate row {}", r.id);
                    let key = match sort {
                        ChannelSort::Subscribers => r.subscriber_count.unwrap_or(-1),
                        ChannelSort::Views => r.view_count.unwrap_or(-1),
                        ChannelSort::Published => r.published_at.unwrap_or(-1),
                        _ => r.video.as_ref().and_then(|v| v.view_count).unwrap_or(-1),
                    };
                    if let Some(p) = prev_key {
                        assert!(if ascending { key >= p } else { key <= p });
                    }
                    prev_key = Some(key);
                }
                match page.next_cursor {
                    Some(c) => cursor = Some(c),
                    None => break,
                }
            }
            assert_eq!(seen.len(), 1234, "{sort:?} asc={ascending}");
        }
    }
}

#[tokio::test]
async fn full_text_search_and_filters() {
    let (dir, db) = open();
    let mut conn = rusqlite::Connection::open(dir.path().join("t.db")).unwrap();
    synthetic::generate(&mut conn, 0, 300, 2, 1000, |_| {}).unwrap();
    drop(conn);
    let page = db
        .read(|c| {
            query_channels(
                c,
                &ChannelQuery {
                    search: Some("pokem".into()),
                    limit: 500,
                    ..Default::default()
                },
            )
        })
        .await
        .unwrap();
    assert!(!page.rows.is_empty());
    assert!(page
        .rows
        .iter()
        .all(|r| r.title.to_lowercase().contains("pokemon")));

    // Diacritics-insensitive search matches Vietnamese words.
    let vi = db
        .read(|c| {
            query_channels(
                c,
                &ChannelQuery {
                    search: Some("lich".into()),
                    limit: 500,
                    ..Default::default()
                },
            )
        })
        .await
        .unwrap();
    assert!(vi.rows.iter().all(|r| r.title.contains("lịch")));
    assert!(!vi.rows.is_empty());

    let ranged = db
        .read(|c| {
            query_channels(
                c,
                &ChannelQuery {
                    min_subscribers: Some(1000),
                    max_subscribers: Some(100_000),
                    limit: 500,
                    ..Default::default()
                },
            )
        })
        .await
        .unwrap();
    assert!(ranged
        .rows
        .iter()
        .all(|r| (1000..=100_000).contains(&r.subscriber_count.unwrap())));

    let vids = db
        .read(|c| {
            query_videos(
                c,
                &VideoQuery {
                    min_views: Some(1_000_000),
                    limit: 500,
                    ..Default::default()
                },
            )
        })
        .await
        .unwrap();
    assert!(vids.rows.iter().all(|v| v.view_count.unwrap() >= 1_000_000));

    // Malicious FTS syntax is neutralised rather than erroring.
    let weird = db
        .read(|c| {
            query_channels(
                c,
                &ChannelQuery {
                    search: Some("\"* OR NEAR(".into()),
                    ..Default::default()
                },
            )
        })
        .await;
    assert!(weird.is_ok());
}

#[tokio::test]
async fn sorted_pages_use_indexes() {
    let (_d, db) = open();
    let plans = db
        .read(|c| {
            let a = ynh_storage::query::explain(
                c,
                "SELECT id FROM channels c WHERE c.hidden = 0 AND COALESCE(c.subscriber_count, -1) <= ? AND (COALESCE(c.subscriber_count, -1) < ? OR c.id < ?)
                 ORDER BY COALESCE(c.subscriber_count, -1) DESC, c.id DESC LIMIT 100",
                &[Value::Integer(10), Value::Integer(10), Value::Integer(5)],
            )?;
            let b = ynh_storage::query::explain(
                c,
                "SELECT id FROM videos v ORDER BY COALESCE(v.view_count, -1) DESC, v.id DESC LIMIT 100",
                &[],
            )?;
            Ok((a, b))
        })
        .await
        .unwrap();
    let joined = format!("{:?}", plans);
    assert!(joined.contains("idx_channels_subs"), "{joined}");
    assert!(joined.contains("idx_videos_views"), "{joined}");
    assert!(!joined.contains("USE TEMP B-TREE FOR ORDER BY"), "{joined}");
}

#[tokio::test]
async fn maintenance_queries_use_indexes() {
    use ynh_storage::maintenance::{STALE_CHANNELS_WHERE, STALE_VIDEOS_WHERE};
    let (_d, db) = open();
    let (claim, stale_c, stale_v, errors, quota) = db
        .read(|c| {
            let explain = |sql: &str, args: &[Value]| ynh_storage::query::explain(c, sql, args);
            Ok((
                explain(
                    ynh_storage::jobs::CLAIM_SQL,
                    &[
                        Value::Integer(1),
                        Value::Integer(0),
                        Value::Integer(1),
                        Value::Integer(4),
                    ],
                )?,
                explain(
                    &format!("SELECT COUNT(*) FROM channels WHERE {STALE_CHANNELS_WHERE}"),
                    &[Value::Integer(0)],
                )?,
                explain(
                    &format!("SELECT COUNT(*) FROM videos WHERE {STALE_VIDEOS_WHERE}"),
                    &[Value::Integer(0)],
                )?,
                explain(
                    "SELECT id FROM provider_logs WHERE status = 'error' ORDER BY id DESC LIMIT 50",
                    &[],
                )?,
                explain(
                    "SELECT COALESCE(SUM(quota_cost), 0) FROM provider_logs WHERE provider = ?1 AND created_at >= ?2",
                    &[Value::Text("mock".into()), Value::Integer(0)],
                )?,
            ))
        })
        .await
        .unwrap();
    let claim = format!("{claim:?}");
    assert!(claim.contains("idx_crawl_jobs_claim"), "{claim}");
    assert!(
        !claim.contains("TEMP B-TREE"),
        "claims must not sort: {claim}"
    );
    let stale_c = format!("{stale_c:?}");
    assert!(
        stale_c.contains("idx_channels_source_freshness"),
        "{stale_c}"
    );
    let stale_v = format!("{stale_v:?}");
    assert!(stale_v.contains("idx_videos_source_freshness"), "{stale_v}");
    let errors = format!("{errors:?}");
    assert!(errors.contains("idx_provider_logs_errors"), "{errors}");
    let quota = format!("{quota:?}");
    assert!(quota.contains("idx_provider_logs_provider_day"), "{quota}");
}

#[tokio::test]
async fn corrupt_campaign_rows_are_errors_not_defaults() {
    let (_d, db) = open();
    let id = db
        .write(1, |c| {
            c.execute(
                "INSERT INTO campaigns (uuid, name, provider, state, config_json, target_channels, created_at, updated_at)
                 VALUES ('u1', 'n', 'mock', 'PAUSED', '{not json', 10, 0, 0)",
                [],
            )?;
            Ok(c.last_insert_rowid())
        })
        .await
        .unwrap();
    let got = db.read(move |c| ynh_storage::campaigns::get(c, id)).await;
    assert!(got.is_err(), "a corrupt config must not load as defaults");
}

#[test]
fn search_plans_agree_with_brute_force() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f.db");
    drop(Database::open(&path, DbOptions::default()).unwrap());
    let mut conn = rusqlite::Connection::open(&path).unwrap();
    synthetic::generate(&mut conn, 0, 8000, 2, 2000, |_| {}).unwrap();

    let fts_count = |m: &str| -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM videos_fts WHERE videos_fts MATCH ?1",
            [m],
            |r| r.get(0),
        )
        .unwrap()
    };
    // Below the 1000-row crossover: FTS-driven; above it: sort-index walk.
    assert!(fts_count("\"mystery\" \"pokemon\"*") < 1000);
    assert!(fts_count("\"mystery\"*") > 1000);

    for search in ["mystery pokemon", "mystery"] {
        let mut cursor = None;
        let mut got = Vec::new();
        for _ in 0..3 {
            let page = query_videos(
                &conn,
                &VideoQuery {
                    search: Some(search.into()),
                    sort: VideoSort::Views,
                    cursor,
                    limit: 40,
                    ..Default::default()
                },
            )
            .unwrap();
            got.extend(page.rows.iter().map(|r| r.id));
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        let m = ynh_storage::query::fts_query(search).unwrap();
        let expected: Vec<i64> = conn
            .prepare(
                "SELECT v.id FROM videos v WHERE v.id IN (SELECT rowid FROM videos_fts WHERE videos_fts MATCH ?1)
                 ORDER BY COALESCE(v.view_count, -1) DESC, v.id DESC LIMIT ?2",
            )
            .unwrap()
            .query_map(rusqlite::params![m, got.len() as i64], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(!got.is_empty(), "{search}");
        assert_eq!(got, expected, "{search}");
    }

    // Country filter: VN is below the crossover (country index), "unknown"
    // above it (subscriber index walk).
    let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert!(count("SELECT COUNT(*) FROM channels WHERE declared_country = 'VN'") < 1000);
    assert!(count("SELECT COUNT(*) FROM channels WHERE declared_country IS NULL") > 1000);
    for (country, cond) in [
        ("vn", "declared_country = 'VN'"),
        ("unknown", "declared_country IS NULL"),
    ] {
        let mut cursor = None;
        let mut got = Vec::new();
        for _ in 0..3 {
            let page = query_channels(
                &conn,
                &ChannelQuery {
                    country: Some(country.into()),
                    min_subscribers: Some(100),
                    cursor,
                    limit: 40,
                    ..Default::default()
                },
            )
            .unwrap();
            got.extend(page.rows.iter().map(|r| r.id));
            cursor = page.next_cursor;
        }
        let expected: Vec<i64> = conn
            .prepare(&format!(
                "SELECT id FROM channels WHERE {cond} AND subscriber_count >= 100
                 ORDER BY COALESCE(subscriber_count, -1) DESC, id DESC LIMIT 120"
            ))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(got.len(), 120, "{country}");
        assert_eq!(got, expected, "{country}");
    }
}

#[test]
fn synthetic_niche_assignment_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("n.db");
    drop(Database::open(&path, DbOptions::default()).unwrap());
    let mut conn = rusqlite::Connection::open(&path).unwrap();
    synthetic::generate(&mut conn, 0, 270, 1, 100, |_| {}).unwrap();
    assert_eq!(synthetic::assign_niches(&conn).unwrap(), 270);
    assert_eq!(synthetic::assign_niches(&conn).unwrap(), 0);
    let stats = ynh_storage::analytics::niche_distribution(&conn, SYNTHETIC_ANALYSIS).unwrap();
    assert_eq!(stats.len(), 27);
    assert!(stats.iter().all(|s| s.channels == 10));

    // Below DIST_SAMPLE the chart queries are exact and say so.
    let countries =
        ynh_storage::analytics::country_distribution(&conn, None, 50, SYNTHETIC_ANALYSIS).unwrap();
    assert_eq!((countries.sample_size, countries.population), (270, 270));
    let truth: Vec<(String, i64)> = conn
        .prepare(
            "SELECT COALESCE(declared_country, 'unknown'), COUNT(*) FROM channels
             GROUP BY 1 ORDER BY 2 DESC, 1",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut got: Vec<(String, i64)> = countries
        .items
        .into_iter()
        .map(|b| (b.key, b.count))
        .collect();
    got.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    assert_eq!(got, truth);
    let slug = &stats[0].slug;
    let bands =
        ynh_storage::analytics::subscriber_bands(&conn, Some(slug), SYNTHETIC_ANALYSIS).unwrap();
    assert_eq!((bands.sample_size, bands.population), (10, 10));
    assert_eq!(bands.items.iter().map(|b| b.channels).sum::<i64>(), 10);

    // Counters stay exact through channel deletes (cascade) and niche deletes.
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         DELETE FROM channels WHERE id % 4 = 0;
         DELETE FROM niches WHERE slug = (SELECT slug FROM niches ORDER BY id LIMIT 1);",
    )
    .unwrap();
    let truth: std::collections::HashMap<String, i64> = conn
        .prepare(
            "SELECT n.slug, COUNT(cn.channel_id) FROM niches n
             LEFT JOIN channel_niches cn ON cn.niche_id = n.id GROUP BY n.id",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let stats = ynh_storage::analytics::niche_distribution(&conn, SYNTHETIC_ANALYSIS).unwrap();
    assert_eq!(stats.len(), 26);
    for s in &stats {
        assert_eq!(Some(&s.channels), truth.get(&s.slug), "{}", s.slug);
    }
    for n in ynh_storage::niches::list(&conn).unwrap() {
        assert_eq!(Some(&n.channel_count), truth.get(&n.slug), "{}", n.slug);
    }
    let stale: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM row_counts WHERE name GLOB 'niche:*'
               AND CAST(substr(name, 7) AS INTEGER) NOT IN (SELECT id FROM niches)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stale, 0);
}

#[test]
fn overview_counters_match_table_counts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.db");
    drop(Database::open(&path, DbOptions::default()).unwrap());
    let mut conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    synthetic::generate(&mut conn, 0, 400, 2, 100, |_| {}).unwrap();

    let mut stub = Channel::stub("UCcounterstub0000000000", "s", DataSource::Mock);
    ynh_storage::records::upsert_channel(&conn, &stub, 1).unwrap();
    stub.flags = flags::DETAILS_FETCHED;
    stub.subscriber_count = Some(10);
    ynh_storage::records::upsert_channel(&conn, &stub, 2).unwrap();

    let check = |conn: &rusqlite::Connection| {
        let o = ynh_storage::analytics::overview(conn).unwrap();
        let q = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(o.channels, q("SELECT COUNT(*) FROM channels"));
        assert_eq!(o.videos, q("SELECT COUNT(*) FROM videos"));
        assert_eq!(
            o.mock_channels,
            q("SELECT COUNT(*) FROM channels WHERE source = 'mock'")
        );
        assert_eq!(
            o.channels_with_details,
            q("SELECT COUNT(*) FROM channels WHERE last_refreshed_at IS NOT NULL")
        );
        o
    };
    let o = check(&conn);
    assert_eq!((o.channels, o.videos, o.mock_channels), (401, 800, 1));

    conn.execute("UPDATE channels SET source = 'mock' WHERE id <= 10", [])
        .unwrap();
    conn.execute("DELETE FROM channels WHERE id % 3 = 0", [])
        .unwrap();
    let o = check(&conn);
    assert!(o.channels < 401 && o.videos < 800);
    ynh_storage::maintenance::purge_demo_data(&conn, false).unwrap();
    let after_mock = check(&conn);
    assert_eq!(after_mock.mock_channels, 0);
    assert!(after_mock.synthetic_channels > 0);
    assert_eq!(after_mock.videos, o.videos);
    ynh_storage::maintenance::purge_demo_data(&conn, true).unwrap();
    let o = check(&conn);
    assert_eq!((o.channels, o.videos), (0, 0));
}

#[tokio::test]
async fn reports_exclude_mock_and_api_rows_and_follow_source_changes() {
    let (_dir, db) = open();
    db.write(1, |c| {
        let mut ch = full_channel(CH, Some(10));
        ch.source = DataSource::YtDlp;
        ch.country = Some("VN".into());
        let id = upsert_channel(c, &ch, 100)?.id;
        let niche: String = c.query_row("SELECT slug FROM niches ORDER BY id LIMIT 1", [], |r| r.get(0))?;
        c.execute("INSERT INTO channel_niches(channel_id,niche_id,assigned_at) SELECT ?1,id,100 FROM niches WHERE slug=?2", rusqlite::params![id, niche])?;
        let mock = Channel::stub("UCmockreport000000000000", "[MOCK] Report", DataSource::Mock);
        let mock_id = upsert_channel(c, &mock, 101)?.id;
        c.execute("INSERT INTO channel_niches(channel_id,niche_id,assigned_at) SELECT ?1,id,100 FROM niches WHERE slug=?2", rusqlite::params![mock_id, niche])?;
        let actual = AnalysisSource::Extracted;
        let plan = ynh_storage::query::explain(
            c,
            "SELECT id FROM channels WHERE source = ?
             ORDER BY COALESCE(subscriber_count, -1) DESC, id DESC LIMIT 25",
            &[Value::Text("yt_dlp".into())],
        )?;
        assert!(plan.iter().any(|line| line.contains("idx_market_channel_subs")));
        assert!(plan.iter().all(|line| !line.contains("TEMP B-TREE")));
        let sample = analytics::country_distribution(c, Some(&niche), 10, actual)?;
        assert_eq!((sample.population, sample.sample_size), (1, 1));
        assert_eq!(sample.items[0].key, "VN");
        let video = video("zzzzzzzzzzz", CH, Some(123), true);
        let video_id = upsert_video(c, &video, 100)?.id;
        let row = query_videos(c, &VideoQuery { ids: Some(vec![video_id]), ..Default::default() })?;
        assert_eq!(row.rows[0].view_count, Some(123));
        assert_eq!(row.rows[0].views_per_subscriber, None);
        assert_eq!(analytics::niche_insight(c, &niche, 100, actual)?.sample_videos, 0);
        ch.source = DataSource::YoutubeDataApi;
        upsert_channel(c, &ch, 101)?;
        assert_eq!(analytics::country_distribution(c, Some(&niche), 10, actual)?.population, 0);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn expires_api_data_without_deleting_retained_videos() {
    let (_dir, db) = open();
    db.write(1, |c| {
        let now = 40 * 86_400;
        let ch = full_channel(CH, Some(10));
        let id = upsert_channel(c, &ch, 1)?.id;
        upsert_video(c, &video("yyyyyyyyyyy", CH, Some(900), true), 1)?;
        let mut recent = video("xxxxxxxxxxx", CH, Some(33), true);
        recent.source = DataSource::YtDlp;
        let kept = upsert_video(c, &recent, now)?.id;
        assert_eq!(ynh_storage::maintenance::expire_api_batch(c, 365, now)?, 2);
        assert_eq!(ynh_storage::maintenance::expire_api_batch(c, 365, now)?, 0);
        let row = ynh_storage::records::load_channel(c, id)?.unwrap();
        assert_eq!(row.title, CH);
        assert!(row.subscriber_count.is_none());
        let best: i64 =
            c.query_row("SELECT top_video_id FROM channels WHERE id=?1", [id], |r| {
                r.get(0)
            })?;
        assert_eq!(best, kept);
        assert!(ynh_storage::records::load_video(c, kept)?.is_some());
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn small_channel_hits_walk_the_ratio_index() {
    let (_d, db) = open();
    let plan = db
        .read(|c| {
            ynh_storage::query::explain(
                c,
                "SELECT c.id FROM channels c WHERE c.top_video_views >= 1 AND c.subscriber_count <= 10
                 ORDER BY CAST(c.top_video_views AS REAL) / c.subscriber_count DESC LIMIT 5",
                &[],
            )
        })
        .await
        .unwrap();
    let joined = plan.join("\n");
    assert!(joined.contains("idx_channels_top_ratio"), "{joined}");
    assert!(!joined.contains("TEMP B-TREE"), "{joined}");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.db");
    drop(Database::open(&path, DbOptions::default()).unwrap());
    let mut conn = rusqlite::Connection::open(&path).unwrap();
    synthetic::generate(&mut conn, 0, 3000, 3, 1000, |_| {}).unwrap();
    let rows = ynh_storage::analytics::small_channel_hits(
        &conn,
        50_000,
        10_000,
        None,
        50,
        SYNTHETIC_ANALYSIS,
    )
    .unwrap();
    assert!(!rows.is_empty());
    let mut channels = std::collections::HashSet::new();
    for w in rows.windows(2) {
        assert!(w[0].views_per_subscriber >= w[1].views_per_subscriber);
    }
    for r in &rows {
        assert!(channels.insert(r.channel.id), "one hit per channel");
        assert!(r
            .channel
            .subscriber_count
            .is_some_and(|s| s > 0 && s <= 50_000));
        assert!(r.view_count.is_some_and(|v| v >= 10_000));
    }
}

#[test]
fn refuses_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    drop(Database::open(&path, DbOptions::default()).unwrap());
    let supported = migrations::latest_version();
    let future = supported + 1;
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute(
        "INSERT INTO schema_migrations VALUES (?1, 'future', 0)",
        [future],
    )
    .unwrap();
    drop(conn);
    match Database::open(&path, DbOptions::default()) {
        Err(StorageError::SchemaTooNew {
            found,
            supported: actual,
        }) => assert_eq!((found, actual), (future, supported)),
        Err(other) => panic!("unexpected error {other}"),
        Ok(_) => panic!("expected SchemaTooNew"),
    }
}

#[tokio::test]
async fn foreign_keys_cascade() {
    let (_d, db) = open();
    db.write(1, |c| {
        upsert_video(c, &video("ccccccccccc", CH, Some(1), true), 1)?;
        c.execute("DELETE FROM channels", [])?;
        Ok(())
    })
    .await
    .unwrap();
    let n: i64 = db
        .read(|c| Ok(c.query_row("SELECT COUNT(*) FROM videos", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn niche_import_export_roundtrip() {
    let (_d, db) = open();
    let defs = db.read(ynh_storage::niches::all_definitions).await.unwrap();
    assert_eq!(defs.len(), 27);
    let mut custom = defs[0].clone();
    custom.slug = "my-niche".into();
    custom.name = "My niche".into();
    custom.parent_slug = Some("gaming".into());
    let bundle = vec![custom.clone()];
    db.write(1, move |c| ynh_storage::niches::import(c, &bundle))
        .await
        .unwrap();
    let back = db
        .read(|c| ynh_storage::niches::get_definition(c, "my-niche"))
        .await
        .unwrap()
        .unwrap();
    assert!(back.is_custom);
    assert_eq!(back.parent_slug.as_deref(), Some("gaming"));
    assert_eq!(back.keywords.len(), custom.keywords.len());
    // Built-ins cannot be deleted; custom ones can.
    assert!(db
        .write(1, |c| ynh_storage::niches::delete_custom(c, "gaming"))
        .await
        .is_err());
    db.write(1, |c| ynh_storage::niches::delete_custom(c, "my-niche"))
        .await
        .unwrap();
}

#[tokio::test]
async fn list_queries_omit_descriptions_from_ipc_payload() {
    let (_d, db) = open();
    let blob = "x".repeat(2_000);
    db.write(1, {
        let blob = blob.clone();
        move |c| {
            for i in 0..50i64 {
                let cid = format!("UCd{i:021}");
                upsert_channel(c, &full_channel(&cid, Some(1_000)), 1)?;
                let mut v = video(&format!("{i:011}"), &cid, Some(1_000_000 - i), true);
                v.description = Some(blob.clone());
                upsert_video(c, &v, 1)?;
            }
            Ok(())
        }
    })
    .await
    .unwrap();

    let lean = db
        .read(|c| {
            query_videos(
                c,
                &VideoQuery {
                    sort: VideoSort::Views,
                    limit: 50,
                    include_descriptions: false,
                    ..Default::default()
                },
            )
        })
        .await
        .unwrap();
    let fat = db
        .read(|c| {
            query_videos(
                c,
                &VideoQuery {
                    sort: VideoSort::Views,
                    limit: 50,
                    include_descriptions: true,
                    ..Default::default()
                },
            )
        })
        .await
        .unwrap();
    assert!(lean.rows.iter().all(|r| r.description.is_none()));
    assert!(fat
        .rows
        .iter()
        .all(|r| r.description.as_ref().is_some_and(|d| d.len() == 2_000)));
    let lean_bytes = serde_json::to_vec(&lean).unwrap().len();
    let fat_bytes = serde_json::to_vec(&fat).unwrap().len();
    eprintln!(
        "IPC video page (50 rows × 2 KiB descriptions): lean={lean_bytes} bytes, with_descriptions={fat_bytes} bytes, saved={}",
        fat_bytes - lean_bytes
    );
    assert!(
        fat_bytes > lean_bytes + 50 * 1_500,
        "with descriptions ({fat_bytes}) should dwarf list payload ({lean_bytes})"
    );
}

#[tokio::test]
async fn wal_stays_bounded_across_batched_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wal.db");
    let db = Database::open(&path, DbOptions::default()).unwrap();
    let mut peak_wal = 0u64;
    for batch in 0..20i64 {
        db.write(50, move |c| {
            for i in 0..50i64 {
                let n = batch * 50 + i;
                upsert_channel(c, &full_channel(&format!("UCw{n:021}"), Some(n)), n)?;
            }
            Ok(())
        })
        .await
        .unwrap();
        let stats = db
            .read({
                let path = path.clone();
                move |c| ynh_storage::maintenance::file_stats(c, &path)
            })
            .await
            .unwrap();
        peak_wal = peak_wal.max(stats.wal_bytes);
    }
    assert!(
        peak_wal < 64 * 1024 * 1024,
        "peak WAL {peak_wal} bytes exceeded 64 MiB during batched writes"
    );
    // App shutdown uses TRUNCATE; `checkpoint()` is PASSIVE (readers may hold
    // snapshots). Closing the last handle truncates.
    db.close().await;
    let wal = std::fs::metadata(format!("{}-wal", path.display()))
        .map(|m| m.len())
        .unwrap_or(0);
    assert_eq!(wal, 0, "writer shutdown truncates the WAL");
}
