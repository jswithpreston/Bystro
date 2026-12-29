//! Which backend runs a download. Stored as text in `downloads.kind`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The parallel range engine (`download_engine`).
    Http,
    /// `ftp://` and `ftps://` (`ftp`).
    Ftp,
    /// A `magnet:` link (`torrent`).
    Magnet,
    /// A `.torrent` file URL or local file (`torrent`).
    Torrent,
    /// A helper program does the whole download, e.g. yt-dlp or megatools (`delegated`).
    External,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Http => "http",
            Kind::Ftp => "ftp",
            Kind::Magnet => "magnet",
            Kind::Torrent => "torrent",
            Kind::External => "external",
        }
    }

    /// Unknown text maps to `Http`, the only kind that existed before this column.
    pub fn from_db(s: &str) -> Kind {
        match s {
            "ftp" => Kind::Ftp,
            "magnet" => Kind::Magnet,
            "torrent" => Kind::Torrent,
            "external" => Kind::External,
            _ => Kind::Http,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip_through_text() {
        for k in [
            Kind::Http,
            Kind::Ftp,
            Kind::Magnet,
            Kind::Torrent,
            Kind::External,
        ] {
            assert_eq!(Kind::from_db(k.as_str()), k);
        }
        assert_eq!(Kind::from_db("something-else"), Kind::Http);
    }
}
