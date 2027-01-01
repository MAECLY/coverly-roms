//! What the library knows about the images of every game of a location at
//! once: the origins fills left and the choices the user made. For the
//! screen that lists them all, where a query per game would not do.

use std::collections::HashMap;

use super::art_store::media_of;
use super::{LibraryDb, LibraryDbError};
use crate::profiles::Media;

/// One image Coverly wrote or was given. It speaks about the file of the
/// slot only while that file is this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownArt {
    pub slot: Media,
    /// Lower-case hex; `None` for a choice whose image could not be kept.
    pub sha1: Option<String>,
    /// An art source id, or `upload`.
    pub source: String,
    pub size: Option<(u32, u32)>,
    pub bytes: Option<u64>,
    pub at: i64,
}

impl LibraryDb {
    /// Every image known of the games of location `root_id`, by the game's
    /// path in it, the newest first.
    pub fn known_art(
        &self,
        root_id: &str,
    ) -> Result<HashMap<String, Vec<KnownArt>>, LibraryDbError> {
        // A choice says who picked it, so at the same time it goes first.
        let mut st = self.conn().prepare(
            "SELECT g.rel_path, a.slot, a.sha1, a.source, a.width, a.height, a.bytes,
                    a.written_at AS at, 1 AS rank
             FROM art_origins a JOIN games g ON g.id = a.game_id WHERE g.root_id = ?1
             UNION ALL
             SELECT g.rel_path, a.slot, a.store_sha1, a.source, a.width, a.height, a.bytes,
                    coalesce(a.chosen_at, a.added_at) AS at, 0 AS rank
             FROM art_assets a JOIN games g ON g.id = a.game_id
             WHERE g.root_id = ?1 AND a.chosen = 1
             ORDER BY at DESC, rank",
        )?;
        let rows = st.query_map([root_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                KnownArt {
                    slot: Media::Cover,
                    sha1: r.get(2)?,
                    source: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    size: r.get::<_, Option<u32>>(4)?.zip(r.get::<_, Option<u32>>(5)?),
                    bytes: r
                        .get::<_, Option<i64>>(6)?
                        .and_then(|b| u64::try_from(b).ok()),
                    at: r.get(7)?,
                },
            ))
        })?;
        let mut out: HashMap<String, Vec<KnownArt>> = HashMap::new();
        for row in rows {
            let (rel, slot, known) = row?;
            // A slot this version does not know is skipped.
            if let Some(slot) = media_of(&slot) {
                out.entry(rel).or_default().push(KnownArt { slot, ..known });
            }
        }
        Ok(out)
    }
}
