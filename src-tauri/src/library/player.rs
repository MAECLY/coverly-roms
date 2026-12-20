//! Player state, variant labels and play import in the app (tanda C spec
//! §7.1, §7.2). The person's value of a field wins and is «Editado por
//! ti»; a game on a drive that is not connected shows its state but takes
//! no change (C13). A play import is previewed first, kept ten minutes
//! under a token, then applied with undo; nothing is ever written to the
//! files it reads.

use std::collections::HashMap;
use std::path::Path;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use coverly_core::library::collections::exchange::MatchMethod;
use coverly_core::library::collections::CollectionError;
use coverly_core::library::play::import::{read_play_import, PlayImportKind, PlayRecord};
use coverly_core::library::play::{
    resolve_play, PlayError, PlayField, PlayRow, PlaySource, PlayValue,
};
use coverly_core::library::variants::{Variant, VariantSource};
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use serde::Serialize;
use serde_json::Value;

use crate::error::IpcError;
use crate::library::collections::esde_profile;
use crate::state::{now_unix, AppState};

/// How long a play-import preview is kept (as 3.3's K21).
pub const PLAY_IMPORT_TTL: Duration = Duration::from_secs(10 * 60);
/// Most previews kept at once; the oldest goes first.
const MAX_PLAY_PREVIEWS: usize = 4;
/// The widest UTC offset a person can name, in minutes (±14 h).
pub const MAX_UTC_OFFSET_MINUTES: i32 = 840;

/// Another source's value of a field (the sheet's «Otros valores»).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlayOtherView {
    pub source: PlaySource,
    pub value: Value,
}

/// One field of the player section.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlayerFieldView {
    pub field: PlayField,
    /// `null` when nothing says anything, or the person emptied it.
    pub value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<PlaySource>,
    pub others: Vec<PlayOtherView>,
}

/// A game's player state.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlayerView {
    pub fields: Vec<PlayerFieldView>,
    /// `false` when the game's drive is not connected.
    pub editable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offline_volume: Option<String>,
}

/// Another source's variant list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VariantOtherView {
    pub source: VariantSource,
    pub variants: Vec<Variant>,
}

/// A game's variant labels and where they come from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VariantsView {
    pub variants: Vec<Variant>,
    pub source: VariantSource,
    pub others: Vec<VariantOtherView>,
}

/// One line of a play-import preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlayItemView {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<MatchMethod>,
    pub ticked: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub offline: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_played: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_rank: Option<u32>,
}

/// A play-import preview, kept ten minutes under `token`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlayPreviewView {
    pub token: String,
    pub items: Vec<PlayItemView>,
    /// Entries the files held that could not be read.
    pub skipped: usize,
    /// Matched games whose drive is not connected (skipped on apply).
    pub offline: usize,
    /// The file's times are local times read with the given offset.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub local_time_note: bool,
}

/// What an apply wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlayApplyView {
    pub applied: usize,
    pub offline_skipped: usize,
    pub undo: i64,
}

/// A kept preview: the kind and each matched game's record.
#[derive(Clone, Debug)]
pub struct StoredPlayImport {
    kind: PlayImportKind,
    /// `(game, record, ticked)`.
    items: Vec<(String, PlayRecord, bool)>,
}

/// The play-import previews kept in memory.
#[derive(Debug, Default)]
pub struct PlayPreviews {
    kept: HashMap<String, (Instant, StoredPlayImport)>,
    next: u64,
}

impl PlayPreviews {
    fn keep(&mut self, now: Instant, stored: StoredPlayImport) -> String {
        self.kept
            .retain(|_, (at, _)| now.duration_since(*at) < PLAY_IMPORT_TTL);
        while self.kept.len() >= MAX_PLAY_PREVIEWS {
            let oldest = self
                .kept
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => self.kept.remove(&k),
                None => break,
            };
        }
        self.next += 1;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let token = format!("play-{}-{nanos:08x}", self.next);
        self.kept.insert(token.clone(), (now, stored));
        token
    }

    fn take(&mut self, token: &str, now: Instant) -> Option<(Instant, StoredPlayImport)> {
        let (at, stored) = self.kept.remove(token)?;
        (now.duration_since(at) < PLAY_IMPORT_TTL).then_some((at, stored))
    }

    fn put_back(&mut self, token: String, at: Instant, stored: StoredPlayImport) {
        self.kept.insert(token, (at, stored));
    }

    /// Ages every kept preview by `by` (tests).
    pub fn age(&mut self, by: Duration) {
        for (at, _) in self.kept.values_mut() {
            *at = at.checked_sub(by).unwrap_or(*at);
        }
    }
}

fn json_of(v: &PlayValue) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// The player view of one game's stored rows.
pub fn player_fields(rows: &[PlayRow]) -> Vec<PlayerFieldView> {
    let resolved = resolve_play(rows);
    PlayField::ALL
        .into_iter()
        .map(|field| {
            let user = rows
                .iter()
                .find(|r| r.field == field && r.source == PlaySource::User);
            let (value, source) = match field {
                PlayField::Status => (
                    Value::from(resolved.status.as_str()),
                    resolved.status_source,
                ),
                PlayField::Rating => match resolved.rating {
                    Some((v, s)) => (Value::from(v), Some(s)),
                    None => (Value::Null, None),
                },
                PlayField::Notes => match &resolved.notes {
                    Some((v, s)) => (Value::from(v.clone()), Some(*s)),
                    None => (Value::Null, None),
                },
                PlayField::PlayTime => match resolved.play_time {
                    Some((v, s)) => (Value::from(v), Some(s)),
                    None => (Value::Null, None),
                },
                PlayField::LastPlayed => match resolved.last_played {
                    Some((v, s)) => (Value::from(v), Some(s)),
                    None => (Value::Null, None),
                },
                PlayField::PlayCount => match resolved.play_count {
                    Some((v, s)) => (Value::from(v), Some(s)),
                    None => (Value::Null, None),
                },
            };
            // «Empty by choice» is the person's.
            let source = if user.is_some() {
                Some(PlaySource::User)
            } else {
                source
            };
            let others = rows
                .iter()
                .filter(|r| r.field == field && Some(r.source) != source)
                .filter_map(|r| {
                    r.value.as_ref().map(|v| PlayOtherView {
                        source: r.source,
                        value: json_of(v),
                    })
                })
                .collect();
            PlayerFieldView {
                field,
                value,
                source,
                others,
            }
        })
        .collect()
}

fn variants_view(db: &LibraryDb, game: &str) -> Result<VariantsView, IpcError> {
    let (variants, source, rows) = db.game_variants(game)?;
    Ok(VariantsView {
        variants,
        source,
        others: rows
            .into_iter()
            .filter(|(s, _)| *s != source)
            .map(|(source, variants)| VariantOtherView { source, variants })
            .collect(),
    })
}

/// The player, variant and play-import side of [`AppState`].
impl AppState {
    fn player_view(&self, db: &LibraryDb, game: &str) -> Result<PlayerView, IpcError> {
        let rows = db.play_rows(game)?;
        let (editable, offline_volume) =
            match db.check_games_online(&[game.to_string()], &*self.resolver()) {
                Ok(()) => (true, None),
                Err(CollectionError::LocationOffline(label)) => (false, Some(label)),
                Err(e) => return Err(e.into()),
            };
        Ok(PlayerView {
            fields: player_fields(&rows),
            editable,
            offline_volume,
        })
    }

    /// A game's player state with each field's source.
    pub fn game_player(&self, game: &str) -> Result<PlayerView, IpcError> {
        let db = self.collections_db()?;
        db.require_game(game)?;
        self.player_view(&db, game)
    }

    /// `set` writes the person's value; `clear` empties the field by
    /// choice; `revert` drops the person's value so the imported one
    /// shows again.
    pub fn set_player_field(
        &self,
        game: &str,
        field: &str,
        value: Option<&Value>,
        mode: &str,
    ) -> Result<PlayerView, IpcError> {
        let field = PlayField::parse(field).ok_or(IpcError::BadPlayValue)?;
        let mut db = self.collections_db()?;
        let r = self.resolver();
        match mode {
            "set" => {
                let v = value
                    .and_then(|v| PlayValue::from_json(field, v))
                    .ok_or(IpcError::BadPlayValue)?;
                db.set_user_play(game, field, Some(v), &*r, now_unix())?;
            }
            "clear" => db.set_user_play(game, field, None, &*r, now_unix())?,
            "revert" => db.revert_user_play(game, field, &*r)?,
            other => return Err(IpcError::BadRequest(format!("unknown mode {other}"))),
        }
        self.player_view(&db, game)
    }

    /// The person's variant list (`None` = back to the sources).
    pub fn set_game_variants(
        &self,
        game: &str,
        variants: Option<&[String]>,
    ) -> Result<VariantsView, IpcError> {
        let mut db = self.collections_db()?;
        db.require_game(game)?;
        let r = self.resolver();
        match variants {
            Some(keys) => {
                let mut list = keys
                    .iter()
                    .map(|k| Variant::parse(k).ok_or(IpcError::BadVariant))
                    .collect::<Result<Vec<_>, _>>()?;
                list.sort();
                list.dedup();
                db.set_user_variants(game, &list, &*r, now_unix())?;
            }
            None => db.revert_user_variants(game, &*r)?,
        }
        variants_view(&db, game)
    }

    /// A game's variant labels with their source.
    pub fn game_variants(&self, game: &str) -> Result<VariantsView, IpcError> {
        let db = self.collections_db()?;
        db.require_game(game)?;
        variants_view(&db, game)
    }

    /// Reads and matches play data; nothing is written (C9, C10).
    pub fn preview_play_import(
        &self,
        kind: &str,
        path: &str,
        utc_offset_minutes: i32,
    ) -> Result<PlayPreviewView, IpcError> {
        let kind = PlayImportKind::parse(kind)
            .ok_or_else(|| IpcError::BadRequest(format!("unknown kind {kind}")))?;
        if !(-MAX_UTC_OFFSET_MINUTES..=MAX_UTC_OFFSET_MINUTES).contains(&utc_offset_minutes) {
            return Err(IpcError::BadPlayValue);
        }
        let db = self.collections_db()?;
        let systems = SystemDb::builtin();
        let (records, skipped) = read_play_import(
            Path::new(path),
            kind,
            &systems,
            &esde_profile(),
            utc_offset_minutes * 60,
        )?;
        let roots = db.roots(&*self.resolver())?;
        let items = db.preview_play_import(&records, &roots, &systems, now_unix())?;
        let offline = items
            .iter()
            .filter(|i| i.game_id.is_some() && i.offline)
            .count();
        let views: Vec<PlayItemView> = items
            .iter()
            .map(|i| PlayItemView {
                label: i.record.label.clone(),
                path: i.record.path.clone(),
                game_id: i.game_id.clone(),
                title: i.title.clone(),
                method: i.method,
                ticked: i.ticked,
                offline: i.offline,
                play_time: i.record.play_time,
                last_played: i.record.last_played,
                play_count: i.record.play_count,
                history_rank: i.record.history_rank,
            })
            .collect();
        let stored = StoredPlayImport {
            kind,
            items: items
                .into_iter()
                .filter_map(|i| i.game_id.map(|g| (g, i.record, i.ticked)))
                .collect(),
        };
        let token = self
            .play_previews()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keep(Instant::now(), stored);
        Ok(PlayPreviewView {
            token,
            items: views,
            skipped,
            offline,
            local_time_note: kind != PlayImportKind::RetroarchHistory,
        })
    }

    /// Applies a preview: ticked matches minus `exclude`, plus name
    /// matches ticked by hand in `include` (C10, C11).
    pub fn apply_play_import(
        &self,
        token: &str,
        exclude: &[String],
        include: &[String],
    ) -> Result<PlayApplyView, IpcError> {
        let (at, stored) = self
            .play_previews()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(token, Instant::now())
            .ok_or(IpcError::ImportExpired)?;
        let chosen: Vec<(String, PlayRecord)> = stored
            .items
            .iter()
            .filter(|(g, _, ticked)| (*ticked || include.contains(g)) && !exclude.contains(g))
            .map(|(g, r, _)| (g.clone(), r.clone()))
            .collect();
        let result = self.collections_db().and_then(|mut db| {
            db.apply_play_import(stored.kind, &chosen, &*self.resolver(), now_unix())
                .map_err(IpcError::from)
        });
        match result {
            Ok((applied, offline_skipped, undo)) => Ok(PlayApplyView {
                applied,
                offline_skipped,
                undo,
            }),
            Err(e) => {
                self.play_previews()
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .put_back(token.to_string(), at, stored);
                Err(e)
            }
        }
    }

    pub fn undo_play_import(&self, undo: i64) -> Result<(), IpcError> {
        let mut db = self.collections_db()?;
        db.undo_play_import(undo).map_err(|e| match e {
            PlayError::UndoExpired => IpcError::UndoExpired,
            other => other.into(),
        })
    }
}
