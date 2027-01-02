//! What goes with each game, for all or one by one (devices spec V48): the
//! panel, the space it would take, and the choice it stores. Nothing here
//! writes on a card or on a disk of the library.

use std::collections::HashSet;

use coverly_core::devices::answers::{answers, forget_answers, whole_space, Answers};
use coverly_core::devices::choice::{
    forget_system, prefer_ra, set_item, set_rule, set_system_goes, set_system_rule, take_all,
    ChoicePart, Picked, Take,
};
use coverly_core::devices::draft::{
    choice, draft_space, on_device, take_draft, Choice, Draft, DraftSpace, GameOn, Which,
};
use coverly_core::devices::space::Space;
use coverly_core::devices::template::{self, Offers};
use coverly_core::devices::view::{outcome, RowsQuery, Shown};
use coverly_core::library::collections::SystemKey;
use coverly_core::library::LibraryDb;
use serde::{Deserialize, Serialize};

use crate::devices::PickFilter;
use crate::error::IpcError;
use crate::state::AppState;

/// The games that a panel is of: the ones that are named, or every one of a
/// filter.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ChoiceOf {
    /// Without a filter.
    pub games: Vec<String>,
    pub filter: Option<PickFilter>,
}

/// The collection that takes a game, to name it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ByCollection {
    /// Empty for Favorites, which each language names.
    pub name: String,
    pub system_key: Option<SystemKey>,
}

/// A game of the library on one device, for its sheet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameOnDevice {
    pub device_id: String,
    pub nickname: String,
    pub by: Option<ByCollection>,
    #[serde(flatten)]
    pub on: GameOn,
}

impl AppState {
    /// The locations that are not connected, and what a query of `id` needs
    /// that is not in the database.
    pub(crate) fn query_for_device(
        &self,
        db: &LibraryDb,
        id: &str,
    ) -> Result<(HashSet<String>, RowsQuery), IpcError> {
        db.device(id)?;
        let (offline, versions) = self.locations_for_devices(db)?;
        let base = RowsQuery {
            versions,
            followed: self.followed(db, id)?,
            ..RowsQuery::default()
        };
        Ok((offline, base))
    }

    /// The games of the panel, with what may go with each one.
    pub fn device_choice(&self, id: &str, of: ChoiceOf) -> Result<Choice, IpcError> {
        let (db, _) = self.require_library_db()?;
        let (offline, base) = self.query_for_device(&db, id)?;
        let Some(PickFilter {
            mut query,
            stamp,
            except,
        }) = of.filter
        else {
            let which = Which::Games(&of.games);
            return Ok(choice(&db, id, &offline, &base, which)?);
        };
        query.versions = base.versions.clone();
        query.followed = base.followed.clone();
        let shown = Shown {
            query: &query,
            stamp: &stamp,
            except: &except,
        };
        Ok(choice(&db, id, &offline, &base, Which::Filter(shown))?)
    }

    /// The space that everything would take with `draft`, which is not
    /// stored.
    pub fn device_draft_space(&self, id: &str, draft: &Draft) -> Result<DraftSpace, IpcError> {
        let (db, _) = self.require_library_db()?;
        let (offline, base) = self.query_for_device(&db, id)?;
        Ok(draft_space(&db, id, &offline, &base, draft)?)
    }

    /// «Añadir a la copia». Nothing is copied.
    pub fn take_device_draft(&self, id: &str, draft: &Draft) -> Result<Picked, IpcError> {
        let (db, _) = self.require_library_db()?;
        let (offline, base) = self.query_for_device(&db, id)?;
        let mut picked = take_draft(&db, id, &base, draft)?;
        outcome(&db, id, &offline, &base, &mut picked)?;
        Ok(picked)
    }

    /// «Qué se lleva»: what `id` says, and the games that say another thing.
    pub fn device_answers(&self, id: &str) -> Result<Answers, IpcError> {
        let (db, _) = self.require_library_db()?;
        Ok(answers(&db, id)?)
    }

    /// Answers one part of the device, or of a game. `None`: as it was
    /// before anybody said anything.
    pub fn set_device_rule(
        &self,
        id: &str,
        game: Option<&str>,
        part: &ChoicePart,
        take: Option<Take>,
    ) -> Result<(), IpcError> {
        let (mut db, _) = self.require_library_db()?;
        Ok(set_rule(&mut db, id, game, part, take)?)
    }

    /// Answers one part of every game of a system. `None`: as the device says.
    pub fn set_device_system_rule(
        &self,
        id: &str,
        system: &str,
        part: &ChoicePart,
        take: Option<Take>,
    ) -> Result<(), IpcError> {
        let (mut db, _) = self.require_library_db()?;
        Ok(set_system_rule(&mut db, id, system, part, take)?)
    }

    /// Whether the games of a system go.
    pub fn set_device_system_goes(
        &self,
        id: &str,
        system: &str,
        goes: bool,
    ) -> Result<(), IpcError> {
        let (mut db, _) = self.require_library_db()?;
        Ok(set_system_goes(&mut db, id, system, goes)?)
    }

    /// A system goes as the device says. Its games keep their answers.
    pub fn forget_device_system(&self, id: &str, system: &str) -> Result<(), IpcError> {
        let (db, _) = self.require_library_db()?;
        Ok(forget_system(&db, id, system)?)
    }

    /// One game on every device, in the order they were added.
    pub fn game_on_devices(&self, game: &str) -> Result<Vec<GameOnDevice>, IpcError> {
        let (db, _) = self.require_library_db()?;
        let mut all = Vec::new();
        for d in db.devices()? {
            let (offline, base) = self.query_for_device(&db, &d.id)?;
            let on = on_device(&db, &d.id, &offline, &base, game)?;
            let by = (base.followed.collections().iter())
                .find(|c| Some(&c.id) == on.collection.as_ref())
                .map(|c| ByCollection {
                    name: c.name.clone(),
                    system_key: c.system_key,
                });
            all.push(GameOnDevice {
                device_id: d.id,
                nickname: d.nickname,
                by,
                on,
            });
        }
        Ok(all)
    }

    /// Answers one update or DLC of a game. `None`: as its part says.
    pub fn set_device_item(
        &self,
        id: &str,
        game: &str,
        item: &str,
        take: Option<bool>,
    ) -> Result<(), IpcError> {
        let (mut db, _) = self.require_library_db()?;
        Ok(set_item(&mut db, id, game, item, take)?)
    }

    /// A game goes as the device says.
    pub fn forget_device_answers(&self, id: &str, game: &str) -> Result<(), IpcError> {
        let (db, _) = self.require_library_db()?;
        Ok(forget_answers(&db, id, game)?)
    }

    /// The templates, and what each one would do to `id`.
    pub fn device_templates(&self, id: &str) -> Result<Offers, IpcError> {
        let (db, _) = self.require_library_db()?;
        Ok(template::offers(&db, id)?)
    }

    /// Copies what a template says to `id`. Which games go does not change.
    pub fn apply_device_template(
        &self,
        id: &str,
        template: &str,
        drop_exceptions: bool,
    ) -> Result<(), IpcError> {
        let (db, _) = self.require_library_db()?;
        template::apply(&db, id, template, drop_exceptions)?;
        Ok(())
    }

    /// Keeps what `id` says now with a name.
    pub fn save_device_template(&self, id: &str, name: &str) -> Result<(), IpcError> {
        let (db, _) = self.require_library_db()?;
        template::save(&db, id, name)?;
        Ok(())
    }

    pub fn delete_device_template(&self, template: &str) -> Result<(), IpcError> {
        let (db, _) = self.require_library_db()?;
        template::delete(&db, template)?;
        Ok(())
    }

    /// The space of everything, with the whole library.
    pub fn whole_library_space(&self, id: &str) -> Result<Space, IpcError> {
        let (db, _) = self.require_library_db()?;
        let (offline, base) = self.query_for_device(&db, id)?;
        Ok(whole_space(&db, id, &offline, &base)?)
    }

    /// The whole library goes, or only what is chosen.
    pub fn take_whole_library(&self, id: &str, on: bool) -> Result<(), IpcError> {
        let (mut db, _) = self.require_library_db()?;
        Ok(take_all(&mut db, id, on)?)
    }

    /// Of several versions of a game, the one compatible with
    /// RetroAchievements goes.
    pub fn prefer_device_ra(&self, id: &str, on: bool) -> Result<(), IpcError> {
        let (mut db, _) = self.require_library_db()?;
        Ok(prefer_ra(&mut db, id, on)?)
    }
}
