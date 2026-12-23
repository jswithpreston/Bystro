-- Rebuild downloads/segments with CHECK constraints, keep all data, add expected_sha256.
-- Dropping `downloads` with foreign keys ON would cascade-delete segments, so segments are
-- parked in a temp table first and rebuilt afterwards.

CREATE TABLE downloads_new (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    url TEXT NOT NULL,
    total_size INTEGER NOT NULL,
    downloaded_bytes INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'idle'
        CHECK (status IN ('idle','queued','downloading','paused','completed','failed')),
    priority TEXT NOT NULL DEFAULT 'normal'
        CHECK (priority IN ('low','normal','high')),
    category TEXT NOT NULL DEFAULT 'other'
        CHECK (length(trim(category)) > 0),
    connections_count INTEGER NOT NULL DEFAULT 16,
    created_at TEXT NOT NULL,
    completed_at TEXT,
    etag TEXT,
    last_modified TEXT,
    checksum TEXT,
    checksum_type TEXT,
    error TEXT,
    final_path TEXT,
    accept_ranges INTEGER NOT NULL DEFAULT 1,
    expected_sha256 TEXT
);

INSERT INTO downloads_new (
    id, name, url, total_size, downloaded_bytes, status, priority, category,
    connections_count, created_at, completed_at, etag, last_modified, checksum,
    checksum_type, error, final_path, accept_ranges, expected_sha256)
SELECT
    id, name, url, total_size, downloaded_bytes,
    CASE WHEN status IN ('idle','queued','downloading','paused','completed','failed')
         THEN status ELSE 'failed' END,
    CASE WHEN priority IN ('low','normal','high') THEN priority ELSE 'normal' END,
    CASE WHEN category IS NULL OR length(trim(category)) = 0 THEN 'other' ELSE category END,
    connections_count, created_at, completed_at, etag, last_modified, checksum,
    checksum_type, error, final_path, accept_ranges, NULL
FROM downloads;

CREATE TEMP TABLE segments_park AS SELECT * FROM segments;

DROP TABLE segments;
DROP TABLE downloads;
ALTER TABLE downloads_new RENAME TO downloads;

CREATE TABLE segments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    download_id TEXT NOT NULL,
    segment_id INTEGER NOT NULL,
    start_byte INTEGER NOT NULL,
    end_byte INTEGER NOT NULL,
    downloaded INTEGER NOT NULL DEFAULT 0 CHECK (downloaded >= 0),
    status TEXT NOT NULL DEFAULT 'idle'
        CHECK (status IN ('idle','active','completed')),
    FOREIGN KEY (download_id) REFERENCES downloads (id) ON DELETE CASCADE
);

INSERT INTO segments (id, download_id, segment_id, start_byte, end_byte, downloaded, status)
SELECT id, download_id, segment_id, start_byte, end_byte, MAX(downloaded, 0),
       CASE WHEN status IN ('idle','active','completed') THEN status ELSE 'idle' END
FROM segments_park
WHERE download_id IN (SELECT id FROM downloads);

DROP TABLE segments_park;

CREATE INDEX idx_segments_download ON segments(download_id);
CREATE INDEX idx_downloads_status ON downloads(status);
CREATE INDEX idx_downloads_created ON downloads(created_at);
