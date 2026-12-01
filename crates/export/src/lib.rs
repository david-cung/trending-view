//! Bounded-memory exports (CSV, JSON, XLSX).
//!
//! Rows are read in keyset-paginated pages of [`PAGE`] and written immediately,
//! so memory use is independent of the export size. Output goes to a temporary
//! file that is renamed on success and removed on failure or cancellation.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use ynh_domain::time::to_rfc3339;
use ynh_storage::query::{
    query_channels, query_videos, ChannelQuery, ChannelRow, VideoQuery, VideoRow,
};

pub const PAGE: u32 = 500;
pub const XLSX_MAX_ROWS: u64 = 1_048_575;

#[derive(Debug, Error)]
pub enum ExportError {
    #[error(transparent)]
    Storage(#[from] ynh_storage::StorageError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("csv error: {0}")]
    Csv(#[from] csv::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("xlsx error: {0}")]
    Xlsx(#[from] rust_xlsxwriter::XlsxError),
    #[error("export cancelled")]
    Cancelled,
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T, E = ExportError> = std::result::Result<T, E>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Csv,
    Json,
    Xlsx,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Csv => "csv",
            ExportFormat::Json => "json",
            ExportFormat::Xlsx => "xlsx",
        }
    }
}

/// What to export. Selected rows, filtered results, a campaign or a niche are
/// all expressed as explorer queries (ids / filters / campaign_id / niche_slug).
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "entity", content = "query", rename_all = "snake_case")]
pub enum ExportScope {
    Channels(ChannelQuery),
    Videos(VideoQuery),
}

impl ExportScope {
    pub fn describe(&self) -> String {
        match self {
            ExportScope::Channels(q) => describe(
                "channels",
                q.ids.as_ref().map(Vec::len),
                q.campaign_id,
                q.niche_slug.as_deref(),
            ),
            ExportScope::Videos(q) => describe(
                "videos",
                q.ids.as_ref().map(Vec::len),
                q.campaign_id,
                q.niche_slug.as_deref(),
            ),
        }
    }
}

fn describe(
    entity: &str,
    ids: Option<usize>,
    campaign: Option<i64>,
    niche: Option<&str>,
) -> String {
    match (ids, campaign, niche) {
        (Some(n), _, _) => format!("{n} selected {entity}"),
        (None, Some(c), _) => format!("{entity} of campaign {c}"),
        (None, None, Some(n)) => format!("{entity} in niche {n}"),
        _ => format!("filtered {entity}"),
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ExportOptions {
    #[serde(default)]
    pub include_descriptions: bool,
}

#[derive(Debug, Clone)]
pub enum Cell {
    Text(Option<String>),
    Int(Option<i64>),
    Float(Option<f64>),
}

impl Cell {
    fn text(s: impl Into<String>) -> Cell {
        Cell::Text(Some(s.into()))
    }
    fn opt(s: Option<&str>) -> Cell {
        Cell::Text(s.map(String::from))
    }
    fn ts(t: Option<i64>) -> Cell {
        Cell::Text(t.and_then(to_rfc3339))
    }
}

/// Neutralises spreadsheet formula injection: values starting with `=`, `+`,
/// `-`, `@`, tab or carriage return are prefixed with a single quote (OWASP).
pub fn sanitize_spreadsheet_text(value: &str) -> String {
    match value.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{value}"),
        _ => value.to_string(),
    }
}

fn channel_columns() -> Vec<&'static str> {
    vec![
        "channel_id",
        "title",
        "handle",
        "url",
        "subscribers",
        "total_views",
        "video_count",
        "declared_country",
        "language",
        "channel_created_at",
        "first_discovered_at",
        "last_refreshed_at",
        "niches",
        "campaign_status",
        "video_id",
        "video_title",
        "video_url",
        "video_views",
        "video_likes",
        "video_comments",
        "video_duration_seconds",
        "video_published_at",
        "source",
    ]
}

fn channel_cells(r: &ChannelRow) -> Vec<Cell> {
    let v = r.video.as_ref();
    vec![
        Cell::text(&r.youtube_id),
        Cell::text(&r.title),
        Cell::opt(r.handle.as_deref()),
        Cell::text(&r.url),
        Cell::Int(r.subscriber_count),
        Cell::Int(r.view_count),
        Cell::Int(r.video_count),
        Cell::opt(r.country.as_deref()),
        Cell::opt(r.language.as_deref()),
        Cell::ts(r.published_at),
        Cell::ts(Some(r.first_discovered_at)),
        Cell::ts(r.last_refreshed_at),
        Cell::text(r.niches.join(";")),
        Cell::opt(r.campaign_status.as_deref()),
        Cell::opt(v.map(|v| v.youtube_id.as_str())),
        Cell::opt(v.map(|v| v.title.as_str())),
        Cell::opt(v.map(|v| v.url.as_str())),
        Cell::Int(v.and_then(|v| v.view_count)),
        Cell::Int(v.and_then(|v| v.like_count)),
        Cell::Int(v.and_then(|v| v.comment_count)),
        Cell::Int(v.and_then(|v| v.duration_seconds)),
        Cell::ts(v.and_then(|v| v.published_at)),
        Cell::text(&r.source),
    ]
}

fn video_columns(opts: &ExportOptions) -> Vec<&'static str> {
    let mut c = vec![
        "video_id",
        "title",
        "url",
        "views",
        "likes",
        "comments",
        "duration_seconds",
        "published_at",
        "content_type",
        "channel_id",
        "channel_title",
        "channel_handle",
        "channel_subscribers",
        "channel_country",
        "views_per_subscriber",
        "engagement_rate",
        "first_discovered_at",
        "last_refreshed_at",
        "source",
    ];
    if opts.include_descriptions {
        c.push("description");
    }
    c
}

fn video_cells(r: &VideoRow, opts: &ExportOptions) -> Vec<Cell> {
    let mut c = vec![
        Cell::text(&r.youtube_id),
        Cell::text(&r.title),
        Cell::text(&r.url),
        Cell::Int(r.view_count),
        Cell::Int(r.like_count),
        Cell::Int(r.comment_count),
        Cell::Int(r.duration_seconds),
        Cell::ts(r.published_at),
        Cell::text(&r.content_type),
        Cell::text(&r.channel.youtube_id),
        Cell::text(&r.channel.title),
        Cell::opt(r.channel.handle.as_deref()),
        Cell::Int(r.channel.subscriber_count),
        Cell::opt(r.channel.country.as_deref()),
        Cell::Float(r.views_per_subscriber),
        Cell::Float(r.engagement_rate),
        Cell::ts(Some(r.first_discovered_at)),
        Cell::ts(r.last_refreshed_at),
        Cell::text(&r.source),
    ];
    if opts.include_descriptions {
        c.push(Cell::opt(r.description.as_deref()));
    }
    c
}

trait Sink {
    fn header(&mut self, columns: &[&'static str]) -> Result<()>;
    fn row(&mut self, cells: &[Cell]) -> Result<()>;
    fn finish(self: Box<Self>) -> Result<()>;
}

struct CsvSink {
    w: csv::Writer<BufWriter<File>>,
}

impl Sink for CsvSink {
    fn header(&mut self, columns: &[&'static str]) -> Result<()> {
        self.w.write_record(columns)?;
        Ok(())
    }
    fn row(&mut self, cells: &[Cell]) -> Result<()> {
        let rec: Vec<String> = cells
            .iter()
            .map(|c| match c {
                Cell::Text(Some(s)) => sanitize_spreadsheet_text(s),
                Cell::Int(Some(n)) => n.to_string(),
                Cell::Float(Some(f)) => format!("{f:.6}"),
                _ => String::new(),
            })
            .collect();
        self.w.write_record(&rec)?;
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<()> {
        self.w.flush()?;
        Ok(())
    }
}

struct JsonSink {
    w: BufWriter<File>,
    columns: Vec<&'static str>,
    first: bool,
}

impl Sink for JsonSink {
    fn header(&mut self, columns: &[&'static str]) -> Result<()> {
        self.columns = columns.to_vec();
        self.w.write_all(b"[\n")?;
        Ok(())
    }
    fn row(&mut self, cells: &[Cell]) -> Result<()> {
        let mut obj = serde_json::Map::with_capacity(cells.len());
        for (k, c) in self.columns.iter().zip(cells) {
            let v = match c {
                Cell::Text(s) => s
                    .clone()
                    .map(serde_json::Value::String)
                    .unwrap_or(serde_json::Value::Null),
                Cell::Int(n) => n.map(Into::into).unwrap_or(serde_json::Value::Null),
                Cell::Float(f) => f
                    .and_then(serde_json::Number::from_f64)
                    .map(serde_json::Value::Number)
                    .unwrap_or(serde_json::Value::Null),
            };
            obj.insert((*k).to_string(), v);
        }
        if !self.first {
            self.w.write_all(b",\n")?;
        }
        self.first = false;
        serde_json::to_writer(&mut self.w, &obj)?;
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<()> {
        self.w.write_all(b"\n]\n")?;
        self.w.flush()?;
        Ok(())
    }
}

struct XlsxSink {
    workbook: rust_xlsxwriter::Workbook,
    path: PathBuf,
    row: u32,
}

impl XlsxSink {
    fn sheet(&mut self) -> Result<&mut rust_xlsxwriter::Worksheet> {
        Ok(self.workbook.worksheet_from_index(0)?)
    }
}

impl Sink for XlsxSink {
    fn header(&mut self, columns: &[&'static str]) -> Result<()> {
        let bold = rust_xlsxwriter::Format::new().set_bold();
        let sheet = self.sheet()?;
        for (i, c) in columns.iter().enumerate() {
            sheet.write_string_with_format(0, i as u16, *c, &bold)?;
        }
        self.row = 1;
        Ok(())
    }
    fn row(&mut self, cells: &[Cell]) -> Result<()> {
        let row = self.row;
        let sheet = self.sheet()?;
        for (i, c) in cells.iter().enumerate() {
            let col = i as u16;
            match c {
                // write_string never produces a formula; still sanitise for
                // consistency with CSV when the file is re-saved as CSV.
                Cell::Text(Some(s)) => {
                    sheet.write_string(row, col, sanitize_spreadsheet_text(s))?;
                }
                Cell::Int(Some(n)) => {
                    sheet.write_number(row, col, *n as f64)?;
                }
                Cell::Float(Some(f)) => {
                    sheet.write_number(row, col, *f)?;
                }
                _ => {}
            }
        }
        self.row += 1;
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<()> {
        let path = self.path.clone();
        self.workbook.save(&path)?;
        Ok(())
    }
}

fn temp_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".partial");
    PathBuf::from(p)
}

/// Streams the scope to `path`. `progress` is called after each page with the
/// cumulative row count. Returns the number of rows written.
pub fn export(
    conn: &Connection,
    scope: &ExportScope,
    format: ExportFormat,
    path: &Path,
    opts: &ExportOptions,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<u64> {
    let tmp = temp_path(path);
    let result = (|| -> Result<u64> {
        let mut sink: Box<dyn Sink> = match format {
            ExportFormat::Csv => Box::new(CsvSink {
                w: csv::Writer::from_writer(BufWriter::new(File::create(&tmp)?)),
            }),
            ExportFormat::Json => Box::new(JsonSink {
                w: BufWriter::new(File::create(&tmp)?),
                columns: vec![],
                first: true,
            }),
            ExportFormat::Xlsx => {
                let mut workbook = rust_xlsxwriter::Workbook::new();
                workbook
                    .add_worksheet_with_constant_memory()?
                    .set_name("data")?;
                Box::new(XlsxSink {
                    workbook,
                    path: tmp.clone(),
                    row: 0,
                })
            }
        };
        let mut rows = 0u64;
        match scope {
            ExportScope::Channels(q) => {
                sink.header(&channel_columns())?;
                let mut q = q.clone();
                q.limit = PAGE;
                q.cursor = None;
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(ExportError::Cancelled);
                    }
                    let page = query_channels(conn, &q)?;
                    for r in &page.rows {
                        check_xlsx_limit(format, rows)?;
                        sink.row(&channel_cells(r))?;
                        rows += 1;
                    }
                    progress(rows);
                    match page.next_cursor {
                        Some(c) => q.cursor = Some(c),
                        None => break,
                    }
                }
            }
            ExportScope::Videos(q) => {
                sink.header(&video_columns(opts))?;
                let mut q = q.clone();
                q.limit = PAGE;
                q.cursor = None;
                q.include_descriptions = opts.include_descriptions;
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(ExportError::Cancelled);
                    }
                    let page = query_videos(conn, &q)?;
                    for r in &page.rows {
                        check_xlsx_limit(format, rows)?;
                        sink.row(&video_cells(r, opts))?;
                        rows += 1;
                    }
                    progress(rows);
                    match page.next_cursor {
                        Some(c) => q.cursor = Some(c),
                        None => break,
                    }
                }
            }
        }
        sink.finish()?;
        Ok(rows)
    })();
    match result {
        Ok(rows) => {
            std::fs::rename(&tmp, path)?;
            Ok(rows)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn check_xlsx_limit(format: ExportFormat, rows: u64) -> Result<()> {
    if format == ExportFormat::Xlsx && rows >= XLSX_MAX_ROWS {
        return Err(ExportError::Invalid(
            "XLSX supports at most 1,048,575 data rows; use CSV or JSON for larger exports".into(),
        ));
    }
    Ok(())
}

/// Validates an output path chosen through the native save dialog.
pub fn validate_output_path(path: &Path, format: ExportFormat) -> Result<()> {
    if !path.is_absolute() {
        return Err(ExportError::Invalid("export path must be absolute".into()));
    }
    let ext_ok = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(format.extension()));
    if !ext_ok {
        return Err(ExportError::Invalid(format!(
            "export file must use the .{} extension",
            format.extension()
        )));
    }
    match path.parent() {
        Some(p) if p.is_dir() => Ok(()),
        _ => Err(ExportError::Invalid(
            "export directory does not exist".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_formulas() {
        assert_eq!(
            sanitize_spreadsheet_text("=HYPERLINK(\"x\")"),
            "'=HYPERLINK(\"x\")"
        );
        assert_eq!(sanitize_spreadsheet_text("+1"), "'+1");
        assert_eq!(sanitize_spreadsheet_text("-cmd"), "'-cmd");
        assert_eq!(sanitize_spreadsheet_text("@SUM"), "'@SUM");
        assert_eq!(sanitize_spreadsheet_text("normal"), "normal");
    }

    #[test]
    fn validates_paths() {
        let dir = tempfile::tempdir().unwrap();
        assert!(validate_output_path(&dir.path().join("a.csv"), ExportFormat::Csv).is_ok());
        assert!(validate_output_path(&dir.path().join("a.txt"), ExportFormat::Csv).is_err());
        assert!(validate_output_path(Path::new("relative.csv"), ExportFormat::Csv).is_err());
        assert!(
            validate_output_path(&dir.path().join("missing/a.csv"), ExportFormat::Csv).is_err()
        );
    }
}
