-- Which backend runs a download: http (the range engine), ftp, magnet, torrent or external
-- (a helper program such as yt-dlp). Existing rows are all plain HTTP downloads.
ALTER TABLE downloads ADD COLUMN kind TEXT NOT NULL DEFAULT 'http';
