//! SQLite-backed music library with WAL mode, smart lists, and custom playlists.
use crate::config::data_dir;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ts() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct Track {
    pub id: i64,
    pub path: String,
    pub source: String, // "local" | "youtube" | "spotify"
    pub url: Option<String>,
    pub thumb: Option<String>,
    pub title: String,
    pub artist: String,
    pub albumartist: String,
    pub album: String,
    pub genre: String,
    pub year: i32,
    pub track: i32,
    pub tracktotal: i32,
    pub disc: i32,
    pub disctotal: i32,
    pub composer: String,
    pub comment: String,
    pub duration: f64,
    pub bitrate: i32,
    pub samplerate: i32,
    pub bitdepth: i32,
    pub channels: i32,
    pub codec: String,
    pub lossless: bool,
    pub filesize: i64,
    pub mtime: f64,
    pub added: f64,
    pub play_count: i32,
    pub skip_count: i32,
    pub last_played: Option<f64>,
    pub favorite: bool,
    pub rating: i32,
    pub has_art: bool,
    pub rg_track: Option<f64>,
    pub rg_album: Option<f64>,
    pub lufs: Option<f64>,
    pub peak: Option<f64>,
    pub dr: Option<f64>,
    pub folder: String,
}

impl Track {

    pub fn is_hires(&self) -> bool {
        self.lossless && (self.samplerate > 48000 || self.bitdepth > 16)
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub created: f64,
    pub description: String,
    pub origin: Option<String>,
    pub link: Option<String>,
    pub thumb: Option<String>,
    pub synced: Option<f64>,
    pub count: usize,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct AlbumSummary {
    pub album: String,
    pub album_artist: String,
    pub year: i32,
    pub track_count: usize,
    pub sample_track_id: i64,
}

#[derive(Debug, Clone)]
pub struct ArtistSummary {
    pub name: String,
    pub track_count: usize,
    pub album_count: usize,
    pub sample_track_id: i64,
}

#[derive(Debug, Clone)]
pub struct GenreSummary {
    pub name: String,
    pub track_count: usize,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct LibraryStats {
    pub total_tracks: usize,
    pub total_albums: usize,
    pub total_artists: usize,
    pub total_duration: f64,
    pub lossless_count: usize,
    pub total_plays: i64,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS tracks(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  path TEXT UNIQUE NOT NULL,
  source TEXT DEFAULT 'local',
  url TEXT, thumb TEXT,
  title TEXT, artist TEXT, albumartist TEXT, album TEXT, genre TEXT,
  year INTEGER DEFAULT 0, track INTEGER DEFAULT 0, tracktotal INTEGER DEFAULT 0,
  disc INTEGER DEFAULT 0, disctotal INTEGER DEFAULT 0, composer TEXT, comment TEXT,
  duration REAL DEFAULT 0, bitrate INTEGER DEFAULT 0, samplerate INTEGER DEFAULT 0,
  bitdepth INTEGER DEFAULT 0, channels INTEGER DEFAULT 0, codec TEXT, lossless INTEGER DEFAULT 0,
  filesize INTEGER DEFAULT 0, mtime REAL DEFAULT 0, added REAL DEFAULT 0,
  play_count INTEGER DEFAULT 0, skip_count INTEGER DEFAULT 0, last_played REAL,
  favorite INTEGER DEFAULT 0, rating INTEGER DEFAULT 0,
  has_art INTEGER DEFAULT 0, rg_track REAL, rg_album REAL,
  lufs REAL, peak REAL, dr REAL, folder TEXT
);
CREATE INDEX IF NOT EXISTS ix_album ON tracks(album, albumartist);
CREATE INDEX IF NOT EXISTS ix_artist ON tracks(artist);
CREATE TABLE IF NOT EXISTS folders(path TEXT PRIMARY KEY, added REAL);
CREATE TABLE IF NOT EXISTS playlists(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT,
  created REAL,
  description TEXT DEFAULT '',
  smart TEXT,
  origin TEXT,
  link TEXT,
  thumb TEXT,
  synced REAL
);
CREATE TABLE IF NOT EXISTS playlist_items(playlist_id INTEGER, track_id INTEGER, pos INTEGER);
CREATE TABLE IF NOT EXISTS history(track_id INTEGER, ts REAL);
"#;

fn row_to_track(r: &Row<'_>) -> rusqlite::Result<Track> {
    Ok(Track {
        id: r.get("id")?,
        path: r.get::<_, Option<String>>("path")?.unwrap_or_default(),
        source: r
            .get::<_, Option<String>>("source")?
            .unwrap_or_else(|| "local".into()),
        url: r.get("url")?,
        thumb: r.get("thumb")?,
        title: r.get::<_, Option<String>>("title")?.unwrap_or_default(),
        artist: r.get::<_, Option<String>>("artist")?.unwrap_or_default(),
        albumartist: r.get::<_, Option<String>>("albumartist")?.unwrap_or_default(),
        album: r.get::<_, Option<String>>("album")?.unwrap_or_default(),
        genre: r.get::<_, Option<String>>("genre")?.unwrap_or_default(),
        year: r.get::<_, Option<i32>>("year")?.unwrap_or(0),
        track: r.get::<_, Option<i32>>("track")?.unwrap_or(0),
        tracktotal: r.get::<_, Option<i32>>("tracktotal")?.unwrap_or(0),
        disc: r.get::<_, Option<i32>>("disc")?.unwrap_or(0),
        disctotal: r.get::<_, Option<i32>>("disctotal")?.unwrap_or(0),
        composer: r.get::<_, Option<String>>("composer")?.unwrap_or_default(),
        comment: r.get::<_, Option<String>>("comment")?.unwrap_or_default(),
        duration: r.get::<_, Option<f64>>("duration")?.unwrap_or(0.0),
        bitrate: r.get::<_, Option<i32>>("bitrate")?.unwrap_or(0),
        samplerate: r.get::<_, Option<i32>>("samplerate")?.unwrap_or(0),
        bitdepth: r.get::<_, Option<i32>>("bitdepth")?.unwrap_or(0),
        channels: r.get::<_, Option<i32>>("channels")?.unwrap_or(0),
        codec: r.get::<_, Option<String>>("codec")?.unwrap_or_default(),
        lossless: r.get::<_, Option<i32>>("lossless")?.unwrap_or(0) != 0,
        filesize: r.get::<_, Option<i64>>("filesize")?.unwrap_or(0),
        mtime: r.get::<_, Option<f64>>("mtime")?.unwrap_or(0.0),
        added: r.get::<_, Option<f64>>("added")?.unwrap_or(0.0),
        play_count: r.get::<_, Option<i32>>("play_count")?.unwrap_or(0),
        skip_count: r.get::<_, Option<i32>>("skip_count")?.unwrap_or(0),
        last_played: r.get("last_played")?,
        favorite: r.get::<_, Option<i32>>("favorite")?.unwrap_or(0) != 0,
        rating: r.get::<_, Option<i32>>("rating")?.unwrap_or(0),
        has_art: r.get::<_, Option<i32>>("has_art")?.unwrap_or(0) != 0,
        rg_track: r.get("rg_track")?,
        rg_album: r.get("rg_album")?,
        lufs: r.get("lufs")?,
        peak: r.get("peak")?,
        dr: r.get("dr")?,
        folder: r.get::<_, Option<String>>("folder")?.unwrap_or_default(),
    })
}

#[derive(Clone)]
pub struct Library {
    write_conn: Arc<Mutex<Connection>>,
    read_conn: Arc<Mutex<Connection>>,
}

impl Library {
    pub fn open_default() -> Result<Self, String> {
        let path = data_dir().join("library.db");
        Self::open(&path)
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let write_conn = Connection::open(path).map_err(|e| format!("db open failed: {e}"))?;
        let _ = write_conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA busy_timeout=5000;
             PRAGMA cache_size=-512;
             PRAGMA mmap_size=0;
             PRAGMA temp_store=MEMORY;
             PRAGMA synchronous=NORMAL;",
        );
        write_conn
            .execute_batch(SCHEMA)
            .map_err(|e| format!("db schema failed: {e}"))?;
        let write_arc = Arc::new(Mutex::new(write_conn));
        // Dedicated WAL read-only connection so UI queries never block on background folder scans/writes
        let read_arc = if path == Path::new(":memory:") {
            Arc::clone(&write_arc)
        } else {
            let read_conn = Connection::open(path).map_err(|e| format!("db read open failed: {e}"))?;
            let _ = read_conn.execute_batch(
                "PRAGMA query_only=ON;
                 PRAGMA busy_timeout=5000;
                 PRAGMA cache_size=-512;
                 PRAGMA mmap_size=0;
                 PRAGMA temp_store=MEMORY;",
            );
            Arc::new(Mutex::new(read_conn))
        };
        Ok(Self {
            write_conn: write_arc,
            read_conn: read_arc,
        })
    }

    pub fn upsert_track(&self, t: &Track) -> Result<i64, String> {
        let conn = self.write_conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        let added = if t.added > 0.0 { t.added } else { now_ts() };
        conn.execute(
            r#"
            INSERT INTO tracks (
                path, source, url, thumb, title, artist, albumartist, album, genre,
                year, track, tracktotal, disc, disctotal, composer, comment,
                duration, bitrate, samplerate, bitdepth, channels, codec, lossless,
                filesize, mtime, added, has_art, rg_track, rg_album, folder
            ) VALUES (
                ?1,?2,?3,?4,?5,?6,?7,?8,?9,
                ?10,?11,?12,?13,?14,?15,?16,
                ?17,?18,?19,?20,?21,?22,?23,
                ?24,?25,?26,?27,?28,?29,?30
            )
            ON CONFLICT(path) DO UPDATE SET
                source=excluded.source,
                url=COALESCE(excluded.url, tracks.url),
                thumb=COALESCE(excluded.thumb, tracks.thumb),
                title=excluded.title,
                artist=excluded.artist,
                albumartist=excluded.albumartist,
                album=excluded.album,
                genre=excluded.genre,
                year=excluded.year,
                track=excluded.track,
                tracktotal=excluded.tracktotal,
                disc=excluded.disc,
                disctotal=excluded.disctotal,
                composer=excluded.composer,
                comment=excluded.comment,
                duration=excluded.duration,
                bitrate=excluded.bitrate,
                samplerate=excluded.samplerate,
                bitdepth=excluded.bitdepth,
                channels=excluded.channels,
                codec=excluded.codec,
                lossless=excluded.lossless,
                filesize=excluded.filesize,
                mtime=excluded.mtime,
                has_art=excluded.has_art,
                rg_track=COALESCE(excluded.rg_track, tracks.rg_track),
                rg_album=COALESCE(excluded.rg_album, tracks.rg_album),
                folder=excluded.folder
            "#,
            params![
                t.path,
                t.source,
                t.url,
                t.thumb,
                t.title,
                t.artist,
                t.albumartist,
                t.album,
                t.genre,
                t.year,
                t.track,
                t.tracktotal,
                t.disc,
                t.disctotal,
                t.composer,
                t.comment,
                t.duration,
                t.bitrate,
                t.samplerate,
                t.bitdepth,
                t.channels,
                t.codec,
                if t.lossless { 1 } else { 0 },
                t.filesize,
                t.mtime,
                added,
                if t.has_art { 1 } else { 0 },
                t.rg_track,
                t.rg_album,
                t.folder
            ],
        )
        .map_err(|e| format!("upsert failed: {e}"))?;

        let id: i64 = conn
            .query_row("SELECT id FROM tracks WHERE path = ?1", params![t.path], |r| {
                r.get(0)
            })
            .map_err(|e| format!("select id failed: {e}"))?;
        Ok(id)
    }

    pub fn get_track(&self, id: i64) -> Option<Track> {
        let conn = self.read_conn.lock().ok()?;
        conn.query_row("SELECT * FROM tracks WHERE id = ?1", params![id], row_to_track)
            .optional()
            .ok()
            .flatten()
    }

    pub fn get_track_by_path(&self, path: &str) -> Option<Track> {
        let conn = self.read_conn.lock().ok()?;
        conn.query_row(
            "SELECT * FROM tracks WHERE path = ?1",
            params![path],
            row_to_track,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn get_tracks_by_ids(&self, ids: &[i64]) -> Vec<Track> {
        ids.iter().filter_map(|&id| self.get_track(id)).collect()
    }

    pub fn all_tracks(&self, order: &str) -> Vec<Track> {
        let ord = match order {
            "title" => "title COLLATE NOCASE",
            "album" => "album COLLATE NOCASE, disc, track",
            "added" => "added DESC",
            "duration" => "duration DESC",
            "plays" => "play_count DESC",
            "year" => "year DESC, album COLLATE NOCASE, disc, track",
            _ => "COALESCE(NULLIF(albumartist,''),artist) COLLATE NOCASE, album COLLATE NOCASE, disc, track",
        };
        let sql = format!("SELECT * FROM tracks WHERE source = 'local' ORDER BY {ord}");
        self.query_tracks(&sql, [])
    }

    pub fn smart_tracks(&self, kind: &str) -> Vec<Track> {
        let sql = match kind {
            "recent_played" => {
                "SELECT * FROM tracks WHERE last_played IS NOT NULL ORDER BY last_played DESC LIMIT 100"
            }
            "most_played" => {
                "SELECT * FROM tracks WHERE play_count > 0 ORDER BY play_count DESC, last_played DESC LIMIT 100"
            }
            "recent_added" => "SELECT * FROM tracks WHERE source='local' ORDER BY added DESC LIMIT 100",
            "favorites" => "SELECT * FROM tracks WHERE favorite = 1 ORDER BY added DESC",
            "never_played" => {
                "SELECT * FROM tracks WHERE source='local' AND play_count = 0 ORDER BY added DESC LIMIT 200"
            }
            "discovery" => "SELECT * FROM tracks WHERE source='local' ORDER BY RANDOM() LIMIT 50",
            "lossless" => {
                "SELECT * FROM tracks WHERE lossless = 1 ORDER BY artist COLLATE NOCASE, album COLLATE NOCASE, track"
            }
            "hires" => {
                "SELECT * FROM tracks WHERE lossless = 1 AND (samplerate > 48000 OR bitdepth > 16) ORDER BY samplerate DESC, bitdepth DESC"
            }
            _ => "SELECT * FROM tracks WHERE source='local' ORDER BY added DESC",
        };
        self.query_tracks(sql, [])
    }

    pub fn search_tracks(&self, query: &str) -> Vec<Track> {
        let q = format!("%{}%", query.trim());
        self.query_tracks(
            "SELECT * FROM tracks WHERE title LIKE ?1 OR artist LIKE ?1 OR album LIKE ?1 OR genre LIKE ?1 ORDER BY play_count DESC, title COLLATE NOCASE LIMIT 300",
            params![q],
        )
    }

    pub fn album_tracks(&self, album: &str, album_artist: &str) -> Vec<Track> {
        self.query_tracks(
            "SELECT * FROM tracks WHERE source = 'local' AND album = ?1 AND COALESCE(NULLIF(albumartist,''), NULLIF(artist,''), 'Unknown Artist') = ?2 ORDER BY disc, track, title COLLATE NOCASE",
            params![album, album_artist],
        )
    }

    pub fn artist_tracks(&self, artist: &str) -> Vec<Track> {
        self.query_tracks(
            "SELECT * FROM tracks WHERE source = 'local' AND COALESCE(NULLIF(albumartist,''), NULLIF(artist,''), 'Unknown Artist') = ?1 ORDER BY year DESC, album COLLATE NOCASE, disc, track",
            params![artist],
        )
    }

    pub fn genre_tracks(&self, genre: &str) -> Vec<Track> {
        self.query_tracks(
            "SELECT * FROM tracks WHERE genre = ?1 ORDER BY artist COLLATE NOCASE, album COLLATE NOCASE, track",
            params![genre],
        )
    }

    pub fn folder_tracks(&self, folder: &str) -> Vec<Track> {
        self.query_tracks(
            "SELECT * FROM tracks WHERE source = 'local' AND folder = ?1 ORDER BY artist COLLATE NOCASE, album COLLATE NOCASE, disc, track, title COLLATE NOCASE",
            params![folder],
        )
    }

    pub fn album_track_count_and_max(
        &self,
        folder: &str,
        parent_dir: &Path,
        album: &str,
        albumartist: &str,
        disc: i32,
    ) -> (usize, i32) {
        let Ok(conn) = self.read_conn.lock() else {
            return (0, 0);
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT path, track FROM tracks WHERE source = 'local' AND folder = ?1 AND LOWER(TRIM(album)) = LOWER(TRIM(?2)) AND LOWER(TRIM(albumartist)) = LOWER(TRIM(?3)) AND disc = ?4",
        ) else {
            return (0, 0);
        };
        let Ok(rows) = stmt.query_map(params![folder, album, albumartist, disc], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i32>(1)?))
        }) else {
            return (0, 0);
        };
        #[cfg(windows)]
        let target_dir = parent_dir.to_string_lossy();
        let mut count = 0usize;
        let mut max_tr = 0i32;
        for (p, tr) in rows.flatten() {
            let matches_dir = Path::new(&p)
                .parent()
                .map(|d| {
                    #[cfg(windows)]
                    {
                        d.to_string_lossy().eq_ignore_ascii_case(&target_dir)
                    }
                    #[cfg(not(windows))]
                    {
                        d == parent_dir
                    }
                })
                .unwrap_or(false);
            if matches_dir {
                count += 1;
                if tr > max_tr {
                    max_tr = tr;
                }
            }
        }
        (count, max_tr)
    }

    pub fn update_track_path(&self, id: i64, new_path: &str) -> Result<(), String> {
        let mut conn = self
            .write_conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin tx failed: {e}"))?;
        // Remove any scanner-inserted duplicate at new_path so UNIQUE(path) succeeds
        // while preserving this track's id, favorites, playlists, and play history.
        tx.execute(
            "DELETE FROM tracks WHERE path = ?1 AND id != ?2",
            params![new_path, id],
        )
        .map_err(|e| format!("clear colliding path failed: {e}"))?;
        let changed = tx
            .execute(
                "UPDATE tracks SET path = ?1 WHERE id = ?2",
                params![new_path, id],
            )
            .map_err(|e| format!("update track path failed: {e}"))?;
        if changed != 1 {
            return Err("track row missing in database".into());
        }
        tx.commit()
            .map_err(|e| format!("commit track path failed: {e}"))?;
        Ok(())
    }

    fn query_tracks<P: rusqlite::Params>(&self, sql: &str, params: P) -> Vec<Track> {
        let Ok(conn) = self.read_conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params, row_to_track) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn list_albums(&self) -> Vec<AlbumSummary> {
        let Ok(conn) = self.read_conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            r#"
            SELECT album,
                   COALESCE(NULLIF(albumartist,''), NULLIF(artist,''), 'Unknown Artist') AS aa,
                   MAX(year) AS yr,
                   COUNT(*) AS cnt,
                   MIN(id) AS sid
            FROM tracks
            WHERE source = 'local' AND album != ''
            GROUP BY album, aa
            ORDER BY album COLLATE NOCASE
            "#,
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |r| {
            Ok(AlbumSummary {
                album: r.get(0)?,
                album_artist: r.get(1)?,
                year: r.get::<_, Option<i32>>(2)?.unwrap_or(0),
                track_count: r.get::<_, i64>(3)? as usize,
                sample_track_id: r.get(4)?,
            })
        }) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn list_artists(&self) -> Vec<ArtistSummary> {
        let Ok(conn) = self.read_conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            r#"
            SELECT COALESCE(NULLIF(albumartist,''), NULLIF(artist,''), 'Unknown Artist') AS aa,
                   COUNT(*) AS cnt,
                   COUNT(DISTINCT album) AS albs,
                   MIN(id) AS sid
            FROM tracks
            WHERE source = 'local'
            GROUP BY aa
            ORDER BY aa COLLATE NOCASE
            "#,
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |r| {
            Ok(ArtistSummary {
                name: r.get(0)?,
                track_count: r.get::<_, i64>(1)? as usize,
                album_count: r.get::<_, i64>(2)? as usize,
                sample_track_id: r.get(3)?,
            })
        }) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn list_genres(&self) -> Vec<GenreSummary> {
        let Ok(conn) = self.read_conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT genre, COUNT(*) FROM tracks WHERE source='local' AND genre != '' GROUP BY genre ORDER BY COUNT(*) DESC, genre COLLATE NOCASE",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |r| {
            Ok(GenreSummary {
                name: r.get(0)?,
                track_count: r.get::<_, i64>(1)? as usize,
            })
        }) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn stats(&self) -> LibraryStats {
        let Ok(conn) = self.read_conn.lock() else {
            return LibraryStats::default();
        };
        conn.query_row(
            r#"
            SELECT COUNT(*),
                   COUNT(DISTINCT album),
                   COUNT(DISTINCT COALESCE(NULLIF(albumartist,''), artist)),
                   COALESCE(SUM(duration), 0.0),
                   COALESCE(SUM(lossless), 0),
                   COALESCE(SUM(play_count), 0)
            FROM tracks WHERE source='local'
            "#,
            [],
            |r| {
                Ok(LibraryStats {
                    total_tracks: r.get::<_, i64>(0)? as usize,
                    total_albums: r.get::<_, i64>(1)? as usize,
                    total_artists: r.get::<_, i64>(2)? as usize,
                    total_duration: r.get(3)?,
                    lossless_count: r.get::<_, i64>(4)? as usize,
                    total_plays: r.get(5)?,
                })
            },
        )
        .unwrap_or_default()
    }

    // ── Folders
    pub fn list_folders(&self) -> Vec<(String, usize)> {
        let Ok(conn) = self.read_conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT f.path, (SELECT COUNT(*) FROM tracks t WHERE t.folder = f.path) FROM folders f ORDER BY f.added",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize))
        }) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn add_folder(&self, path: &str) {
        if let Ok(conn) = self.write_conn.lock() {
            let _ = conn.execute(
                "INSERT OR IGNORE INTO folders(path, added) VALUES (?1, ?2)",
                params![path, now_ts()],
            );
        }
    }

    pub fn remove_folder(&self, path: &str) {
        if let Ok(conn) = self.write_conn.lock() {
            let _ = conn.execute("DELETE FROM folders WHERE path = ?1", params![path]);
            let _ = conn.execute(
                "DELETE FROM tracks WHERE source = 'local' AND folder = ?1",
                params![path],
            );
        }
    }

    pub fn prune_missing_in_folder(&self, folder: &str, seen_paths: &std::collections::HashSet<String>) {
        if let Ok(conn) = self.write_conn.lock() {
            let existing: Vec<(i64, String)> = conn
                .prepare("SELECT id, path FROM tracks WHERE source='local' AND folder=?1")
                .and_then(|mut s| {
                    s.query_map(params![folder], |r| Ok((r.get(0)?, r.get(1)?)))
                        .map(|rows| rows.filter_map(|x| x.ok()).collect())
                })
                .unwrap_or_default();
            for (id, p) in existing {
                if !seen_paths.contains(&p) {
                    let _ = conn.execute("DELETE FROM tracks WHERE id = ?1", params![id]);
                    let _ = conn.execute("DELETE FROM playlist_items WHERE track_id = ?1", params![id]);
                }
            }
        }
    }

    pub fn folder_mtimes(&self, folder: &str) -> std::collections::HashMap<String, f64> {
        let mut map = std::collections::HashMap::new();
        if let Ok(conn) = self.read_conn.lock() {
            if let Ok(mut stmt) =
                conn.prepare("SELECT path, mtime FROM tracks WHERE source='local' AND folder=?1")
            {
                if let Ok(rows) = stmt.query_map(params![folder], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
                }) {
                    for r in rows.flatten() {
                        map.insert(r.0, r.1);
                    }
                }
            }
        }
        map
    }

    // ── Playback stats & analysis
    pub fn touch_last_played(&self, track_id: i64) {
        if let Ok(conn) = self.write_conn.lock() {
            let ts = now_ts();
            let _ = conn.execute(
                "UPDATE tracks SET last_played = ?2 WHERE id = ?1",
                params![track_id, ts],
            );
        }
    }

    pub fn record_play(&self, track_id: i64) {
        if let Ok(conn) = self.write_conn.lock() {
            let ts = now_ts();
            let _ = conn.execute(
                "UPDATE tracks SET play_count = play_count + 1, last_played = ?2 WHERE id = ?1",
                params![track_id, ts],
            );
            let _ = conn.execute(
                "INSERT INTO history(track_id, ts) VALUES (?1, ?2)",
                params![track_id, ts],
            );
        }
    }

    pub fn record_skip(&self, track_id: i64) {
        if let Ok(conn) = self.write_conn.lock() {
            let _ = conn.execute(
                "UPDATE tracks SET skip_count = skip_count + 1 WHERE id = ?1",
                params![track_id],
            );
        }
    }

    pub fn set_favorite(&self, track_id: i64, fav: bool) {
        if let Ok(conn) = self.write_conn.lock() {
            let _ = conn.execute(
                "UPDATE tracks SET favorite = ?2 WHERE id = ?1",
                params![track_id, if fav { 1 } else { 0 }],
            );
        }
    }

    pub fn save_analysis(&self, track_id: i64, lufs: Option<f64>, peak: Option<f64>, dr: Option<f64>) {
        if let Ok(conn) = self.write_conn.lock() {
            let _ = conn.execute(
                "UPDATE tracks SET lufs = COALESCE(?2, lufs), peak = COALESCE(?3, peak), dr = COALESCE(?4, dr) WHERE id = ?1",
                params![track_id, lufs, peak, dr],
            );
        }
    }

    pub fn reset_stats(&self) {
        if let Ok(conn) = self.write_conn.lock() {
            let _ = conn.execute(
                "UPDATE tracks SET play_count = 0, skip_count = 0, last_played = NULL",
                [],
            );
            let _ = conn.execute("DELETE FROM history", []);
        }
    }

    // ── Playlists
    pub fn list_playlists(&self) -> Vec<Playlist> {
        let Ok(conn) = self.read_conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            r#"
            SELECT p.id, p.name, p.created, COALESCE(p.description,''), p.origin, p.link, p.thumb, p.synced,
                   (SELECT COUNT(*) FROM playlist_items pi WHERE pi.playlist_id = p.id)
            FROM playlists p
            ORDER BY p.created DESC
            "#,
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |r| {
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                created: r.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
                description: r.get(3)?,
                origin: r.get(4)?,
                link: r.get(5)?,
                thumb: r.get(6)?,
                synced: r.get(7)?,
                count: r.get::<_, i64>(8)? as usize,
            })
        }) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    /// Returns playlists ordered by most recently played track inside each playlist (falling back to creation time),
    /// paired with a sample track ID for rendering playlist cover artwork.
    pub fn list_recent_playlists(&self, limit: usize) -> Vec<(Playlist, Option<i64>)> {
        let Ok(conn) = self.read_conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            r#"
            SELECT p.id, p.name, p.created, COALESCE(p.description,''), p.origin, p.link, p.thumb, p.synced,
                   COUNT(pi.track_id) AS cnt,
                   (SELECT pi2.track_id FROM playlist_items pi2 WHERE pi2.playlist_id = p.id ORDER BY pi2.pos ASC LIMIT 1) AS sample_tid,
                   COALESCE(MAX(t.last_played), 0.0) AS recent_ts
            FROM playlists p
            LEFT JOIN playlist_items pi ON pi.playlist_id = p.id
            LEFT JOIN tracks t ON t.id = pi.track_id
            GROUP BY p.id
            ORDER BY recent_ts DESC, p.created DESC
            LIMIT ?1
            "#,
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![limit as i64], |r| {
            let pl = Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                created: r.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
                description: r.get(3)?,
                origin: r.get(4)?,
                link: r.get(5)?,
                thumb: r.get(6)?,
                synced: r.get(7)?,
                count: r.get::<_, i64>(8)? as usize,
            };
            let sample_tid: Option<i64> = r.get(9)?;
            Ok((pl, sample_tid))
        }) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn create_playlist(
        &self,
        name: &str,
        origin: Option<&str>,
        link: Option<&str>,
        thumb: Option<&str>,
    ) -> Result<i64, String> {
        let conn = self.write_conn.lock().map_err(|_| "db lock".to_string())?;
        let ts = now_ts();
        conn.execute(
            "INSERT INTO playlists(name, created, origin, link, thumb, synced) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, ts, origin, link, thumb, origin.map(|_| ts)],
        )
        .map_err(|e| format!("create playlist failed: {e}"))?;
        Ok(conn.last_insert_rowid())
    }


    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<(), String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("playlist name cannot be empty".into());
        }
        let conn = self
            .write_conn
            .lock()
            .map_err(|_| "database lock poisoned".to_string())?;
        let updated = conn
            .execute(
                "UPDATE playlists SET name = ?1 WHERE id = ?2",
                params![trimmed, id],
            )
            .map_err(|e| format!("rename playlist failed: {e}"))?;
        if updated == 0 {
            return Err("playlist not found".into());
        }
        Ok(())
    }

    pub fn delete_playlist(&self, id: i64) {
        if let Ok(conn) = self.write_conn.lock() {
            let _ = conn.execute("DELETE FROM playlist_items WHERE playlist_id = ?1", params![id]);
            let _ = conn.execute("DELETE FROM playlists WHERE id = ?1", params![id]);
        }
    }

    pub fn playlist_tracks(&self, pid: i64) -> Vec<Track> {
        self.query_tracks(
            r#"
            SELECT t.* FROM tracks t
            JOIN playlist_items pi ON pi.track_id = t.id
            WHERE pi.playlist_id = ?1
            ORDER BY pi.pos
            "#,
            params![pid],
        )
    }

    /// Add tracks to a playlist, skipping any track already present.
    /// Returns `(added_count, skipped_count)`.
    pub fn add_to_playlist(&self, pid: i64, track_ids: &[i64]) -> (usize, usize) {
        let mut added = 0usize;
        let mut skipped = 0usize;
        if let Ok(conn) = self.write_conn.lock() {
            let mut existing: HashSet<i64> = HashSet::new();
            if let Ok(mut stmt) =
                conn.prepare("SELECT track_id FROM playlist_items WHERE playlist_id = ?1")
            {
                if let Ok(rows) = stmt.query_map(params![pid], |r| r.get::<_, i64>(0)) {
                    for id in rows.flatten() {
                        existing.insert(id);
                    }
                }
            }
            let mut pos: i64 = conn
                .query_row(
                    "SELECT COALESCE(MAX(pos), -1) + 1 FROM playlist_items WHERE playlist_id = ?1",
                    params![pid],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            for &tid in track_ids {
                if !existing.insert(tid) {
                    skipped += 1;
                    continue;
                }
                if conn
                    .execute(
                        "INSERT INTO playlist_items(playlist_id, track_id, pos) VALUES (?1, ?2, ?3)",
                        params![pid, tid, pos],
                    )
                    .is_ok()
                {
                    pos += 1;
                    added += 1;
                }
            }
        }
        (added, skipped)
    }

    /// Remove a track from a specific playlist and compact item positions.
    pub fn remove_from_playlist(&self, pid: i64, track_id: i64) -> bool {
        if let Ok(conn) = self.write_conn.lock() {
            let removed = conn
                .execute(
                    "DELETE FROM playlist_items WHERE playlist_id = ?1 AND track_id = ?2",
                    params![pid, track_id],
                )
                .unwrap_or(0);
            if removed > 0 {
                let remaining: Vec<i64> = conn
                    .prepare(
                        "SELECT track_id FROM playlist_items WHERE playlist_id = ?1 ORDER BY pos",
                    )
                    .ok()
                    .and_then(|mut s| {
                        s.query_map(params![pid], |r| r.get::<_, i64>(0))
                            .ok()
                            .map(|rows| rows.flatten().collect())
                    })
                    .unwrap_or_default();
                let _ = conn.execute(
                    "DELETE FROM playlist_items WHERE playlist_id = ?1",
                    params![pid],
                );
                for (pos, tid) in remaining.into_iter().enumerate() {
                    let _ = conn.execute(
                        "INSERT INTO playlist_items(playlist_id, track_id, pos) VALUES (?1, ?2, ?3)",
                        params![pid, tid, pos as i64],
                    );
                }
                return true;
            }
        }
        false
    }

    pub fn replace_playlist_items(&self, pid: i64, track_ids: &[i64]) {
        if let Ok(conn) = self.write_conn.lock() {
            let _ = conn.execute("DELETE FROM playlist_items WHERE playlist_id = ?1", params![pid]);
            let mut seen: HashSet<i64> = HashSet::new();
            let mut pos = 0_i64;
            for &tid in track_ids {
                if !seen.insert(tid) {
                    continue;
                }
                let _ = conn.execute(
                    "INSERT INTO playlist_items(playlist_id, track_id, pos) VALUES (?1, ?2, ?3)",
                    params![pid, tid, pos],
                );
                pos += 1;
            }
            let _ = conn.execute(
                "UPDATE playlists SET synced = ?2 WHERE id = ?1",
                params![pid, now_ts()],
            );
        }
    }

    /// Replace a streamed track ID with its newly downloaded local track ID across all playlists,
    /// preserving play counts and favorite state without introducing duplicate playlist entries.
    pub fn replace_stream_with_local(&self, stream_track_id: i64, local_track_id: i64) {
        if let Ok(conn) = self.write_conn.lock() {
            if let Ok((plays, fav)) = conn.query_row(
                "SELECT play_count, favorite FROM tracks WHERE id = ?1",
                params![stream_track_id],
                |r| Ok((r.get::<_, i32>(0)?, r.get::<_, i32>(1)?)),
            ) {
                let _ = conn.execute(
                    "UPDATE tracks SET play_count = play_count + ?2, favorite = MAX(favorite, ?3) WHERE id = ?1",
                    params![local_track_id, plays, fav],
                );
            }
            // If a playlist already contains the local track, drop the redundant stream row first
            let _ = conn.execute(
                "DELETE FROM playlist_items WHERE track_id = ?1 AND playlist_id IN (SELECT playlist_id FROM playlist_items WHERE track_id = ?2)",
                params![stream_track_id, local_track_id],
            );
            let _ = conn.execute(
                "UPDATE playlist_items SET track_id = ?2 WHERE track_id = ?1",
                params![stream_track_id, local_track_id],
            );
        }
    }

    /// Multi-signal zero-overhead SQL recommendation engine:
    /// ranks local tracks by exact/collaborator artist match, album continuity, genre,
    /// release era proximity, favorites, and listener play affinity with light freshness jitter.
    pub fn similar_tracks(&self, seed: &Track, limit: usize) -> Vec<Track> {
        if limit == 0 {
            return Vec::new();
        }
        let primary_artist = seed
            .artist
            .split(|c: char| matches!(c, ',' | '&' | ';' | '/'))
            .next()
            .unwrap_or(&seed.artist)
            .split(" feat.")
            .next()
            .unwrap_or(&seed.artist)
            .split(" ft.")
            .next()
            .unwrap_or(&seed.artist)
            .trim()
            .to_lowercase();
        let primary_like = if primary_artist.len() >= 2 {
            format!("%{primary_artist}%")
        } else {
            String::new()
        };
        let album_artist_lc = seed.albumartist.trim().to_lowercase();
        let artist_lc = seed.artist.trim().to_lowercase();
        let album_lc = seed.album.trim().to_lowercase();
        let genre_lc = seed.genre.trim().to_lowercase();

        let scored = self.query_tracks(
            r#"
            SELECT * FROM tracks
            WHERE source = 'local' AND id != ?1
              AND (
                    LOWER(artist) = ?2
                 OR (?3 != '' AND LOWER(albumartist) = ?3)
                 OR (?4 != '' AND (LOWER(artist) LIKE ?4 OR LOWER(albumartist) LIKE ?4))
                 OR (?5 != '' AND LOWER(album) = ?5)
                 OR (?6 != '' AND LOWER(genre) = ?6)
                 OR (?7 > 0 AND year > 0 AND ABS(year - ?7) <= 5)
              )
            ORDER BY (
                (CASE WHEN LOWER(artist) = ?2 OR (?3 != '' AND LOWER(albumartist) = ?3) THEN 50 ELSE 0 END)
              + (CASE WHEN ?4 != '' AND (LOWER(artist) LIKE ?4 OR LOWER(albumartist) LIKE ?4) THEN 35 ELSE 0 END)
              + (CASE WHEN ?5 != '' AND LOWER(album) = ?5 THEN 25 ELSE 0 END)
              + (CASE WHEN ?6 != '' AND LOWER(genre) = ?6 THEN 20 ELSE 0 END)
              + (CASE WHEN ?7 > 0 AND year > 0 AND ABS(year - ?7) <= 3 THEN 14
                      WHEN ?7 > 0 AND year > 0 AND ABS(year - ?7) <= 7 THEN 7 ELSE 0 END)
              + (CASE WHEN favorite != 0 THEN 10 ELSE 0 END)
              + MIN(play_count, 10)
              + (RANDOM() & 15)
            ) DESC
            LIMIT ?8
            "#,
            params![
                seed.id,
                artist_lc,
                album_artist_lc,
                primary_like,
                album_lc,
                genre_lc,
                seed.year,
                limit as i64,
            ],
        );

        if !scored.is_empty() {
            return scored;
        }
        // Graceful fallback for completely untagged tracks (no genre/year/shared artist)
        self.query_tracks(
            r#"
            SELECT * FROM tracks
            WHERE source = 'local' AND id != ?1
            ORDER BY (
                (CASE WHEN favorite != 0 THEN 12 ELSE 0 END)
              + MIN(play_count, 10)
              + (RANDOM() & 31)
            ) DESC
            LIMIT ?2
            "#,
            params![seed.id, limit as i64],
        )
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_track_count_and_max_isolates_directories() {
        let lib = Library::open(Path::new(":memory:")).expect("in-memory db");
        let root = "/music";
        for i in 1..=3 {
            let t = Track {
                path: format!("{root}/Queen/Greatest Hits/{i:02}.flac"),
                source: "local".into(),
                title: format!("Queen Track {i}"),
                artist: "Queen".into(),
                albumartist: "Queen".into(),
                album: "Greatest Hits".into(),
                track: i,
                disc: 1,
                folder: root.into(),
                ..Default::default()
            };
            lib.upsert_track(&t).unwrap();
        }
        for i in 1..=5 {
            let t = Track {
                path: format!("{root}/ABBA/Greatest Hits/{i:02}.flac"),
                source: "local".into(),
                title: format!("ABBA Track {i}"),
                artist: "ABBA".into(),
                albumartist: "ABBA".into(),
                album: "Greatest Hits".into(),
                track: i,
                disc: 1,
                folder: root.into(),
                ..Default::default()
            };
            lib.upsert_track(&t).unwrap();
        }
        assert_eq!(
            lib.album_track_count_and_max(root, Path::new("/music/Queen/Greatest Hits"), "Greatest Hits", "Queen", 1),
            (3, 3)
        );
        assert_eq!(
            lib.album_track_count_and_max(root, Path::new("/music/ABBA/Greatest Hits"), "Greatest Hits", "ABBA", 1),
            (5, 5)
        );
    }

    #[test]
    fn album_track_count_and_max_isolates_flat_library_by_albumartist() {
        let lib = Library::open(Path::new(":memory:")).expect("in-memory db");
        let root = "/music";
        for i in 1..=2 {
            let t = Track {
                path: format!("{root}/Queen - Track {i}.flac"),
                source: "local".into(),
                title: format!("Queen Track {i}"),
                artist: "Queen".into(),
                albumartist: "Queen".into(),
                album: "Greatest Hits".into(),
                track: i,
                disc: 1,
                folder: root.into(),
                ..Default::default()
            };
            lib.upsert_track(&t).unwrap();
        }
        for i in 1..=4 {
            let t = Track {
                path: format!("{root}/ABBA - Track {i}.flac"),
                source: "local".into(),
                title: format!("ABBA Track {i}"),
                artist: "ABBA".into(),
                albumartist: "ABBA".into(),
                album: "Greatest Hits".into(),
                track: i,
                disc: 1,
                folder: root.into(),
                ..Default::default()
            };
            lib.upsert_track(&t).unwrap();
        }
        assert_eq!(
            lib.album_track_count_and_max(root, Path::new(root), "Greatest Hits", "Queen", 1),
            (2, 2)
        );
        assert_eq!(
            lib.album_track_count_and_max(root, Path::new(root), "Greatest Hits", "ABBA", 1),
            (4, 4)
        );
    }

    #[test]
    fn playlist_dedup_and_remove() {
        let lib = Library::open(Path::new(":memory:")).expect("in-memory db");
        let mut ids = Vec::new();
        for i in 1..=3 {
            let t = Track {
                path: format!("/music/song_{i}.flac"),
                source: "local".into(),
                title: format!("Song {i}"),
                artist: "Artist".into(),
                ..Default::default()
            };
            ids.push(lib.upsert_track(&t).unwrap());
        }
        let pid = lib.create_playlist("Road Trip", None, None, None).unwrap();
        assert_eq!(lib.add_to_playlist(pid, &[ids[0], ids[1], ids[0]]), (2, 1));
        assert_eq!(lib.add_to_playlist(pid, &[ids[1], ids[2]]), (1, 1));
        assert_eq!(lib.playlist_tracks(pid).len(), 3);
        assert!(lib.remove_from_playlist(pid, ids[1]));
        let remaining: Vec<i64> = lib.playlist_tracks(pid).into_iter().map(|t| t.id).collect();
        assert_eq!(remaining, vec![ids[0], ids[2]]);
        assert!(!lib.remove_from_playlist(pid, ids[1]));
    }
}
