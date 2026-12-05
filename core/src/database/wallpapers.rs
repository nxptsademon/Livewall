use std::collections::HashMap;
use std::path::Path;

use livewall_protocol::{RenderSettings, WallpaperKind};
use rusqlite::{params, OptionalExtension, Row};

use super::Database;
use crate::error::{Error, Result};
use crate::models::{NewWallpaper, Wallpaper, WallpaperOrigin, WallpaperPatch};
use crate::utils::now_ms;

const COLUMNS: &str =
    "id, title, kind, location, managed, content_hash, file_size, width, height, fps, \
    duration_ms, codec, file_created_at, imported_at, last_used_at, use_count, favorite, category, \
    description, author, settings, thumbnail, origin, origin_ref";

/// Row data before tags/collections are attached.
fn from_row(row: &Row<'_>, thumbnails: &Path) -> rusqlite::Result<Wallpaper> {
    let kind: String = row.get(2)?;
    let settings: String = row.get(20)?;
    let thumbnail: Option<String> = row.get(21)?;
    let origin: String = row.get(22)?;
    Ok(Wallpaper {
        id: row.get(0)?,
        title: row.get(1)?,
        kind: WallpaperKind::parse(&kind).unwrap_or(WallpaperKind::Image),
        location: row.get(3)?,
        managed: row.get(4)?,
        content_hash: row.get(5)?,
        file_size: row.get::<_, i64>(6)?.max(0) as u64,
        width: row.get(7)?,
        height: row.get(8)?,
        fps: row.get(9)?,
        duration_ms: row.get::<_, Option<i64>>(10)?.map(|v| v.max(0) as u64),
        codec: row.get(11)?,
        file_created_at: row.get(12)?,
        imported_at: row.get(13)?,
        last_used_at: row.get(14)?,
        use_count: row.get(15)?,
        favorite: row.get(16)?,
        category: row.get(17)?,
        description: row.get(18)?,
        author: row.get(19)?,
        tags: Vec::new(),
        collections: Vec::new(),
        settings: serde_json::from_str::<RenderSettings>(&settings).unwrap_or_default(),
        thumbnail: thumbnail
            .map(|name| thumbnails.join(name))
            .filter(|path| path.is_file())
            .map(|path| path.to_string_lossy().into_owned()),
        origin: WallpaperOrigin::parse(&origin),
        origin_ref: row.get(23)?,
    })
}

impl Database {
    /// All wallpapers with tags and collection membership, most recent first.
    pub fn list_wallpapers(&self, thumbnails: &Path) -> Result<Vec<Wallpaper>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM wallpapers ORDER BY imported_at DESC"
        ))?;
        let mut wallpapers = stmt
            .query_map([], |row| from_row(row, thumbnails))?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut tags: HashMap<String, Vec<String>> = HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT wt.wallpaper_id, t.name FROM wallpaper_tags wt JOIN tags t ON t.id = wt.tag_id ORDER BY t.name",
        )?;
        for row in stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })? {
            let (id, name) = row?;
            tags.entry(id).or_default().push(name);
        }
        let mut collections: HashMap<String, Vec<String>> = HashMap::new();
        let mut stmt = conn.prepare("SELECT wallpaper_id, collection_id FROM collection_items")?;
        for row in stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })? {
            let (id, collection) = row?;
            collections.entry(id).or_default().push(collection);
        }
        for wallpaper in &mut wallpapers {
            wallpaper.tags = tags.remove(&wallpaper.id).unwrap_or_default();
            wallpaper.collections = collections.remove(&wallpaper.id).unwrap_or_default();
        }
        Ok(wallpapers)
    }

    pub fn get_wallpaper(&self, id: &str, thumbnails: &Path) -> Result<Wallpaper> {
        let conn = self.conn.lock();
        let mut wallpaper = conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM wallpapers WHERE id = ?1"),
                [id],
                |row| from_row(row, thumbnails),
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(id.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT t.name FROM wallpaper_tags wt JOIN tags t ON t.id = wt.tag_id WHERE wt.wallpaper_id = ?1 ORDER BY t.name",
        )?;
        wallpaper.tags = stmt
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut stmt =
            conn.prepare("SELECT collection_id FROM collection_items WHERE wallpaper_id = ?1")?;
        wallpaper.collections = stmt
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(wallpaper)
    }

    pub fn find_by_hash(&self, hash: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .lock()
            .query_row(
                "SELECT id FROM wallpapers WHERE content_hash = ?1 LIMIT 1",
                [hash],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn find_by_location(&self, location: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .lock()
            .query_row(
                "SELECT id FROM wallpapers WHERE location = ?1 COLLATE NOCASE LIMIT 1",
                [location],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Number of entries that point at `location` (duplicates share files).
    pub fn location_references(&self, location: &str) -> Result<u32> {
        Ok(self.conn.lock().query_row(
            "SELECT COUNT(*) FROM wallpapers WHERE location = ?1 COLLATE NOCASE",
            [location],
            |row| row.get(0),
        )?)
    }

    pub fn insert_wallpaper(&self, id: &str, new: &NewWallpaper) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO wallpapers (id, title, kind, location, managed, content_hash, file_size, width, height, \
             fps, duration_ms, codec, file_created_at, imported_at, category, description, author, settings, \
             origin, origin_ref) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            params![
                id,
                new.title,
                new.kind.as_str(),
                new.location,
                new.managed,
                new.content_hash,
                new.file_size as i64,
                new.media.width,
                new.media.height,
                new.media.fps,
                new.media.duration_ms.map(|v| v as i64),
                new.media.codec,
                new.file_created_at,
                now_ms(),
                new.category,
                new.description,
                new.author,
                serde_json::to_string(&new.settings)?,
                new.origin.as_str(),
                new.origin_ref,
            ],
        )?;
        set_tags(&tx, id, &new.tags)?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_wallpaper(&self, id: &str, patch: &WallpaperPatch) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM wallpapers WHERE id = ?1)",
            [id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(Error::NotFound(id.to_string()));
        }
        if let Some(title) = &patch.title {
            let title = title.trim();
            if title.is_empty() {
                return Err(Error::Invalid("the title cannot be empty".into()));
            }
            tx.execute(
                "UPDATE wallpapers SET title = ?2 WHERE id = ?1",
                (id, title),
            )?;
        }
        if let Some(favorite) = patch.favorite {
            tx.execute(
                "UPDATE wallpapers SET favorite = ?2 WHERE id = ?1",
                (id, favorite),
            )?;
        }
        if let Some(category) = &patch.category {
            tx.execute(
                "UPDATE wallpapers SET category = ?2 WHERE id = ?1",
                (id, category.trim()),
            )?;
        }
        if let Some(description) = &patch.description {
            tx.execute(
                "UPDATE wallpapers SET description = ?2 WHERE id = ?1",
                (id, description),
            )?;
        }
        if let Some(author) = &patch.author {
            tx.execute(
                "UPDATE wallpapers SET author = ?2 WHERE id = ?1",
                (id, author.trim()),
            )?;
        }
        if let Some(settings) = &patch.settings {
            tx.execute(
                "UPDATE wallpapers SET settings = ?2 WHERE id = ?1",
                (id, serde_json::to_string(&settings.sanitized())?),
            )?;
        }
        if let Some(tags) = &patch.tags {
            set_tags(&tx, id, tags)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_thumbnail(&self, id: &str, file_name: Option<&str>) -> Result<()> {
        self.conn.lock().execute(
            "UPDATE wallpapers SET thumbnail = ?2 WHERE id = ?1",
            (id, file_name),
        )?;
        Ok(())
    }

    pub fn set_media_info(&self, id: &str, media: &crate::MediaInfo) -> Result<()> {
        self.conn.lock().execute(
            "UPDATE wallpapers SET width = ?2, height = ?3, fps = ?4, duration_ms = ?5, codec = ?6 WHERE id = ?1",
            params![id, media.width, media.height, media.fps, media.duration_ms.map(|v| v as i64), media.codec],
        )?;
        Ok(())
    }

    pub fn mark_used(&self, id: &str) -> Result<()> {
        self.conn.lock().execute(
            "UPDATE wallpapers SET last_used_at = ?2, use_count = use_count + 1 WHERE id = ?1",
            (id, now_ms()),
        )?;
        Ok(())
    }

    pub fn delete_wallpaper(&self, id: &str) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM wallpapers WHERE id = ?1", [id])?;
        tx.execute(
            "DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM wallpaper_tags)",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// `(id, thumbnail file, last activity)` for cache maintenance.
    pub fn thumbnail_usage(&self) -> Result<Vec<(String, Option<String>, i64)>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare("SELECT id, thumbnail, COALESCE(last_used_at, imported_at) FROM wallpapers")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn all_tags(&self) -> Result<Vec<String>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT name FROM tags ORDER BY name COLLATE NOCASE")?;
        let tags = stmt
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(tags)
    }

    pub fn all_categories(&self) -> Result<Vec<String>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT category FROM wallpapers WHERE category <> '' ORDER BY category COLLATE NOCASE",
        )?;
        let categories = stmt
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(categories)
    }

    pub fn wallpaper_count(&self) -> Result<u32> {
        Ok(self
            .conn
            .lock()
            .query_row("SELECT COUNT(*) FROM wallpapers", [], |row| row.get(0))?)
    }
}

fn set_tags(tx: &rusqlite::Transaction<'_>, id: &str, tags: &[String]) -> Result<()> {
    tx.execute("DELETE FROM wallpaper_tags WHERE wallpaper_id = ?1", [id])?;
    for tag in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let tag: String = tag.chars().take(48).collect();
        tx.execute("INSERT OR IGNORE INTO tags (name) VALUES (?1)", [&tag])?;
        tx.execute(
            "INSERT OR IGNORE INTO wallpaper_tags (wallpaper_id, tag_id) SELECT ?1, id FROM tags WHERE name = ?2",
            (id, &tag),
        )?;
    }
    tx.execute(
        "DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM wallpaper_tags)",
        [],
    )?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::models::MediaInfo;

    pub(crate) fn sample(title: &str) -> NewWallpaper {
        NewWallpaper {
            title: title.into(),
            kind: WallpaperKind::Video,
            location: format!("C:\\walls\\{title}.mp4"),
            managed: false,
            content_hash: Some(format!("hash-{title}")),
            file_size: 42,
            media: MediaInfo {
                width: Some(1920),
                height: Some(1080),
                fps: Some(30.0),
                ..Default::default()
            },
            file_created_at: None,
            category: "Nature".into(),
            description: String::new(),
            author: String::new(),
            tags: vec!["calm".into(), "Forest".into()],
            settings: RenderSettings::default(),
            origin: WallpaperOrigin::Local,
            origin_ref: None,
        }
    }

    #[test]
    fn insert_list_update_delete() {
        let db = Database::open_in_memory().unwrap();
        let thumbs = Path::new("/nonexistent");
        db.insert_wallpaper("a", &sample("alpha")).unwrap();
        db.insert_wallpaper("b", &sample("beta")).unwrap();

        let all = db.list_wallpapers(thumbs).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].tags, vec!["calm".to_string(), "Forest".to_string()]);

        db.update_wallpaper(
            "a",
            &WallpaperPatch {
                favorite: Some(true),
                tags: Some(vec!["night".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        let a = db.get_wallpaper("a", thumbs).unwrap();
        assert!(a.favorite);
        assert_eq!(a.tags, vec!["night".to_string()]);
        assert_eq!(db.all_tags().unwrap(), vec!["calm", "Forest", "night"]);

        assert_eq!(db.find_by_hash("hash-beta").unwrap().as_deref(), Some("b"));
        db.mark_used("b").unwrap();
        assert_eq!(db.get_wallpaper("b", thumbs).unwrap().use_count, 1);

        db.delete_wallpaper("b").unwrap();
        assert!(matches!(
            db.get_wallpaper("b", thumbs),
            Err(Error::NotFound(_))
        ));
        assert_eq!(db.all_tags().unwrap(), vec!["night"]);
    }

    #[test]
    fn rejects_empty_title() {
        let db = Database::open_in_memory().unwrap();
        db.insert_wallpaper("a", &sample("alpha")).unwrap();
        let err = db.update_wallpaper(
            "a",
            &WallpaperPatch {
                title: Some("  ".into()),
                ..Default::default()
            },
        );
        assert!(matches!(err, Err(Error::Invalid(_))));
    }

    #[test]
    fn key_value_store() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.get_value::<u32>("x").unwrap(), None);
        db.set_value("x", &7u32).unwrap();
        db.set_value("x", &8u32).unwrap();
        assert_eq!(db.get_value::<u32>("x").unwrap(), Some(8));
    }
}
