-- Failure reporting, final path and range support for resume decisions.
ALTER TABLE downloads ADD COLUMN error TEXT;
ALTER TABLE downloads ADD COLUMN final_path TEXT;
ALTER TABLE downloads ADD COLUMN accept_ranges INTEGER NOT NULL DEFAULT 1;

CREATE INDEX IF NOT EXISTS idx_downloads_status ON downloads(status);
CREATE INDEX IF NOT EXISTS idx_downloads_created ON downloads(created_at);
