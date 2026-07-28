// Bystro Asynchronous TCP Range Worker Task
// Connects to target server with Range headers, streams response chunks to disk, and updates byte progress.

use std::sync::Arc;
use tokio::sync::Mutex;
use anyhow::{Result, anyhow, Context};
use reqwest::header::{HeaderValue, RANGE};
use tokio::fs::File;
use tokio::io::{AsyncWriteExt, AsyncSeekExt};
use crate::sqlite_db::Database;
use futures_util::StreamExt;

pub struct TcpWorker {
    pub download_id: String,
    pub segment_id: usize,
    pub url: String,
    pub start_byte: u64,
    pub end_byte: u64,
    pub client: Arc<reqwest::Client>,
    pub output_path: String,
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
    ) -> Self {
        Self {
            download_id,
            segment_id,
            url,
            start_byte,
            end_byte,
            client,
            output_path,
        }
    }

    pub async fn run(&self, db: Arc<Mutex<Database>>) -> Result<()> {
        let range_val = format!("bytes={}-{}", self.start_byte, self.end_byte);
        tracing::debug!("Worker [{}-{}] sending HTTP Range: {}", self.download_id, self.segment_id, range_val);

        let res = self.client
            .get(&self.url)
            .header(RANGE, HeaderValue::from_str(&range_val)?)
            .send()
            .await
            .with_context(|| format!("Failed to send request for segment {}", self.segment_id))?;

        let status = res.status();
        if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
            if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
                return Err(anyhow!("Range not satisfiable (416): segment {} bytes={}-{}", self.segment_id, self.start_byte, self.end_byte));
            }
            return Err(anyhow!("Server returned non-success status: {}", status));
        }

        // Open output file and seek to segment start position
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
        let expected_size = self.end_byte - self.start_byte + 1;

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

        // Final sync for segment completion
        file.flush().await.with_context(|| "Failed to flush file")?;

        let mut db_guard = db.lock().await;
        db_guard.update_segment_progress(&self.download_id, self.segment_id, downloaded_chunk)?;

        tracing::debug!("Worker [{}-{}] completed: {} bytes written", self.download_id, self.segment_id, downloaded_chunk);
        Ok(())
    }
}
