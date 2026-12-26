use std::{
    fs::{self, File},
    io::{Read, SeekFrom},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Context, Result};
use flate2::read::GzDecoder;
use futures_util::{future::try_join_all, StreamExt};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::sync::RwLock;

use crate::models::{
    ensure_active_if_none, find_catalog_entry, is_model_installed, DownloadProgress,
    ModelCatalogEntry, ModelFileSpec,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

const PARALLEL_THRESHOLD: u64 = 16 * 1024 * 1024;
const CHUNK_SIZE: u64 = 4 * 1024 * 1024;
const PARALLEL_WORKERS: usize = 4;
const MAX_RETRIES: usize = 6;
const PROBE_MAX_ATTEMPTS: usize = 3;
const PROGRESS_THROTTLE_BYTES: u64 = 128 * 1024;
const PROGRESS_THROTTLE_INTERVAL: Duration = Duration::from_millis(120);

struct ProgressState<F: FnMut(DownloadProgress) + Send> {
    model_id: String,
    total_bytes: u64,
    on_progress: F,
    last_emit: Instant,
    bytes_since_emit: u64,
}

struct ProgressSink<F: FnMut(DownloadProgress) + Send> {
    inner: Mutex<ProgressState<F>>,
}

impl<F: FnMut(DownloadProgress) + Send> ProgressSink<F> {
    fn new(model_id: &str, total_bytes: u64, on_progress: F) -> Self {
        Self {
            inner: Mutex::new(ProgressState {
                model_id: model_id.to_string(),
                total_bytes,
                on_progress,
                last_emit: Instant::now(),
                bytes_since_emit: 0,
            }),
        }
    }

    fn emit_phase(&self, downloaded_bytes: u64, phase: &str, error: Option<String>) {
        if let Ok(mut guard) = self.inner.lock() {
            let model_id = guard.model_id.clone();
            let total_bytes = guard.total_bytes;
            (guard.on_progress)(DownloadProgress {
                id: model_id,
                downloaded_bytes,
                total_bytes: Some(total_bytes),
                phase: phase.to_string(),
                error,
            });
            guard.last_emit = Instant::now();
            guard.bytes_since_emit = 0;
        }
    }

    fn maybe_emit_downloading(&self, downloaded_bytes: u64, delta_bytes: u64) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.bytes_since_emit = guard.bytes_since_emit.saturating_add(delta_bytes);
            if guard.bytes_since_emit >= PROGRESS_THROTTLE_BYTES
                || guard.last_emit.elapsed() >= PROGRESS_THROTTLE_INTERVAL
            {
                let model_id = guard.model_id.clone();
                let total_bytes = guard.total_bytes;
                (guard.on_progress)(DownloadProgress {
                    id: model_id,
                    downloaded_bytes,
                    total_bytes: Some(total_bytes),
                    phase: "downloading".to_string(),
                    error: None,
                });
                guard.last_emit = Instant::now();
                guard.bytes_since_emit = 0;
            }
        }
    }
}

fn emit_progress<F: FnMut(DownloadProgress)>(
    on_progress: &mut F,
    id: &str,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    phase: &str,
    error: Option<String>,
) {
    on_progress(DownloadProgress {
        id: id.to_string(),
        downloaded_bytes,
        total_bytes,
        phase: phase.to_string(),
        error,
    });
}

fn check_cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("Download cancelled");
    }
    Ok(())
}

async fn sleep_with_cancel(dur: Duration, cancel: &AtomicBool) -> Result<()> {
    let mut remaining = dur;
    let step = Duration::from_millis(100);
    while !remaining.is_zero() {
        check_cancelled(cancel)?;
        let slice = remaining.min(step);
        tokio::time::sleep(slice).await;
        remaining = remaining.saturating_sub(slice);
    }
    check_cancelled(cancel)
}

fn retry_backoff(attempt: usize) -> Duration {
    const SECS: [u64; 5] = [1, 2, 4, 6, 8];
    Duration::from_secs(SECS.get(attempt).copied().unwrap_or(8))
}

fn is_transient_status(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status == reqwest::StatusCode::REQUEST_TIMEOUT
        || status.is_server_error()
}

fn write_all_at(file: &File, offset: u64, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.write_all_at(data, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut offset = offset;
        let mut data = data;
        while !data.is_empty() {
            let n = file.seek_write(data, offset)?;
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "failed to write whole buffer",
                ));
            }
            offset = offset.saturating_add(n as u64);
            data = &data[n..];
        }
        Ok(())
    }
}

/// Builds a `rustls::ClientConfig` backed by bundled `webpki-roots` Mozilla CAs.
pub fn build_webpki_rustls_config() -> Result<rustls::ClientConfig> {
    let provider = rustls::crypto::CryptoProvider::get_default()
        .cloned()
        .unwrap_or_else(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()));

    let root_store = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };

    let mut cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .context("Failed to configure default TLS protocol versions")?
        .with_root_certificates(root_store)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(cfg)
}

fn build_http_client() -> Result<reqwest::Client> {
    let builder = reqwest::Client::builder()
        .user_agent("notes-p2p/0.2")
        .http1_only()
        .pool_idle_timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30));

    #[cfg(target_os = "android")]
    let builder = builder.tls_backend_preconfigured(build_webpki_rustls_config()?);

    builder.build().context("Failed to build HTTP client")
}

/// Removes any leftover `.tmp-*` or `.old-*` directories inside `models_dir`.
pub fn cleanup_stale_tmp_dirs(models_dir: &Path) {
    let Ok(entries) = fs::read_dir(models_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if !is_dir {
            continue;
        }
        if let Some(name) = entry.file_name().to_str() {
            if name.starts_with(".tmp-") || name.starts_with(".old-") {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn verify_file_sha256_inner(
    path: &Path,
    expected_hex: &str,
    cancel: Option<&AtomicBool>,
) -> Result<()> {
    let mut file = File::open(path)
        .with_context(|| format!("Failed to open {} for checksum verification", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        if let Some(flag) = cancel {
            check_cancelled(flag)?;
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = hex_encode(&hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected_hex) {
        bail!(
            "SHA-256 mismatch for {}: expected {}, got {}",
            path.display(),
            expected_hex,
            actual
        );
    }
    Ok(())
}

pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<()> {
    verify_file_sha256_inner(path, expected_hex, None)
}

/// Safely extracts a `.tar.gz` archive into `dest_dir`, stripping a single top-level directory
/// if every entry shares it, and rejecting any path traversal or special link entries.
pub fn extract_tar_gz(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    let file = File::open(archive_path)
        .with_context(|| format!("Failed to open archive {}", archive_path.display()))?;
    let gz = GzDecoder::new(file);
    let mut archive = tar::Archive::new(gz);
    let staging = dest_dir.join(".extract-staging");
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;

    for entry in archive.entries()? {
        let mut entry = entry?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            bail!("Refusing symlink/hardlink entry inside model archive");
        }
        let rel_path = entry.path()?.into_owned();
        let mut clean = PathBuf::new();
        for comp in rel_path.components() {
            match comp {
                Component::Normal(part) => clean.push(part),
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    bail!("Unsafe path in archive: {}", rel_path.display());
                }
            }
        }
        if clean.as_os_str().is_empty() {
            continue;
        }
        let out_path = staging.join(&clean);
        if entry_type.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else if entry_type.is_file() {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            entry.unpack(&out_path)?;
        }
    }

    // If staging contains a single top-level directory, unwrap it into dest_dir.
    let top_entries: Vec<PathBuf> = fs::read_dir(&staging)?
        .filter_map(|r| r.ok().map(|e| e.path()))
        .collect();
    let source_root = if top_entries.len() == 1 && top_entries[0].is_dir() {
        top_entries[0].clone()
    } else {
        staging.clone()
    };

    for item in fs::read_dir(&source_root)? {
        let item = item?;
        let dst = dest_dir.join(item.file_name());
        if dst.exists() {
            if dst.is_dir() {
                fs::remove_dir_all(&dst)?;
            } else {
                fs::remove_file(&dst)?;
            }
        }
        fs::rename(item.path(), dst)?;
    }

    fs::remove_dir_all(&staging)?;
    Ok(())
}

fn parse_probe_content_range(header_val: &str, expected_total: u64) -> bool {
    let trimmed = header_val.trim();
    let Some((unit, rest)) = trimmed.split_once(char::is_whitespace) else {
        return false;
    };
    if !unit.eq_ignore_ascii_case("bytes") {
        return false;
    }
    let Some((range_part, total_part)) = rest.trim().split_once('/') else {
        return false;
    };
    if range_part.trim() != "0-0" {
        return false;
    }
    total_part.trim().parse::<u64>() == Ok(expected_total)
}

async fn probe_range_support(
    client: &reqwest::Client,
    spec: &ModelFileSpec,
    cancel: &AtomicBool,
) -> Result<Option<reqwest::Url>> {
    for attempt in 0..PROBE_MAX_ATTEMPTS {
        check_cancelled(cancel)?;
        let resp = match client
            .get(spec.url)
            .header(reqwest::header::RANGE, "bytes=0-0")
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                if e.is_builder() || attempt + 1 == PROBE_MAX_ATTEMPTS {
                    return Err(e).with_context(|| format!("Probe request failed for {}", spec.url));
                }
                sleep_with_cancel(retry_backoff(attempt), cancel).await?;
                continue;
            }
        };

        let status = resp.status();
        if is_transient_status(status) {
            if attempt + 1 == PROBE_MAX_ATTEMPTS {
                bail!("HTTP {} probing {}", status, spec.url);
            }
            sleep_with_cancel(retry_backoff(attempt), cancel).await?;
            continue;
        }

        if status == reqwest::StatusCode::PARTIAL_CONTENT {
            let valid_range = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| parse_probe_content_range(v, spec.size_bytes));
            let resolved_url = resp.url().clone();
            if valid_range {
                let _ = resp.bytes().await;
                return Ok(Some(resolved_url));
            }
            return Ok(None);
        }

        if status == reqwest::StatusCode::OK
            || status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE
            || status == reqwest::StatusCode::NOT_IMPLEMENTED
        {
            return Ok(None);
        }

        bail!("HTTP {} probing {}", status, spec.url);
    }

    Ok(None)
}

#[allow(clippy::too_many_arguments)]
async fn download_chunk_with_retries<F: FnMut(DownloadProgress) + Send>(
    client: &reqwest::Client,
    spec_url: &str,
    resolved_url: &RwLock<reqwest::Url>,
    start: u64,
    end: u64,
    file: &Arc<File>,
    downloaded_so_far: &AtomicU64,
    progress: &ProgressSink<F>,
    cancel: &AtomicBool,
) -> Result<()> {
    let expected_len = (end - start + 1) as usize;
    let range_header = format!("bytes={start}-{end}");
    let mut force_origin = false;

    for attempt in 0..=MAX_RETRIES {
        check_cancelled(cancel)?;
        let mut req = if force_origin {
            client.get(spec_url)
        } else {
            let url = resolved_url.read().await.clone();
            client.get(url)
        };
        if attempt > 0 {
            req = req.header(reqwest::header::CONNECTION, "close");
        }

        let response = match req.header(reqwest::header::RANGE, &range_header).send().await {
            Ok(r) => r,
            Err(e) => {
                if e.is_builder() || attempt == MAX_RETRIES {
                    return Err(e).with_context(|| {
                        format!("Chunk {start}-{end} request failed for {spec_url}")
                    });
                }
                force_origin = true;
                sleep_with_cancel(retry_backoff(attempt), cancel).await?;
                continue;
            }
        };

        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED
            || status == reqwest::StatusCode::FORBIDDEN
            || status == reqwest::StatusCode::GONE
        {
            if attempt == MAX_RETRIES {
                bail!("HTTP {status} downloading chunk {start}-{end} of {spec_url}");
            }
            force_origin = true;
            sleep_with_cancel(retry_backoff(attempt), cancel).await?;
            continue;
        }

        if is_transient_status(status) {
            if attempt == MAX_RETRIES {
                bail!("HTTP {status} downloading chunk {start}-{end} of {spec_url}");
            }
            force_origin = true;
            sleep_with_cancel(retry_backoff(attempt), cancel).await?;
            continue;
        }

        if status != reqwest::StatusCode::PARTIAL_CONTENT {
            bail!(
                "Unexpected HTTP {status} (expected 206) for chunk {start}-{end} of {spec_url}"
            );
        }

        let final_url = response.url().clone();
        if force_origin || *resolved_url.read().await != final_url {
            *resolved_url.write().await = final_url;
        }

        let mut stream = response.bytes_stream();
        let mut buf = Vec::with_capacity(expected_len);
        let mut attempt_bytes = 0u64;
        let mut stream_err: Option<anyhow::Error> = None;

        while let Some(item) = stream.next().await {
            if cancel.load(Ordering::Relaxed) {
                if attempt_bytes > 0 {
                    downloaded_so_far.fetch_sub(attempt_bytes, Ordering::Relaxed);
                }
                bail!("Download cancelled");
            }
            match item {
                Ok(bytes) => {
                    if buf.len() + bytes.len() > expected_len {
                        stream_err = Some(anyhow!(
                            "Chunk {start}-{end} exceeded expected length {expected_len} bytes"
                        ));
                        break;
                    }
                    buf.extend_from_slice(&bytes);
                    let n = bytes.len() as u64;
                    attempt_bytes = attempt_bytes.saturating_add(n);
                    let total_now = downloaded_so_far.fetch_add(n, Ordering::Relaxed) + n;
                    progress.maybe_emit_downloading(total_now, n);
                }
                Err(e) => {
                    stream_err = Some(anyhow!(e).context(format!(
                        "Stream error on chunk {start}-{end} of {spec_url}"
                    )));
                    break;
                }
            }
        }

        if stream_err.is_none() && buf.len() != expected_len {
            stream_err = Some(anyhow!(
                "Truncated chunk {start}-{end}: expected {expected_len} bytes, got {}",
                buf.len()
            ));
        }

        if let Some(err) = stream_err {
            if attempt_bytes > 0 {
                downloaded_so_far.fetch_sub(attempt_bytes, Ordering::Relaxed);
            }
            if attempt == MAX_RETRIES {
                return Err(err);
            }
            tracing::debug!(
                "Retrying chunk {start}-{end} (attempt {}/{}): {err:#}",
                attempt + 1,
                MAX_RETRIES
            );
            force_origin = true;
            sleep_with_cancel(retry_backoff(attempt), cancel).await?;
            continue;
        }

        let file_clone = Arc::clone(file);
        tokio::task::spawn_blocking(move || write_all_at(&file_clone, start, &buf))
            .await
            .context("Chunk write task panicked")?
            .with_context(|| format!("Failed writing chunk {start}-{end} to disk"))?;

        return Ok(());
    }

    unreachable!("chunk retry loop always returns")
}

async fn download_parallel_chunks<F: FnMut(DownloadProgress) + Send>(
    client: &reqwest::Client,
    spec: &ModelFileSpec,
    initial_resolved_url: reqwest::Url,
    part_path: &Path,
    downloaded_so_far: &Arc<AtomicU64>,
    progress: &Arc<ProgressSink<F>>,
    cancel: &AtomicBool,
) -> Result<()> {
    check_cancelled(cancel)?;
    if let Some(parent) = part_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let part_path_owned = part_path.to_path_buf();
    let expected_size = spec.size_bytes;
    let file = tokio::task::spawn_blocking(move || -> Result<Arc<File>> {
        let f = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part_path_owned)
            .with_context(|| format!("Failed to create {}", part_path_owned.display()))?;
        f.set_len(expected_size).with_context(|| {
            format!(
                "Failed to preallocate {} bytes for {}",
                expected_size,
                part_path_owned.display()
            )
        })?;
        Ok(Arc::new(f))
    })
    .await
    .context("Preallocation task panicked")??;

    let mut chunks = Vec::new();
    let mut offset = 0u64;
    while offset < spec.size_bytes {
        let end = (offset + CHUNK_SIZE - 1).min(spec.size_bytes - 1);
        chunks.push((offset, end));
        offset = end + 1;
    }

    let chunks = Arc::new(chunks);
    let next_idx = Arc::new(AtomicUsize::new(0));
    let resolved_url = Arc::new(RwLock::new(initial_resolved_url));
    let worker_count = PARALLEL_WORKERS.min(chunks.len());

    let workers = (0..worker_count).map(|_| {
        let chunks = Arc::clone(&chunks);
        let next_idx = Arc::clone(&next_idx);
        let resolved_url = Arc::clone(&resolved_url);
        let file = Arc::clone(&file);
        let downloaded_so_far = Arc::clone(downloaded_so_far);
        let progress = Arc::clone(progress);
        async move {
            loop {
                check_cancelled(cancel)?;
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= chunks.len() {
                    break;
                }
                let (start, end) = chunks[idx];
                download_chunk_with_retries(
                    client,
                    spec.url,
                    &resolved_url,
                    start,
                    end,
                    &file,
                    &downloaded_so_far,
                    &progress,
                    cancel,
                )
                .await?;
            }
            Ok::<(), anyhow::Error>(())
        }
    });

    try_join_all(workers).await?;

    let file_sync = Arc::clone(&file);
    tokio::task::spawn_blocking(move || file_sync.sync_all())
        .await
        .context("File sync task panicked")?
        .with_context(|| format!("Failed to sync {}", part_path.display()))?;

    Ok(())
}

async fn download_sequential_resumable<F: FnMut(DownloadProgress) + Send>(
    client: &reqwest::Client,
    spec: &ModelFileSpec,
    part_path: &Path,
    downloaded_so_far: &AtomicU64,
    progress: &ProgressSink<F>,
    cancel: &AtomicBool,
) -> Result<()> {
    check_cancelled(cancel)?;
    if let Some(parent) = part_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(part_path)
        .await
        .with_context(|| format!("Failed to create {}", part_path.display()))?;

    let mut file_bytes = 0u64;
    let mut expected_len = spec.size_bytes;

    for attempt in 0..=MAX_RETRIES {
        check_cancelled(cancel)?;
        if expected_len > 0 && file_bytes >= expected_len {
            break;
        }

        let mut req = client.get(spec.url);
        if attempt > 0 {
            req = req.header(reqwest::header::CONNECTION, "close");
        }
        if file_bytes > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={file_bytes}-"));
        }

        let response = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                if e.is_builder() || attempt == MAX_RETRIES {
                    return Err(e).with_context(|| format!("Request failed for {}", spec.url));
                }
                sleep_with_cancel(retry_backoff(attempt), cancel).await?;
                continue;
            }
        };

        let status = response.status();
        if is_transient_status(status) {
            if attempt == MAX_RETRIES {
                bail!("HTTP {status} downloading {}", spec.url);
            }
            sleep_with_cancel(retry_backoff(attempt), cancel).await?;
            continue;
        }

        if file_bytes > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT {
            file.seek(SeekFrom::Start(file_bytes)).await?;
        } else if file_bytes > 0 && status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            // Already at EOF on upstream; let downstream size + SHA-256 verification validate it.
            break;
        } else if status == reqwest::StatusCode::OK {
            if let Some(cl) = response.content_length() {
                if cl > 0 {
                    expected_len = cl;
                }
            }
            if file_bytes > 0 {
                file.set_len(0).await?;
                file.seek(SeekFrom::Start(0)).await?;
                downloaded_so_far.fetch_sub(file_bytes, Ordering::Relaxed);
                file_bytes = 0;
            }
        } else {
            bail!("HTTP {status} downloading {}", spec.url);
        }

        let mut stream = response.bytes_stream();
        let mut stream_err: Option<anyhow::Error> = None;

        while let Some(item) = stream.next().await {
            check_cancelled(cancel)?;
            match item {
                Ok(chunk) => {
                    file.write_all(&chunk).await?;
                    let len = chunk.len() as u64;
                    file_bytes = file_bytes.saturating_add(len);
                    let total_now = downloaded_so_far.fetch_add(len, Ordering::Relaxed) + len;
                    progress.maybe_emit_downloading(total_now, len);
                }
                Err(e) => {
                    stream_err =
                        Some(anyhow!(e).context(format!("Stream error reading {}", spec.url)));
                    break;
                }
            }
        }

        if let Some(err) = stream_err {
            if attempt == MAX_RETRIES {
                return Err(err);
            }
            tracing::debug!(
                "Retrying sequential download of {} from byte {} (attempt {}/{}): {err:#}",
                spec.relative_path,
                file_bytes,
                attempt + 1,
                MAX_RETRIES
            );
            sleep_with_cancel(retry_backoff(attempt), cancel).await?;
            continue;
        }

        if expected_len > 0 && file_bytes < expected_len && attempt < MAX_RETRIES {
            sleep_with_cancel(retry_backoff(attempt), cancel).await?;
            continue;
        }
        break;
    }

    file.flush().await?;
    file.sync_all().await?;
    Ok(())
}

async fn download_single_file<F: FnMut(DownloadProgress) + Send>(
    client: &reqwest::Client,
    spec: &ModelFileSpec,
    part_path: &Path,
    downloaded_so_far: &Arc<AtomicU64>,
    progress: &Arc<ProgressSink<F>>,
    cancel: &AtomicBool,
) -> Result<()> {
    check_cancelled(cancel)?;
    if spec.size_bytes >= PARALLEL_THRESHOLD {
        if let Some(resolved_url) = probe_range_support(client, spec, cancel).await? {
            return download_parallel_chunks(
                client,
                spec,
                resolved_url,
                part_path,
                downloaded_so_far,
                progress,
                cancel,
            )
            .await;
        }
    }

    download_sequential_resumable(
        client,
        spec,
        part_path,
        downloaded_so_far,
        progress,
        cancel,
    )
    .await
}

/// Downloads, verifies, extracts (if needed), and atomically installs `model_id` into `models_dir`.
pub async fn download_model<F: FnMut(DownloadProgress) + Send>(
    models_dir: &Path,
    model_id: &str,
    cancel: &Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<()> {
    let entry: &'static ModelCatalogEntry = match find_catalog_entry(model_id) {
        Ok(e) => e,
        Err(err) => {
            emit_progress(
                &mut on_progress,
                model_id,
                0,
                None,
                "error",
                Some(format!("{err:#}")),
            );
            return Err(err);
        }
    };

    let total_bytes = entry.total_size_bytes();
    if let Err(err) = fs::create_dir_all(models_dir) {
        emit_progress(
            &mut on_progress,
            entry.id,
            0,
            Some(total_bytes),
            "error",
            Some(format!("{err:#}")),
        );
        return Err(err.into());
    }

    let progress = Arc::new(ProgressSink::new(entry.id, total_bytes, on_progress));
    progress.emit_phase(0, "downloading", None);

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let staging_dir = models_dir.join(format!(".tmp-{}-{}-{}", entry.id, std::process::id(), seq));
    if staging_dir.exists() {
        let _ = fs::remove_dir_all(&staging_dir);
    }

    let res = download_into_staging(
        models_dir,
        &staging_dir,
        entry,
        cancel,
        &progress,
    )
    .await;

    match res {
        Ok(()) => {
            progress.emit_phase(total_bytes, "done", None);
            Ok(())
        }
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            progress.emit_phase(0, "error", Some(format!("{err:#}")));
            Err(err)
        }
    }
}

async fn download_into_staging<F: FnMut(DownloadProgress) + Send>(
    models_dir: &Path,
    staging_dir: &Path,
    entry: &'static ModelCatalogEntry,
    cancel: &Arc<AtomicBool>,
    progress: &Arc<ProgressSink<F>>,
) -> Result<()> {
    fs::create_dir_all(staging_dir)?;
    let client = build_http_client()?;

    let downloaded_so_far = Arc::new(AtomicU64::new(0));
    let mut part_records: Vec<(PathBuf, PathBuf, &'static ModelFileSpec)> = Vec::new();

    for spec in entry.files {
        let final_rel = staging_dir.join(spec.relative_path);
        let part_path = staging_dir.join(format!("{}.part", spec.relative_path));
        download_single_file(
            &client,
            spec,
            &part_path,
            &downloaded_so_far,
            progress,
            cancel,
        )
        .await?;

        let current_downloaded = downloaded_so_far.load(Ordering::Relaxed);
        progress.emit_phase(current_downloaded, "downloading", None);
        part_records.push((part_path, final_rel, spec));
    }

    check_cancelled(cancel)?;
    let downloaded_total = downloaded_so_far.load(Ordering::Relaxed);
    progress.emit_phase(downloaded_total, "verifying", None);

    let verify_records = part_records.clone();
    let cancel_verify = Arc::clone(cancel);
    tokio::task::spawn_blocking(move || -> Result<()> {
        for (part_path, final_rel, spec) in &verify_records {
            check_cancelled(&cancel_verify)?;
            let actual_len = fs::metadata(part_path)?.len();
            if actual_len != spec.size_bytes {
                bail!(
                    "Size mismatch for {}: expected {} bytes, got {}",
                    spec.relative_path,
                    spec.size_bytes,
                    actual_len
                );
            }
            verify_file_sha256_inner(part_path, spec.sha256, Some(&cancel_verify))?;
            if let Some(parent) = final_rel.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(part_path, final_rel)?;
        }
        Ok(())
    })
    .await
    .context("Verification task panicked")??;

    check_cancelled(cancel)?;
    let has_archives = entry.files.iter().any(|f| f.is_tar_gz);
    if has_archives {
        progress.emit_phase(downloaded_total, "extracting", None);

        let extract_records = part_records;
        let staging_owned = staging_dir.to_path_buf();
        let cancel_extract = Arc::clone(cancel);
        tokio::task::spawn_blocking(move || -> Result<()> {
            for (_, final_rel, spec) in &extract_records {
                check_cancelled(&cancel_extract)?;
                if spec.is_tar_gz {
                    extract_tar_gz(final_rel, &staging_owned)?;
                    let _ = fs::remove_file(final_rel);
                }
            }
            Ok(())
        })
        .await
        .context("Extraction task panicked")??;
    }

    let final_dir = models_dir.join(entry.id);
    if final_dir.exists() {
        let backup_dir = models_dir.join(format!(".old-{}-{}", entry.id, std::process::id()));
        if backup_dir.exists() {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        fs::rename(&final_dir, &backup_dir)?;
        if let Err(e) = fs::rename(staging_dir, &final_dir) {
            let _ = fs::rename(&backup_dir, &final_dir);
            return Err(anyhow!("Failed to install model {}: {e}", entry.id));
        }
        let _ = fs::remove_dir_all(&backup_dir);
    } else {
        fs::rename(staging_dir, &final_dir)?;
    }

    if !is_model_installed(models_dir, entry.id) {
        bail!(
            "Downloaded model '{}' is missing required files after installation",
            entry.id
        );
    }

    ensure_active_if_none(models_dir, entry.id)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};

    #[test]
    fn webpki_rustls_client_builds() {
        let cfg = build_webpki_rustls_config().unwrap();
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(cfg)
            .build();
        assert!(client.is_ok());
    }

    #[test]
    fn cleanup_stale_tmp_dirs_removes_only_tmp_and_old() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join(".tmp-foo")).unwrap();
        fs::write(root.join(".tmp-foo/partial.bin"), b"123").unwrap();
        fs::create_dir_all(root.join(".old-bar")).unwrap();
        fs::write(root.join(".old-bar/old.bin"), b"456").unwrap();
        fs::create_dir_all(root.join("gigaam-v3")).unwrap();
        fs::write(root.join("gigaam-v3/model.int8.onnx"), b"ok").unwrap();
        fs::write(root.join("active.txt"), b"gigaam-v3").unwrap();

        cleanup_stale_tmp_dirs(root);

        assert!(!root.join(".tmp-foo").exists());
        assert!(!root.join(".old-bar").exists());
        assert!(root.join("gigaam-v3/model.int8.onnx").exists());
        assert_eq!(
            fs::read_to_string(root.join("active.txt")).unwrap(),
            "gigaam-v3"
        );
    }

    #[test]
    fn parse_probe_content_range_validates_format() {
        assert!(parse_probe_content_range("bytes 0-0/636386400", 636_386_400));
        assert!(parse_probe_content_range("Bytes 0-0/1024", 1024));
        assert!(!parse_probe_content_range("bytes 0-10/1024", 1024));
        assert!(!parse_probe_content_range("bytes 0-0/999", 1024));
        assert!(!parse_probe_content_range("bytes */1024", 1024));
        assert!(!parse_probe_content_range("items 0-0/1024", 1024));
    }

    #[test]
    fn verify_sha256_accepts_match_and_rejects_mismatch() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sample.bin");
        fs::write(&file, b"hello world").unwrap();
        let expected = "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";
        verify_file_sha256(&file, expected).unwrap();
        assert!(verify_file_sha256(&file, "0000").is_err());
    }

    #[test]
    fn extract_tar_gz_unwraps_top_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let archive_path = tmp.path().join("model.tar.gz");
        {
            let file = File::create(&archive_path).unwrap();
            let gz = GzEncoder::new(file, Compression::default());
            let mut tar = tar::Builder::new(gz);

            let mut header = tar::Header::new_gnu();
            let data = b"vocab 0\n";
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, "nested-dir/vocab.txt", &data[..])
                .unwrap();
            tar.finish().unwrap();
        }

        let dest = tmp.path().join("out");
        fs::create_dir_all(&dest).unwrap();
        extract_tar_gz(&archive_path, &dest).unwrap();
        assert_eq!(
            fs::read_to_string(dest.join("vocab.txt")).unwrap(),
            "vocab 0\n"
        );
    }

    fn spawn_mock_http_server(
        responses: Vec<&'static str>,
    ) -> (String, Arc<AtomicUsize>, std::thread::JoinHandle<()>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_thread = Arc::clone(&hits);

        let handle = std::thread::spawn(move || {
            for raw_response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                hits_thread.fetch_add(1, Ordering::SeqCst);
                let mut req_buf = [0u8; 2048];
                let _ = stream.read(&mut req_buf);
                let _ = stream.write_all(raw_response.as_bytes());
                let _ = stream.flush();
            }
        });

        (format!("http://{addr}/model.bin"), hits, handle)
    }

    #[tokio::test]
    async fn sequential_download_stops_cleanly_on_shorter_http_200() {
        let (url, hits, handle) = spawn_mock_http_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
        ]);
        let leaked_url: &'static str = Box::leak(url.into_boxed_str());
        let spec = ModelFileSpec {
            url: leaked_url,
            relative_path: "model.bin",
            size_bytes: 100,
            sha256: "0000",
            is_tar_gz: false,
        };

        let tmp = tempfile::tempdir().unwrap();
        let part_path = tmp.path().join("model.bin.part");
        let client = reqwest::Client::new();
        let downloaded = AtomicU64::new(0);
        let progress = ProgressSink::new("test", 100, |_| {});
        let cancel = AtomicBool::new(false);

        download_sequential_resumable(&client, &spec, &part_path, &downloaded, &progress, &cancel)
            .await
            .unwrap();
        handle.join().unwrap();

        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(fs::read(&part_path).unwrap(), b"hello");
    }

    #[tokio::test]
    async fn sequential_download_breaks_cleanly_on_http_416_resume() {
        let (url, hits, handle) = spawn_mock_http_server(vec![
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ]);
        let leaked_url: &'static str = Box::leak(url.into_boxed_str());
        let spec = ModelFileSpec {
            url: leaked_url,
            relative_path: "model.bin",
            size_bytes: 100,
            sha256: "0000",
            is_tar_gz: false,
        };

        let tmp = tempfile::tempdir().unwrap();
        let part_path = tmp.path().join("model.bin.part");
        let client = reqwest::Client::new();
        let downloaded = AtomicU64::new(0);
        let progress = ProgressSink::new("test", 100, |_| {});
        let cancel = AtomicBool::new(false);

        download_sequential_resumable(&client, &spec, &part_path, &downloaded, &progress, &cancel)
            .await
            .unwrap();
        handle.join().unwrap();

        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert_eq!(fs::read(&part_path).unwrap(), b"hello");
    }

    #[tokio::test]
    async fn chunk_retry_falls_back_to_origin_on_transport_error() {
        // Bind and immediately drop a listener to guarantee a closed local port.
        let dead_port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let dead_url: reqwest::Url = format!("http://127.0.0.1:{dead_port}/dead.bin")
            .parse()
            .unwrap();

        let (origin_url, hits, handle) = spawn_mock_http_server(vec![
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-4/5\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
        ]);

        let tmp = tempfile::tempdir().unwrap();
        let part_path = tmp.path().join("chunk.bin");
        let file = Arc::new(
            fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&part_path)
                .unwrap(),
        );
        file.set_len(5).unwrap();

        let client = reqwest::Client::builder().http1_only().build().unwrap();
        let resolved = RwLock::new(dead_url);
        let downloaded = AtomicU64::new(0);
        let progress = ProgressSink::new("test", 5, |_| {});
        let cancel = AtomicBool::new(false);

        download_chunk_with_retries(
            &client,
            &origin_url,
            &resolved,
            0,
            4,
            &file,
            &downloaded,
            &progress,
            &cancel,
        )
        .await
        .unwrap();
        handle.join().unwrap();

        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(resolved.read().await.as_str(), origin_url.as_str());
        assert_eq!(fs::read(&part_path).unwrap(), b"hello");
    }
}
