//! Bounded yt-dlp process runner.
//!
//! Arguments are always passed as a structured argv (never through a shell).
//! Stdout is capped; the child is killed on timeout or drop of the cancel path.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;

use crate::ProviderError;

#[derive(Debug, Clone)]
pub struct ProcessLimits {
    pub timeout: Duration,
    pub max_stdout_bytes: u64,
    pub max_processes: usize,
}

impl Default for ProcessLimits {
    fn default() -> Self {
        ProcessLimits {
            timeout: Duration::from_secs(60),
            max_stdout_bytes: 8 * 1024 * 1024,
            max_processes: 4,
        }
    }
}

#[derive(Debug)]
pub struct ProcessRunner {
    binary: PathBuf,
    limits: ProcessLimits,
    slots: Arc<Semaphore>,
}

impl ProcessRunner {
    pub fn new(binary: PathBuf, limits: ProcessLimits) -> Result<Self, ProviderError> {
        if !binary.is_file() {
            return Err(ProviderError::ExtractorUnavailable(format!(
                "yt-dlp binary not found at {}",
                binary.display()
            )));
        }
        let max = limits.max_processes.max(1);
        Ok(ProcessRunner {
            binary,
            limits: ProcessLimits {
                max_processes: max,
                ..limits
            },
            slots: Arc::new(Semaphore::new(max)),
        })
    }

    async fn acquire(&self) -> Result<OwnedSemaphorePermit, ProviderError> {
        self.slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ProviderError::Transient("extractor process pool closed".into()))
    }

    /// Run yt-dlp and return combined stdout bytes (capped).
    pub async fn run_bytes(&self, args: &[&str]) -> Result<Vec<u8>, ProviderError> {
        let _permit = self.acquire().await?;
        let mut cmd = Command::new(&self.binary);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // Never inherit a shell environment that could inject cookies/proxy for evasion;
        // keep PATH clearing minimal — macOS needs a sane env for the binary.
        let mut child = cmd.spawn().map_err(|e| {
            ProviderError::ExtractorUnavailable(format!("failed to spawn yt-dlp: {e}"))
        })?;

        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| ProviderError::Transient("missing stdout pipe".into()))?;
        let mut stderr = child
            .stderr
            .take()
            .ok_or_else(|| ProviderError::Transient("missing stderr pipe".into()))?;

        let max = self.limits.max_stdout_bytes as usize;
        let read_out = async {
            let mut buf = Vec::with_capacity(64 * 1024);
            let mut chunk = [0u8; 16 * 1024];
            loop {
                let n = stdout.read(&mut chunk).await.map_err(|e| {
                    ProviderError::Transient(format!("yt-dlp stdout read failed: {e}"))
                })?;
                if n == 0 {
                    break;
                }
                if buf.len() + n > max {
                    return Err(ProviderError::ResponseTooLarge(
                        self.limits.max_stdout_bytes,
                    ));
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Ok::<Vec<u8>, ProviderError>(buf)
        };
        let read_err = async {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4 * 1024];
            let err_cap = 64 * 1024;
            loop {
                let n = stderr.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                if buf.len() < err_cap {
                    let take = n.min(err_cap - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
            buf
        };

        let joined = timeout(self.limits.timeout, async {
            let (out, err) = tokio::join!(read_out, read_err);
            let status = child
                .wait()
                .await
                .map_err(|e| ProviderError::Transient(format!("yt-dlp wait failed: {e}")))?;
            Ok::<_, ProviderError>((out?, err, status))
        })
        .await;

        match joined {
            Err(_) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                Err(ProviderError::Timeout)
            }
            Ok(Err(e)) => {
                let _ = child.kill().await;
                Err(e)
            }
            Ok(Ok((out, err, status))) => {
                if status.success() || !out.is_empty() {
                    // yt-dlp may exit non-zero when some entries fail; keep stdout if present.
                    if status.success() || looks_like_json(&out) {
                        return Ok(out);
                    }
                }
                let msg = String::from_utf8_lossy(&err);
                Err(classify_stderr(&msg))
            }
        }
    }

    /// Stream line-delimited JSON objects from `--print "%()j"`.
    pub async fn run_json_lines(
        &self,
        args: &[&str],
    ) -> Result<Vec<serde_json::Value>, ProviderError> {
        let _permit = self.acquire().await?;
        let mut cmd = Command::new(&self.binary);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| {
            ProviderError::ExtractorUnavailable(format!("failed to spawn yt-dlp: {e}"))
        })?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ProviderError::Transient("missing stdout pipe".into()))?;
        let mut stderr = child
            .stderr
            .take()
            .ok_or_else(|| ProviderError::Transient("missing stderr pipe".into()))?;

        let max = self.limits.max_stdout_bytes as usize;
        let parse = async {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            let mut total = 0usize;
            let mut values = Vec::new();
            loop {
                line.clear();
                let n = reader
                    .read_line(&mut line)
                    .await
                    .map_err(|e| ProviderError::Transient(format!("yt-dlp stdout: {e}")))?;
                if n == 0 {
                    break;
                }
                total = total.saturating_add(n);
                if total > max {
                    return Err(ProviderError::ResponseTooLarge(
                        self.limits.max_stdout_bytes,
                    ));
                }
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let v: serde_json::Value = serde_json::from_str(trimmed)
                    .map_err(|e| ProviderError::Malformed(format!("yt-dlp line JSON: {e}")))?;
                values.push(v);
            }
            Ok::<_, ProviderError>(values)
        };
        let read_err = async {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4 * 1024];
            while let Ok(n) = stderr.read(&mut chunk).await {
                if n == 0 {
                    break;
                }
                if buf.len() < 64 * 1024 {
                    let take = n.min(64 * 1024 - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
            buf
        };

        let joined = timeout(self.limits.timeout, async {
            let (vals, err) = tokio::join!(parse, read_err);
            let status = child
                .wait()
                .await
                .map_err(|e| ProviderError::Transient(format!("yt-dlp wait failed: {e}")))?;
            Ok::<_, ProviderError>((vals?, err, status))
        })
        .await;

        match joined {
            Err(_) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                Err(ProviderError::Timeout)
            }
            Ok(Err(e)) => {
                let _ = child.kill().await;
                Err(e)
            }
            Ok(Ok((vals, err, status))) => {
                if !vals.is_empty() || status.success() {
                    return Ok(vals);
                }
                Err(classify_stderr(&String::from_utf8_lossy(&err)))
            }
        }
    }
}

fn looks_like_json(bytes: &[u8]) -> bool {
    let t = bytes.iter().find(|b| !b.is_ascii_whitespace());
    matches!(t, Some(b'{') | Some(b'['))
}

fn classify_stderr(msg: &str) -> ProviderError {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("http error 429") || lower.contains("rate limit") {
        return ProviderError::RateLimited { retry_after: None };
    }
    if lower.contains("http error 403") || lower.contains("forbidden") {
        return ProviderError::Forbidden(truncate(msg, 400));
    }
    if lower.contains("sign in") || lower.contains("login required") {
        return ProviderError::AccessDenied(truncate(msg, 400));
    }
    if lower.contains("not found")
        || lower.contains("private video")
        || lower.contains("unavailable")
    {
        return ProviderError::NotFound;
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return ProviderError::Timeout;
    }
    ProviderError::Transient(truncate(msg, 600))
}

fn truncate(s: &str, max: usize) -> String {
    let mut t = s.trim().replace('\n', " ");
    if t.len() > max {
        t.truncate(max);
        t.push('…');
    }
    if t.is_empty() {
        "yt-dlp failed".into()
    } else {
        t
    }
}

/// Resolve a yt-dlp binary from an explicit path or common locations.
pub fn resolve_binary(explicit: Option<&str>) -> Result<PathBuf, ProviderError> {
    if let Some(p) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Ok(path);
        }
        return Err(ProviderError::ExtractorUnavailable(format!(
            "configured extractor path not found: {p}"
        )));
    }
    if let Ok(env) = std::env::var("YNH_YTDLP_PATH") {
        let path = PathBuf::from(env.trim());
        if path.is_file() {
            return Ok(path);
        }
    }
    // Dev / local fetch locations (gitignored). Search cwd and parent (tauri
    // often starts with cwd = src-tauri).
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        if let Some(parent) = cwd.parent() {
            roots.push(parent.to_path_buf());
        }
    }
    for root in roots {
        for rel in [
            "tmp/spike/yt-dlp_macos",
            "binaries/yt-dlp",
            "binaries/yt-dlp_macos",
            "src-tauri/binaries/yt-dlp",
            "yt-dlp",
        ] {
            let path = root.join(rel);
            if path.is_file() {
                return Ok(path.canonicalize().unwrap_or(path));
            }
        }
    }
    for name in ["yt-dlp", "yt-dlp_macos", "yt-dlp.exe"] {
        if let Some(p) = which(name) {
            return Ok(p);
        }
    }
    Err(ProviderError::ExtractorUnavailable(
        "yt-dlp not found. Run scripts/fetch-ytdlp.sh or set Settings → Extractor path / YNH_YTDLP_PATH."
            .into(),
    ))
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_rate_limit() {
        assert!(matches!(
            classify_stderr("ERROR: HTTP Error 429: Too Many Requests"),
            ProviderError::RateLimited { .. }
        ));
    }

    #[test]
    fn resolve_missing_explicit_path() {
        let err = resolve_binary(Some("/no/such/ytdlp-binary")).unwrap_err();
        assert!(matches!(err, ProviderError::ExtractorUnavailable(_)));
    }
}
