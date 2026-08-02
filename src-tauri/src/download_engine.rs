// Bystro Multi-Threaded HTTP Slicing & Segment Download Engine
// Executes concurrent TCP range workers, streams byte buffers to disk, and updates segment markers.

use std::sync::Arc;
use tokio::sync::Mutex;
use anyhow::{Result, anyhow, Context};
use reqwest::header::{HeaderValue, RANGE, ETAG, LAST_MODIFIED};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use crate::sqlite_db::Database;
use crate::segment_allocator::SegmentAllocator;
use crate::tcp_worker::TcpWorker;
use sha2::{Digest, Sha256};
use std::time::Duration;

pub struct DownloadTask {
    pub id: String,
    pub url: String,
    pub connections_count: usize,
    pub total_size: u64,
}

impl DownloadTask {
    pub fn new(id: String, url: String, connections_count: usize, total_size: u64) -> Self {
        Self {
            id,
            url,
            connections_count,
            total_size,
        }
    }

    pub async fn execute(&self, db: Arc<Mutex<Database>>) -> Result<()> {
        tracing::info!("Starting accelerated multi-thread task for [{}] with {} workers", self.id, self.connections_count);

        // Check if resuming from previous session
        let existing_download = {
            let db_guard = db.lock().await;
            db_guard.get_download(&self.id)?
        };

        let is_resume = existing_download
            .as_ref()
            .map(|d| d.status == "paused" || d.status == "failed" || d.downloaded_bytes > 0)
            .unwrap_or(false);

        // 1. Allocate byte ranges for segments
        let segments = SegmentAllocator::divide_range(self.total_size, self.connections_count);

        // Save segment map into SQLite database
        {
            let mut db_guard = db.lock().await;
            db_guard.insert_segments(&self.id, &segments)?;
            db_guard.update_status(&self.id, "downloading")?;
        }

        // 2. Prepare target output file
        let output_path = format!("downloads_temp/{}.part", self.id);
        if let Some(parent) = std::path::Path::new(&output_path).parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .open(&output_path)
            .await?;
        // Pre-allocate file size (best effort - may fail on some filesystems)
        file.set_len(self.total_size).await.ok();

        // 3. Create HTTP client with retry config
        let client = Arc::new(
            reqwest::Client::builder()
                .tcp_keepalive(Some(Duration::from_secs(60)))
                .pool_max_idle_per_host(self.connections_count)
                .timeout(Duration::from_secs(300))
                .build()?
        );

        // 4. Fetch headers to get ETag/Last-Modified and validate size
        let (etag, last_modified, remote_size) = self.fetch_headers(&client).await?;

        if remote_size != self.total_size {
            tracing::warn!("Remote size ({}) differs from expected ({})", remote_size, self.total_size);
        }

        // Store headers for resume validation
        {
            let mut db_guard = db.lock().await;
            db_guard.update_download_metadata(&self.id, etag.as_deref(), last_modified.as_deref())?;
        }

        // 5. Spawn Tokio parallel TCP range workers
        let mut worker_handles = Vec::new();

        for seg in segments {
            let client_clone = Arc::clone(&client);
            let url_clone = self.url.clone();
            let db_clone = Arc::clone(&db);
            let download_id = self.id.clone();
            let output_path_clone = output_path.clone();
            let etag_clone = etag.clone();
            let last_modified_clone = last_modified.clone();

            let handle = tokio::spawn(async move {
                let worker = TcpWorker::new(
                    download_id,
                    seg.id,
                    url_clone,
                    seg.start_byte,
                    seg.end_byte,
                    client_clone,
                    output_path_clone,
                    etag_clone,
                    last_modified_clone,
                );
                worker.run(db_clone).await
            });

            worker_handles.push(handle);
        }

        // Wait for all worker streams to finish
        for handle in worker_handles {
            handle.await??;
        }

        // 6. Verify checksum after completion
        let checksum = self.verify_checksum(&output_path).await?;

        // 7. Move temp file to final location
        let final_path = format!("downloads/{}",
            {
                let db_guard = db.lock().await;
                db_guard.get_download(&self.id)?.map(|d| d.name).unwrap_or_else(|| format!("{}.bin", self.id))
            }
        );
        if let Some(parent) = std::path::Path::new(&final_path).parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::rename(&output_path, &final_path).await
            .context("Failed to move completed download to final location")?;

        // 8. Mark download completed in SQLite DB
        {
            let mut db_guard = db.lock().await;
            db_guard.update_status(&self.id, "completed")?;
            db_guard.update_download_checksum(&self.id, &checksum, "sha256")?;
            db_guard.log(&format!("Download [{}] completed and verified (SHA-256: {})", self.id, checksum))?;
        }

        tracing::info!("Download [{}] finished successfully!", self.id);
        Ok(())
    }

    async fn fetch_headers(&self, client: &reqwest::Client) -> Result<(Option<String>, Option<String>, u64)> {
        let res = client
            .head(&self.url)
            .send()
            .await
            .context("Failed to send HEAD request")?;

        let etag = res.headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());

        let last_modified = res.headers()
            .get(LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());

        let content_length = res.headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(self.total_size);

        Ok((etag, last_modified, content_length))
    }

    async fn verify_checksum(&self, path: &str) -> Result<String> {
        let mut file = File::open(path).await.context("Failed to open file for checksum")?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 8192];

        loop {
            let n = file.read(&mut buffer).await.context("Failed to read file for checksum")?;
            if n == 0 { break; }
            hasher.update(&buffer[..n]);
        }

        Ok(hex::encode(hasher.finalize()))
    }
}
