//! Local database: saved reels and collections (see docs/FEATURES.md).
//!
//! Kotlin never touches SQLite; it calls the exported methods of [`Store`]. Only metadata is
//! stored. CDN video URLs expire, so they are re-resolved when a saved reel is played.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

use crate::{ReelInfo, StoreError};

/// Numbered migrations; the database `user_version` is the number of applied ones.
const MIGRATIONS: &[&str] = &[
    // 1: reels, collections, membership
    "CREATE TABLE reel (
        shortcode TEXT PRIMARY KEY,
        url TEXT NOT NULL,
        author TEXT,
        caption TEXT,
        thumbnail_url TEXT,
        saved_at INTEGER NOT NULL,
        local_path TEXT
    );
    CREATE TABLE collection (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL UNIQUE COLLATE NOCASE,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE collection_reel (
        collection_id INTEGER NOT NULL REFERENCES collection(id) ON DELETE CASCADE,
        shortcode TEXT NOT NULL REFERENCES reel(shortcode) ON DELETE CASCADE,
        added_at INTEGER NOT NULL,
        PRIMARY KEY (collection_id, shortcode)
    );
    CREATE INDEX collection_reel_by_reel ON collection_reel(shortcode);",
    // 2: thumbnails kept on the device
    "ALTER TABLE reel ADD COLUMN local_thumbnail TEXT;",
    // 3: photo posts, which have no video to download
    "ALTER TABLE reel ADD COLUMN is_photos INTEGER NOT NULL DEFAULT 0;",
];

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SavedReel {
    pub shortcode: String,
    /// Canonical link of the post (Instagram or TikTok), never a CDN URL.
    pub url: String,
    pub author: Option<String>,
    pub caption: Option<String>,
    pub thumbnail_url: Option<String>,
    /// Unix seconds.
    pub saved_at: i64,
    /// The downloaded video, when there is one.
    pub local_path: Option<String>,
    /// The thumbnail kept on the device, when there is one.
    pub local_thumbnail: Option<String>,
    /// A photo post: there is no video to download.
    pub is_photos: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub reel_count: u32,
}

#[derive(uniffi::Object)]
pub struct Store {
    conn: Mutex<Connection>,
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        match &e {
            rusqlite::Error::SqliteFailure(f, _) if f.code == ErrorCode::ConstraintViolation => {
                match f.extended_code.get() {
                    rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE => Self::DuplicateName,
                    rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY => Self::NotFound,
                    _ => Self::Db {
                        detail: e.to_string(),
                    },
                }
            }
            _ => Self::Db {
                detail: e.to_string(),
            },
        }
    }
}

fn clean_name(name: &str) -> Result<&str, StoreError> {
    let name = name.trim();
    if name.is_empty() {
        Err(StoreError::EmptyName)
    } else {
        Ok(name)
    }
}

fn saved_reel(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavedReel> {
    // A restored backup brings back the database but not the downloaded files.
    let existing = |p: Option<String>| p.filter(|p| Path::new(p).is_file());
    Ok(SavedReel {
        shortcode: row.get(0)?,
        url: row.get(1)?,
        author: row.get(2)?,
        caption: row.get(3)?,
        thumbnail_url: row.get(4)?,
        saved_at: row.get(5)?,
        local_path: existing(row.get(6)?),
        local_thumbnail: existing(row.get(7)?),
        is_photos: row.get(8)?,
    })
}

const REEL_COLUMNS: &str = "r.shortcode, r.url, r.author, r.caption, r.thumbnail_url, r.saved_at, \
     r.local_path, r.local_thumbnail, r.is_photos";

fn remove_file(path: Option<String>) {
    let Some(path) = path else { return };
    if let Err(e) = std::fs::remove_file(&path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("could not delete a downloaded file: {e}");
    }
}

impl Store {
    fn from_connection(mut conn: Connection) -> Result<Self, StoreError> {
        conn.pragma_update(None, "foreign_keys", true)?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    #[cfg(test)]
    fn in_memory() -> Self {
        Self::from_connection(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock cannot leave SQLite half-written, so keep going.
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }
}

fn migrate(conn: &mut Connection) -> Result<(), StoreError> {
    let current: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let current = usize::try_from(current).unwrap_or(0);
    if current > MIGRATIONS.len() {
        return Err(StoreError::Db {
            detail: format!("database version {current} is newer than this app"),
        });
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

#[uniffi::export]
impl Store {
    /// Opens (creating and migrating if needed) `<dir>/insider.db`.
    #[uniffi::constructor]
    pub fn open(dir: String) -> Result<Arc<Self>, StoreError> {
        let path = Path::new(&dir).join("insider.db");
        let conn = Connection::open(path)?;
        Ok(Arc::new(Self::from_connection(conn)?))
    }

    /// Saves (or refreshes) a reel. Stores the canonical link, never the expiring video URL.
    /// Existing collection memberships are kept.
    pub fn save_reel(&self, reel: ReelInfo) -> Result<(), StoreError> {
        // Canonicalized again here, so only a post link can ever be stored.
        let url = crate::normalize_url(reel.url).map_err(|e| StoreError::Db {
            detail: e.to_string(),
        })?;
        self.db().execute(
            "INSERT INTO reel (shortcode, url, author, caption, thumbnail_url, is_photos, saved_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, strftime('%s','now'))
             ON CONFLICT(shortcode) DO UPDATE SET
                url = excluded.url, author = excluded.author, caption = excluded.caption,
                thumbnail_url = excluded.thumbnail_url, is_photos = excluded.is_photos",
            params![
                reel.shortcode,
                url,
                reel.author,
                reel.caption,
                reel.thumbnail_url,
                !reel.slides.is_empty()
            ],
        )?;
        Ok(())
    }

    /// Removes a reel everywhere (its memberships and downloaded files too).
    pub fn unsave_reel(&self, shortcode: String) -> Result<(), StoreError> {
        let Some(reel) = self.get_saved(shortcode.clone())? else {
            return Ok(());
        };
        self.db()
            .execute("DELETE FROM reel WHERE shortcode = ?1", [shortcode])?;
        remove_file(reel.local_path);
        remove_file(reel.local_thumbnail);
        Ok(())
    }

    pub fn get_saved(&self, shortcode: String) -> Result<Option<SavedReel>, StoreError> {
        Ok(self
            .db()
            .query_row(
                &format!("SELECT {REEL_COLUMNS} FROM reel r WHERE r.shortcode = ?1"),
                [shortcode],
                saved_reel,
            )
            .optional()?)
    }

    /// Records the downloaded files of a saved reel. A missing thumbnail keeps the old one.
    pub fn set_download(
        &self,
        shortcode: String,
        video_path: String,
        thumbnail_path: Option<String>,
    ) -> Result<(), StoreError> {
        let n = self.db().execute(
            "UPDATE reel SET local_path = ?2, local_thumbnail = COALESCE(?3, local_thumbnail)
             WHERE shortcode = ?1",
            params![shortcode, video_path, thumbnail_path],
        )?;
        if n == 0 {
            Err(StoreError::NotFound)
        } else {
            Ok(())
        }
    }

    pub fn set_thumbnail(&self, shortcode: String, path: String) -> Result<(), StoreError> {
        let n = self.db().execute(
            "UPDATE reel SET local_thumbnail = ?2 WHERE shortcode = ?1",
            params![shortcode, path],
        )?;
        if n == 0 {
            Err(StoreError::NotFound)
        } else {
            Ok(())
        }
    }

    /// Deletes the downloaded video; the reel stays saved.
    pub fn remove_download(&self, shortcode: String) -> Result<(), StoreError> {
        let Some(reel) = self.get_saved(shortcode.clone())? else {
            return Err(StoreError::NotFound);
        };
        self.db().execute(
            "UPDATE reel SET local_path = NULL WHERE shortcode = ?1",
            [shortcode],
        )?;
        remove_file(reel.local_path);
        Ok(())
    }

    /// A downloaded reel as playable offline: `video_url` is the file. Comments and sound
    /// are not stored, so they are empty. None when there is no downloaded file.
    pub fn offline_reel(&self, shortcode: String) -> Result<Option<ReelInfo>, StoreError> {
        let Some(reel) = self.get_saved(shortcode)? else {
            return Ok(None);
        };
        let Some(video) = reel
            .local_path
            .and_then(|p| url::Url::from_file_path(p).ok())
        else {
            return Ok(None);
        };
        Ok(Some(ReelInfo {
            shortcode: reel.shortcode,
            url: reel.url,
            video_url: video.into(),
            video_headers: Default::default(),
            thumbnail_url: reel.thumbnail_url,
            caption: reel.caption,
            author: reel.author,
            duration_ms: None,
            comment_count: None,
            comments: Vec::new(),
            music: None,
            media_id: None,
            comments_cursor: None,
            slides: Vec::new(),
        }))
    }

    pub fn is_saved(&self, shortcode: String) -> Result<bool, StoreError> {
        Ok(self
            .db()
            .query_row(
                "SELECT 1 FROM reel WHERE shortcode = ?1",
                [shortcode],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Saved reels, newest first: all of them, or those in one collection.
    pub fn list_saved(&self, collection: Option<i64>) -> Result<Vec<SavedReel>, StoreError> {
        let db = self.db();
        let sql = match collection {
            None => {
                format!("SELECT {REEL_COLUMNS} FROM reel r ORDER BY r.saved_at DESC, r.rowid DESC")
            }
            Some(_) => format!(
                "SELECT {REEL_COLUMNS} FROM reel r
                 JOIN collection_reel m ON m.shortcode = r.shortcode AND m.collection_id = ?1
                 ORDER BY m.added_at DESC, m.rowid DESC"
            ),
        };
        let mut stmt = db.prepare(&sql)?;
        let rows = match collection {
            None => stmt.query_map([], saved_reel)?.collect::<Result<_, _>>()?,
            Some(id) => stmt
                .query_map([id], saved_reel)?
                .collect::<Result<_, _>>()?,
        };
        Ok(rows)
    }

    pub fn create_collection(&self, name: String) -> Result<Collection, StoreError> {
        let name = clean_name(&name)?;
        let db = self.db();
        db.execute(
            "INSERT INTO collection (name, created_at) VALUES (?1, strftime('%s','now'))",
            [name],
        )?;
        let id = db.last_insert_rowid();
        let created_at = db.query_row(
            "SELECT created_at FROM collection WHERE id = ?1",
            [id],
            |r| r.get(0),
        )?;
        Ok(Collection {
            id,
            name: name.to_string(),
            created_at,
            reel_count: 0,
        })
    }

    pub fn rename_collection(&self, id: i64, name: String) -> Result<(), StoreError> {
        let name = clean_name(&name)?;
        let n = self.db().execute(
            "UPDATE collection SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        if n == 0 {
            Err(StoreError::NotFound)
        } else {
            Ok(())
        }
    }

    /// Deletes the collection only; its reels stay saved.
    pub fn delete_collection(&self, id: i64) -> Result<(), StoreError> {
        let n = self
            .db()
            .execute("DELETE FROM collection WHERE id = ?1", [id])?;
        if n == 0 {
            Err(StoreError::NotFound)
        } else {
            Ok(())
        }
    }

    /// All collections by name, with their reel counts.
    pub fn list_collections(&self) -> Result<Vec<Collection>, StoreError> {
        let db = self.db();
        let mut stmt = db.prepare(
            "SELECT c.id, c.name, c.created_at, COUNT(m.shortcode)
             FROM collection c LEFT JOIN collection_reel m ON m.collection_id = c.id
             GROUP BY c.id ORDER BY c.name COLLATE NOCASE",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Collection {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created_at: r.get(2)?,
                    reel_count: r.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Ids of the collections a reel is in.
    pub fn collections_of(&self, shortcode: String) -> Result<Vec<i64>, StoreError> {
        let db = self.db();
        let mut stmt = db.prepare(
            "SELECT collection_id FROM collection_reel WHERE shortcode = ?1 ORDER BY collection_id",
        )?;
        let rows = stmt
            .query_map([shortcode], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Adds a saved reel to a collection (idempotent).
    pub fn add_to_collection(&self, shortcode: String, collection: i64) -> Result<(), StoreError> {
        self.db().execute(
            "INSERT OR IGNORE INTO collection_reel (collection_id, shortcode, added_at)
             VALUES (?1, ?2, strftime('%s','now'))",
            params![collection, shortcode],
        )?;
        Ok(())
    }

    pub fn remove_from_collection(
        &self,
        shortcode: String,
        collection: i64,
    ) -> Result<(), StoreError> {
        self.db().execute(
            "DELETE FROM collection_reel WHERE collection_id = ?1 AND shortcode = ?2",
            params![collection, shortcode],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reel(code: &str) -> ReelInfo {
        ReelInfo {
            shortcode: code.into(),
            url: format!("https://www.instagram.com/reel/{code}/?igsh=x"),
            video_headers: Default::default(),
            video_url: "https://cdn.example/v.mp4?sig=expiring".into(),
            thumbnail_url: Some("https://cdn.example/t.jpg".into()),
            caption: Some("cap".into()),
            author: Some("someone".into()),
            duration_ms: Some(1000),
            comment_count: None,
            comments: vec![],
            music: None,
            media_id: None,
            comments_cursor: None,
            slides: Vec::new(),
        }
    }

    #[test]
    fn migrates_once_and_reopens() {
        let dir = std::env::temp_dir().join(format!("insider-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = Store::open(dir.to_string_lossy().into()).unwrap();
        s.save_reel(reel("A")).unwrap();
        drop(s);
        let s = Store::open(dir.to_string_lossy().into()).unwrap();
        assert_eq!(s.list_saved(None).unwrap().len(), 1);
        let v: i64 = s
            .db()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v, MIGRATIONS.len() as i64);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn rejects_a_newer_database() {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(migrate(&mut c), Err(StoreError::Db { .. })));
    }

    #[test]
    fn save_is_an_upsert_and_stores_no_cdn_url() {
        let s = Store::in_memory();
        s.save_reel(reel("A")).unwrap();
        let mut again = reel("A");
        again.caption = Some("new".into());
        s.save_reel(again).unwrap();
        let saved = s.list_saved(None).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].caption.as_deref(), Some("new"));
        assert_eq!(saved[0].url, "https://www.instagram.com/reel/A/");
        assert!(s.is_saved("A".into()).unwrap());
        assert!(!s.is_saved("B".into()).unwrap());
    }

    #[test]
    fn tiktok_videos_are_saved_next_to_reels() {
        let s = Store::in_memory();
        let mut t = reel("tt:123");
        t.url = "https://www.tiktok.com/@a/video/123?x=1".into();
        s.save_reel(t).unwrap();
        s.save_reel(reel("A")).unwrap();
        let c = s.create_collection("Mix".into()).unwrap();
        s.add_to_collection("tt:123".into(), c.id).unwrap();
        s.add_to_collection("A".into(), c.id).unwrap();
        let urls: Vec<_> = s
            .list_saved(Some(c.id))
            .unwrap()
            .into_iter()
            .map(|r| r.url)
            .collect();
        assert_eq!(urls.len(), 2);
        assert!(urls.contains(&"https://www.tiktok.com/@a/video/123".to_string()));
    }

    fn scratch(name: &str) -> String {
        let p = std::env::temp_dir().join(format!("insider-file-{name}-{}", std::process::id()));
        std::fs::write(&p, b"x").unwrap();
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn downloads_play_offline_and_are_deleted_with_the_reel() {
        let s = Store::in_memory();
        let (video, thumb) = (scratch("video"), scratch("thumb"));
        assert_eq!(
            s.set_download("A".into(), video.clone(), None),
            Err(StoreError::NotFound)
        );
        s.save_reel(reel("A")).unwrap();
        assert!(s.offline_reel("A".into()).unwrap().is_none());
        s.set_download("A".into(), video.clone(), Some(thumb.clone()))
            .unwrap();
        // Saving again must not forget the files.
        s.save_reel(reel("A")).unwrap();
        let offline = s.offline_reel("A".into()).unwrap().unwrap();
        assert!(offline.video_url.starts_with("file:///"));
        assert_eq!(offline.url, "https://www.instagram.com/reel/A/");
        assert_eq!(offline.author.as_deref(), Some("someone"));

        s.remove_download("A".into()).unwrap();
        assert!(!Path::new(&video).exists());
        assert!(Path::new(&thumb).exists());
        assert!(s.is_saved("A".into()).unwrap());

        let video = scratch("video2");
        s.set_download("A".into(), video.clone(), None).unwrap();
        s.unsave_reel("A".into()).unwrap();
        assert!(!Path::new(&video).exists() && !Path::new(&thumb).exists());
    }

    #[test]
    fn a_vanished_file_is_not_played() {
        let s = Store::in_memory();
        s.save_reel(reel("A")).unwrap();
        s.set_download(
            "A".into(),
            "/nonexistent/a.mp4".into(),
            Some("/nonexistent/a.jpg".into()),
        )
        .unwrap();
        let saved = s.get_saved("A".into()).unwrap().unwrap();
        assert_eq!((saved.local_path, saved.local_thumbnail), (None, None));
        assert!(s.offline_reel("A".into()).unwrap().is_none());
    }

    #[test]
    fn upgrades_a_version_1_database() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch(MIGRATIONS[0]).unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        c.execute(
            "INSERT INTO reel (shortcode, url, saved_at) VALUES ('A', 'u', 1)",
            [],
        )
        .unwrap();
        migrate(&mut c).unwrap();
        let s = Store {
            conn: Mutex::new(c),
        };
        let saved = &s.list_saved(None).unwrap()[0];
        assert_eq!(saved.local_thumbnail, None);
        assert!(!saved.is_photos);
    }

    #[test]
    fn photo_posts_are_marked() {
        let s = Store::in_memory();
        // Saved before photo posts were known: saving again marks it.
        s.save_reel(reel("A")).unwrap();
        let is_photos = || s.get_saved("A".into()).unwrap().unwrap().is_photos;
        assert!(!is_photos());
        let mut photos = reel("A");
        photos.slides = vec!["https://cdn.example/1.jpg".into()];
        s.save_reel(photos).unwrap();
        assert!(is_photos());
    }

    #[test]
    fn resaving_keeps_memberships() {
        let s = Store::in_memory();
        let c = s.create_collection("Cats".into()).unwrap();
        s.save_reel(reel("A")).unwrap();
        s.add_to_collection("A".into(), c.id).unwrap();
        s.save_reel(reel("A")).unwrap();
        assert_eq!(s.collections_of("A".into()).unwrap(), vec![c.id]);
    }

    #[test]
    fn many_to_many_and_unsaved_reels_listed_under_all() {
        let s = Store::in_memory();
        let (a, b) = (
            s.create_collection("A".into()).unwrap(),
            s.create_collection("B".into()).unwrap(),
        );
        for code in ["X", "Y", "Z"] {
            s.save_reel(reel(code)).unwrap();
        }
        s.add_to_collection("X".into(), a.id).unwrap();
        s.add_to_collection("X".into(), b.id).unwrap();
        s.add_to_collection("X".into(), b.id).unwrap(); // idempotent
        s.add_to_collection("Y".into(), b.id).unwrap();
        assert_eq!(s.list_saved(None).unwrap().len(), 3); // Z is in no collection
        assert_eq!(s.list_saved(Some(a.id)).unwrap().len(), 1);
        assert_eq!(s.list_saved(Some(b.id)).unwrap().len(), 2);
        let counts: Vec<_> = s
            .list_collections()
            .unwrap()
            .iter()
            .map(|c| c.reel_count)
            .collect();
        assert_eq!(counts, vec![1, 2]);
        s.remove_from_collection("X".into(), b.id).unwrap();
        assert_eq!(s.collections_of("X".into()).unwrap(), vec![a.id]);
    }

    #[test]
    fn deleting_a_collection_keeps_reels() {
        let s = Store::in_memory();
        let c = s.create_collection("Gone".into()).unwrap();
        s.save_reel(reel("A")).unwrap();
        s.add_to_collection("A".into(), c.id).unwrap();
        s.delete_collection(c.id).unwrap();
        assert_eq!(s.list_saved(None).unwrap().len(), 1);
        assert!(s.collections_of("A".into()).unwrap().is_empty());
        assert_eq!(s.delete_collection(c.id), Err(StoreError::NotFound));
    }

    #[test]
    fn unsave_removes_memberships() {
        let s = Store::in_memory();
        let c = s.create_collection("C".into()).unwrap();
        s.save_reel(reel("A")).unwrap();
        s.add_to_collection("A".into(), c.id).unwrap();
        s.unsave_reel("A".into()).unwrap();
        assert_eq!(s.list_collections().unwrap()[0].reel_count, 0);
    }

    #[test]
    fn collection_names_are_validated() {
        let s = Store::in_memory();
        assert_eq!(
            s.create_collection("  ".into()).unwrap_err(),
            StoreError::EmptyName
        );
        let c = s.create_collection("  Cats ".into()).unwrap();
        assert_eq!(c.name, "Cats");
        assert_eq!(
            s.create_collection("cats".into()).unwrap_err(),
            StoreError::DuplicateName
        );
        let d = s.create_collection("Dogs".into()).unwrap();
        assert_eq!(
            s.rename_collection(d.id, "CATS".into()),
            Err(StoreError::DuplicateName)
        );
        assert_eq!(s.rename_collection(d.id, "Birds".into()), Ok(()));
        assert_eq!(
            s.rename_collection(999, "X".into()),
            Err(StoreError::NotFound)
        );
    }

    #[test]
    fn adding_unknown_reel_or_collection_fails() {
        let s = Store::in_memory();
        let c = s.create_collection("C".into()).unwrap();
        assert_eq!(
            s.add_to_collection("nope".into(), c.id),
            Err(StoreError::NotFound)
        );
        s.save_reel(reel("A")).unwrap();
        assert_eq!(
            s.add_to_collection("A".into(), 999),
            Err(StoreError::NotFound)
        );
    }
}
