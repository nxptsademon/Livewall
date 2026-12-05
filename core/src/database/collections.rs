use std::collections::HashMap;

use rusqlite::OptionalExtension;

use super::Database;
use crate::error::{Error, Result};
use crate::models::Collection;
use crate::utils::now_ms;

impl Database {
    pub fn list_collections(&self) -> Result<Vec<Collection>> {
        let conn = self.conn.lock();
        let mut items: HashMap<String, Vec<String>> = HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT collection_id, wallpaper_id FROM collection_items ORDER BY position",
        )?;
        for row in stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })? {
            let (collection, wallpaper) = row?;
            items.entry(collection).or_default().push(wallpaper);
        }
        let mut stmt = conn
            .prepare("SELECT id, name, created_at FROM collections ORDER BY name COLLATE NOCASE")?;
        let collections = stmt
            .query_map([], |row| {
                Ok(Collection {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    created_at: row.get(2)?,
                    wallpaper_ids: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .map(|mut c| {
                c.wallpaper_ids = items.remove(&c.id).unwrap_or_default();
                c
            })
            .collect();
        Ok(collections)
    }

    pub fn create_collection(&self, name: &str) -> Result<Collection> {
        let name = validate_name(name)?;
        let collection = Collection {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            created_at: now_ms(),
            wallpaper_ids: Vec::new(),
        };
        self.conn.lock().execute(
            "INSERT INTO collections (id, name, created_at) VALUES (?1, ?2, ?3)",
            (&collection.id, &collection.name, collection.created_at),
        )?;
        Ok(collection)
    }

    pub fn rename_collection(&self, id: &str, name: &str) -> Result<()> {
        let name = validate_name(name)?;
        let changed = self
            .conn
            .lock()
            .execute("UPDATE collections SET name = ?2 WHERE id = ?1", (id, name))?;
        if changed == 0 {
            return Err(Error::NotFound(id.to_string()));
        }
        Ok(())
    }

    pub fn delete_collection(&self, id: &str) -> Result<()> {
        self.conn
            .lock()
            .execute("DELETE FROM collections WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn add_to_collection(&self, id: &str, wallpaper_ids: &[String]) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let exists: Option<i64> = tx
            .query_row("SELECT 1 FROM collections WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        if exists.is_none() {
            return Err(Error::NotFound(id.to_string()));
        }
        let mut position: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM collection_items WHERE collection_id = ?1",
            [id],
            |row| row.get(0),
        )?;
        for wallpaper in wallpaper_ids {
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO collection_items (collection_id, wallpaper_id, position) VALUES (?1, ?2, ?3)",
                (id, wallpaper, position),
            )?;
            position += inserted as i64;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove_from_collection(&self, id: &str, wallpaper_ids: &[String]) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for wallpaper in wallpaper_ids {
            tx.execute(
                "DELETE FROM collection_items WHERE collection_id = ?1 AND wallpaper_id = ?2",
                (id, wallpaper),
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

fn validate_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("the collection name cannot be empty".into()));
    }
    Ok(name.chars().take(80).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collections_roundtrip() {
        let db = Database::open_in_memory().unwrap();
        db.insert_wallpaper("w1", &crate::database::wallpapers_test_sample("one"))
            .unwrap();
        db.insert_wallpaper("w2", &crate::database::wallpapers_test_sample("two"))
            .unwrap();
        let c = db.create_collection("  Evening ").unwrap();
        assert_eq!(c.name, "Evening");
        db.add_to_collection(&c.id, &["w2".into(), "w1".into(), "w2".into()])
            .unwrap();
        let list = db.list_collections().unwrap();
        assert_eq!(
            list[0].wallpaper_ids,
            vec!["w2".to_string(), "w1".to_string()]
        );
        db.remove_from_collection(&c.id, &["w2".into()]).unwrap();
        db.delete_wallpaper("w1").unwrap();
        assert!(db.list_collections().unwrap()[0].wallpaper_ids.is_empty());
        db.rename_collection(&c.id, "Night").unwrap();
        db.delete_collection(&c.id).unwrap();
        assert!(db.list_collections().unwrap().is_empty());
    }
}
