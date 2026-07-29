// Bystro Asynchronous TCP Range Worker Task
// Connects to target server with Range headers, streams response chunks to disk, and updates byte progress.

use std::sync::Arc;
use tokio::sync::Mutex;
use anyhow::{Result, anyhow, Context};
use reqwest::header::{HeaderValue, RANGE, IF_RANGE};
use tokio::fs::File;
use tokio::io::{AsyncWriteExt, AsyncSeekExt};
use crate::sqlite_db::Database;
use futures_util::StreamExt;
use std::time::Duration;

pub struct TcpWorker {
    pub download_id: String,
    pub segment_id: usize,
    pub url: String,
    pub start_byte: u64,
    pub end_byte: u64,
    pub client: Arc<reqwest::Client>,
    pub output_path: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl TcpWorker {
    pub fn new(
        download_id: String,
        segment_id: usize,
        url: String,
        start_byte: u64,
        end_byte: u64,
        client: Arc<reqwest::Client>,
        output_path: String,
        etag: Option<String>,
        last_modified: Option<String>,
    ) -> Self {
        Self {
            download_id,
            segment_id,
            url,
            start_byte,
            end_byte,
            client,
            output_path,
            etag,
            last_modified,
        }
    }

    pub async fn run(&self, db: Arc<Mutex<Database>>) -> Result<()> {
        let expected_size = self.end_byte.saturating_sub(self.start_byte) + 1;
        let range_val = format!("bytes={}-{}", self.start_byte, self.end_byte);
        tracing::debug!("Worker [{}-{}] sending HTTP Range: {}", self.download_id, self.segment_id, range_val);

        // Build request with Range header and optional If-Range for resume validation
        let mut request = self.client
            .get(&self.url)
            .header(RANGE, HeaderValue::from_str(&range_val)?);

        // Add If-Range header for resume validation (uses ETag if available, otherwise Last-Modified)
        if let Some(ref etag) = self.etag {
            request = request.header(IF_RANGE, HeaderValue::from_str(etag)?);
        } else if let Some(ref lm) = self.last_modified {
            request = request.header(IF_RANGE, HeaderValue::from_str(lm)?);
        }

        // Retry logic with exponential backoff
        let max_retries = 3;
        let mut last_error = None;

        for attempt in 0..=max_retries {
            let res = match request.try_clone() {
                Some(req) => req.send().await,
                None => {
                    // Can't clone, just use the original request
                    self.client
                        .get(&self.url)
                        .header(RANGE, HeaderValue::from_str(&range_val)?)
                        .send()
                        .await
                }
            };

            match res {
                Ok(response) => {
                    let status = response.status();

                    match status {
                        reqwest::StatusCode::PARTIAL_CONTENT => {
                            // Expected for range requests
                            return self.write_response(response, db).await;
                        }
                        reqwest::StatusCode::OK => {
                            // Server doesn't support range or If-Range validation failed (file changed)
                            if self.segment_id != 0 || self.start_byte != 0 {
                                return Err(anyhow!(
                                    "Server returned 200 OK but range request expected for segment {}. File may have changed on server.",
                                    self.segment_id
                                ));
                            }
                            return self.write_response(response, db).await;
                        }
                        reqwest::StatusCode::RANGE_NOT_SATISFIABLE => {
                            return Err(anyhow!("Range not satisfiable (416): segment {} bytes={}-{}",
                                self.segment_id, self.start_byte, self.end_byte));
                        }
                        reqwest::StatusCode::PRECONDITION_FAILED => {
                            // If-Range validation failed - file changed on server
                            return Err(anyhow!(
                                "File changed on server (ETag/Last-Modified mismatch). Cannot resume safely. Delete and restart download."
                            ));
                        }
                        status if status.is_server_error() => {
                            last_error = Some(anyhow!("Server error: {}", status));
                        }
                        status => {
                            return Err(anyhow!("Unexpected status: {}", status));
                        }
                    }
                }
                Err(e) => {
                    last_error = Some(anyhow!("Network error: {}", e));
                }
            }

            // Wait before retry with exponential backoff
            if attempt < max_retries {
                let delay = Duration::from_millis(500 * 2u64.pow(attempt as u32));
                tracing::warn!("Worker [{}-{}] attempt {} failed: {}. Retrying in {:?}",
                    self.download_id, self.segment_id, attempt + 1, last_error.as_ref().unwrap(), delay);
                tokio::time::sleep(delay).await;
            }
        }

        Err(anyhow!(
            "Worker [{}-{}] failed after {} retries: {}",
            self.download_id, self.segment_id, max_retries + 1,
            last_error.unwrap_or_else(|| anyhow!("Unknown error"))
        ))
    }

    async fn write_response(&self, res: reqwest::Response, db: Arc<Mutex<Database>>) -> Result<()> {
        // Open output file and seek to start position
        let mut file = File::options()
            .create(true)
            .write(true)
            .open(&self.output_path)
            .await
            .with_context(|| format!("Failed to open output file: {}", self.output_path))?;

        file.seek(std::io::SeekFrom::Start(self.start_byte))
            .await
            .with_context(|| format!("Failed to seek to start byte {}", self.start_byte))?;

        let mut stream = res.bytes_stream();
        let mut downloaded_chunk = 0u64;
        let expected_size = self.end_byte.saturating_sub(self.start_byte) + 1;

        while let Some(item) = stream.next().await {
            let chunk = item.with_context(|| "Error reading response stream")?;
            let len = chunk.len() as u64;

            // Prevent writing past segment boundary
            if downloaded_chunk + len > expected_size {
                let truncated = &chunk[..(expected_size - downloaded_chunk) as usize];
                file.write_all(truncated).await.with_context(|| "Failed to write truncated chunk")?;
                downloaded_chunk = expected_size;
                break;
            }

            file.write_all(&chunk).await.with_context(|| "Failed to write chunk to file")?;
            downloaded_chunk += len;

            // Update SQLite progress periodically (every 512KB)
            if downloaded_chunk % (1024 * 512) == 0 {
                let mut db_guard = db.lock().await;
                db_guard.update_segment_progress(&self.download_id, self.segment_id, downloaded_chunk)?;
            }
        }

        // Ensure all data is flushed
        file.flush().await.with_context(|| "Failed to flush file")?;

        // Final sync for segment completion
        let mut db_guard = db.lock().await;
        db_guard.update_segment_progress(&self.download_id, self.segment_id, downloaded_chunk)?;

        tracing::debug!("Worker [{}-{}] completed: {} bytes written", self.download_id, self.segment_id, downloaded_chunk);
        Ok(())
    }
}
