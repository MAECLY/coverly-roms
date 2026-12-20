//! Free tags (tanda C spec §7.1): the tag list and the changes the sheet,
//! the selection bar and the tag manager make. Every change returns the
//! whole list and an undo id (`0` when nothing changed, for example
//! creating a tag that exists).

use coverly_core::library::tags::Tag;
use coverly_core::library::LibraryDb;
use serde::Serialize;

use crate::error::IpcError;
use crate::state::{now_unix, AppState};

/// One tag as the webview reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TagView {
    pub id: String,
    pub name: String,
}

impl TagView {
    pub fn of(t: &Tag) -> TagView {
        TagView {
            id: t.id.clone(),
            name: t.name.clone(),
        }
    }
}

/// A tag change and the id that undoes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TagChange {
    pub tags: Vec<TagView>,
    /// `0` when nothing changed.
    pub undo: i64,
}

fn tag_views(db: &LibraryDb) -> Result<Vec<TagView>, IpcError> {
    Ok(db.tags()?.iter().map(TagView::of).collect())
}

/// The tag side of [`AppState`].
impl AppState {
    fn tag_change(&self, db: &LibraryDb, undo: i64) -> Result<TagChange, IpcError> {
        Ok(TagChange {
            tags: tag_views(db)?,
            undo,
        })
    }

    /// Every tag, by name.
    pub fn library_tags(&self) -> Result<Vec<TagView>, IpcError> {
        tag_views(&self.collections_db()?)
    }

    pub fn create_tag(&self, name: &str) -> Result<TagChange, IpcError> {
        let mut db = self.collections_db()?;
        let (_, undo) = db.create_tag(name, now_unix())?;
        self.tag_change(&db, undo)
    }

    pub fn rename_tag(&self, id: &str, name: &str) -> Result<TagChange, IpcError> {
        let mut db = self.collections_db()?;
        let undo = db.rename_tag(id, name, now_unix())?;
        self.tag_change(&db, undo)
    }

    pub fn delete_tag(&self, id: &str) -> Result<TagChange, IpcError> {
        let mut db = self.collections_db()?;
        let undo = db.delete_tag(id, now_unix())?;
        self.tag_change(&db, undo)
    }

    /// Adds tags by name (creating new ones) and removes tags by id on
    /// every game, as one undoable change; a game on a drive that is not
    /// connected refuses the whole change (C13).
    pub fn tag_games(
        &self,
        games: &[String],
        add: &[String],
        remove: &[String],
    ) -> Result<TagChange, IpcError> {
        let mut db = self.collections_db()?;
        let (_, undo) = db.tag_games(games, add, remove, &*self.resolver(), now_unix())?;
        self.tag_change(&db, undo)
    }

    pub fn undo_tag_change(&self, undo: i64) -> Result<Vec<TagView>, IpcError> {
        let mut db = self.collections_db()?;
        db.undo_tag(undo)?;
        tag_views(&db)
    }
}
