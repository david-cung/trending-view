//! Deterministic synthetic dataset generator for benchmarks. Records are marked
//! `source = synthetic` and titled `[SYNTHETIC] ...` so they can never be
//! mistaken for collected data, and can be purged from Settings.

use std::time::Instant;

use rusqlite::Connection;
use ynh_domain::{flags, Channel, ContentType, DataSource, Video};

use crate::records::{upsert_channel, upsert_video};
use crate::Result;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const WORDS: &[&str] = &[
    "pokemon",
    "history",
    "finance",
    "recipe",
    "workout",
    "mystery",
    "travel",
    "science",
    "gaming",
    "story",
    "review",
    "tutorial",
    "explained",
    "documentary",
    "challenge",
    "ai",
    "lịch",
    "sử",
    "khám",
    "phá",
];

fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn encode(mut n: u64, width: usize) -> String {
    let mut out = vec![b'A'; width];
    for slot in out.iter_mut().rev() {
        *slot = ALPHABET[(n % 64) as usize];
        n /= 64;
    }
    String::from_utf8(out).unwrap_or_default()
}

pub fn channel(i: u64) -> Channel {
    let h = mix(i);
    let mut ch = Channel::stub(
        format!("UCsyn{}", encode(i, 19)),
        format!(
            "[SYNTHETIC] {} {} {i}",
            WORDS[(h % WORDS.len() as u64) as usize],
            WORDS[((h >> 8) % WORDS.len() as u64) as usize]
        ),
        DataSource::Synthetic,
    );
    ch.flags = flags::DETAILS_FETCHED;
    ch.handle = Some(format!("@syn{i}"));
    let exp = 1 + (h >> 16) % 6;
    ch.subscriber_count =
        (!h.is_multiple_of(29)).then(|| 10i64.pow(exp as u32) * (1 + ((h >> 20) % 9) as i64));
    ch.view_count = Some(((h >> 24) % 1_000_000_000) as i64);
    ch.video_count = Some(((h >> 32) % 2000) as i64);
    ch.country = ["US", "VN", "IN", "BR", "GB", "DE", "JP"]
        .get(((h >> 40) % 9) as usize)
        .map(|s| s.to_string());
    ch.published_at = Some(1_200_000_000 + ((h >> 12) % 560_000_000) as i64);
    ch
}

pub fn video(channel_index: u64, k: u64) -> Video {
    let h = mix(channel_index.wrapping_mul(1_000_003).wrapping_add(k));
    let ch = channel(channel_index);
    let duration = 20 + (h % 5400) as i64;
    // Heavy-tailed, roughly log-uniform between 1 and ~90M views.
    let views =
        10i64.pow(((h >> 8) % 8) as u32) * (1 + ((h >> 44) % 9) as i64) + ((h >> 16) % 1000) as i64;
    Video {
        youtube_id: encode(h, 11),
        channel_youtube_id: ch.youtube_id,
        channel_title: Some(ch.title),
        title: format!(
            "[SYNTHETIC] {} {} #{k}",
            WORDS[((h >> 4) % WORDS.len() as u64) as usize],
            WORDS[((h >> 12) % WORDS.len() as u64) as usize]
        ),
        description: None,
        thumbnail_url: None,
        duration_seconds: Some(duration),
        view_count: Some(views),
        like_count: (!h.is_multiple_of(13)).then_some(views / 40),
        comment_count: (!h.is_multiple_of(17)).then_some(views / 400),
        published_at: Some(1_500_000_000 + ((h >> 20) % 280_000_000) as i64),
        content_type: ContentType::classify(Some("none"), Some(duration)),
        default_language: None,
        default_audio_language: None,
        category_id: None,
        flags: flags::DETAILS_FETCHED,
        source: DataSource::Synthetic,
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GenerateReport {
    pub channels: u64,
    pub videos: u64,
    pub seconds: f64,
    pub rows_per_second: f64,
}

/// Assigns every synthetic channel without a niche to one built-in niche
/// (round-robin by id) so niche analytics have realistic join sizes.
/// Returns the number of assignments made; a no-op when already assigned.
pub fn assign_niches(conn: &Connection) -> Result<usize> {
    let pending: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM channels c WHERE c.source = 'synthetic'
            AND NOT EXISTS (SELECT 1 FROM channel_niches cn WHERE cn.channel_id = c.id))",
        [],
        |r| r.get(0),
    )?;
    if !pending {
        return Ok(0);
    }
    Ok(conn.execute(
        "WITH n AS (SELECT id, ROW_NUMBER() OVER (ORDER BY id) - 1 AS k,
                           COUNT(*) OVER () AS total
                    FROM niches WHERE is_custom = 0)
         INSERT OR IGNORE INTO channel_niches (channel_id, niche_id, source, assigned_at)
         SELECT c.id, n.id, 'synthetic', 0
         FROM channels c JOIN n ON n.k = c.id % n.total
         WHERE c.source = 'synthetic'",
        [],
    )?)
}

/// Inserts channels `[start, start + count)` with `videos_per_channel` videos
/// each, committing every `batch` rows. Memory use is O(batch).
pub fn generate(
    conn: &mut Connection,
    start: u64,
    count: u64,
    videos_per_channel: u64,
    batch: u64,
    mut progress: impl FnMut(u64),
) -> Result<GenerateReport> {
    let started = Instant::now();
    let now = ynh_domain::time::now_ts();
    let batch = batch.max(1);
    let mut rows_in_tx = 0;
    let mut tx = conn.transaction()?;
    let mut videos = 0;
    for i in start..start + count {
        upsert_channel(&tx, &channel(i), now)?;
        rows_in_tx += 1;
        for k in 0..videos_per_channel {
            upsert_video(&tx, &video(i, k), now)?;
            videos += 1;
            rows_in_tx += 1;
        }
        if rows_in_tx >= batch {
            tx.commit()?;
            tx = conn.transaction()?;
            rows_in_tx = 0;
            progress(i - start + 1);
        }
    }
    tx.commit()?;
    progress(count);
    let seconds = started.elapsed().as_secs_f64();
    Ok(GenerateReport {
        channels: count,
        videos,
        seconds,
        rows_per_second: (count + videos) as f64 / seconds.max(1e-9),
    })
}
