// Bystro Multi-Threaded HTTP Slicing & Segment Download Engine
// Executes concurrent TCP range workers, streams byte buffers to disk, and updates segment markers.

use std::sync::Arc;
use tokio::sync::Mutex;
use anyhow::{Result, anyhow, Context};
use reqwest::header::{HeaderValue, RANGE};
use tokio::fs::{File, OpenOptions};
use tokio::io::AsyncWriteExt;
use crate::sqlite_db::Database;
use crate::segment_allocator::SegmentAllocator;
use crate::tcp_worker::TcpWorker;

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

        // 3. Spawn Tokio parallel TCP range workers
        let client = Arc::new(
            reqwest::Client::builder()
                .tcp_keepalive(Some(std::time::Duration::from_secs(60)))
                .pool_max_idle_per_host(self.connections_count)
                .build()?
        );

        let mut worker_handles = Vec::new();

        for seg in segments {
            let client_clone = Arc::clone(&client);
            let url_clone = self.url.clone();
            let db_clone = Arc::clone(&db);
            let download_id = self.id.clone();
            let output_path_clone = output_path.clone();

            let handle = tokio::spawn(async move {
                let worker = TcpWorker::new(
                    download_id,
                    seg.id,
                    url_clone,
                    seg.start_byte,
                    seg.end_byte,
                    client_clone,
                    output_path_clone,
                );
                worker.run(db_clone).await
            });

            worker_handles.push(handle);
        }

        // Wait for all worker streams to finish
        for handle in worker_handles {
            handle.await??;
        }

        // Mark download completed in SQLite DB
        {
            let mut db_guard = db.lock().await;
            db_guard.update_status(&self.id, "completed")?;
            db_guard.log(&format!("Download [{}] successfully completed and stitched.", self.id))?;
        }

        tracing::info!("Download [{}] finished successfully!", self.id);
        Ok(())
    }
}
