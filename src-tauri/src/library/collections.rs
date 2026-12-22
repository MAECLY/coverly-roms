//! Collections and the Vitrina's shelves (tanda 3.3 spec §7.1): the views
//! and commands the webview calls. Membership is by stable game id; the
//! webview counts and evaluates smart rules over its own entries, so the
//! views carry no counts. A change to a game whose drive is not connected
//! is refused with `location-offline`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use coverly_core::library::collections::evaluate::evaluate_all;
use coverly_core::library::collections::exchange::{
    export_files, export_paths, read_import, ExportFormat, ExportGame, ExportReport, ExportTarget,
    ImportFormat, ImportedList, MatchMethod, MatchedItem,
};
use coverly_core::library::collections::{
    Collection, CollectionKind, CollectionPatch, CollectionSort, GameFacts, NewCollection, Rule,
    ShelfRow, SystemKey,
};
use coverly_core::library::LibraryDb;
use coverly_core::metadata::ResolvePrefs;
use coverly_core::profiles::Profile;
use coverly_core::systems::SystemDb;
use serde::{Deserialize, Serialize};

use crate::error::IpcError;
use crate::state::{now_unix, AppState};

/// How long an import preview is kept (K21).
pub const IMPORT_TTL: Duration = Duration::from_secs(10 * 60);
/// Most previews kept at once; the oldest goes first.
const MAX_PREVIEWS: usize = 8;

/// One collection as the webview reads it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CollectionView {
    pub id: String,
    pub kind: CollectionKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_key: Option<SystemKey>,
    /// `''` for the system ones (the webview names them).
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_game_id: Option<String>,
    pub sort: CollectionSort,
    /// A smart collection's rule; absent when a newer Coverly wrote it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rule_unreadable: bool,
    pub pinned: bool,
    pub position: i64,
    /// Manual and system collections, in order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<String>>,
}

impl CollectionView {
    pub fn of(c: &Collection) -> CollectionView {
        let rule = c
            .rule_json
            .as_deref()
            .and_then(|r| Rule::parse(r).ok())
            .map(|r| r.to_value());
        CollectionView {
            id: c.id.clone(),
            kind: c.kind,
            system_key: c.system_key,
            name: c.name.clone(),
            icon: c.icon.clone(),
            color: c.color.clone(),
            cover_game_id: c.cover_game_id.clone(),
            sort: c.sort,
            rule_unreadable: c.kind == CollectionKind::Smart && rule.is_none(),
            rule,
            pinned: c.pinned,
            position: c.position,
            members: c.has_members().then(|| c.members.clone()),
        }
    }
}

/// One shelf of the Vitrina.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShelfView {
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection_id: Option<String>,
    pub sort: CollectionSort,
    pub position: i64,
}

/// The collections and shelves of the library.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CollectionsView {
    pub collections: Vec<CollectionView>,
    pub shelves: Vec<ShelfView>,
}

/// A change and the id that undoes it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CollectionChange {
    pub view: CollectionsView,
    /// `0` when nothing changed.
    pub undo: i64,
}

/// A shelf as the webview sends it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ShelfInput {
    pub key: String,
    #[serde(default)]
    pub collection_id: Option<String>,
    pub sort: CollectionSort,
}

/// A collection change as the webview sends it.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct CollectionPatchIn {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "some")]
    pub icon: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub color: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub cover_game_id: Option<Option<String>>,
    #[serde(default)]
    pub rule: Option<serde_json::Value>,
    #[serde(default)]
    pub sort: Option<CollectionSort>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

/// `null` → `Some(None)`, absent → `None`.
fn some<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// One game's facts as the rule editor reads them.
pub type GameFactsView = BTreeMap<String, GameFacts>;

/// What an export wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExportReportView {
    pub files: Vec<String>,
    pub games: usize,
    pub skipped_offline: usize,
    pub skipped_no_folder: usize,
    pub skipped_bad_path: usize,
    /// Files written as `name (n).ext` because `name.ext` was there.
    pub renamed: usize,
}

impl From<ExportReport> for ExportReportView {
    fn from(r: ExportReport) -> Self {
        ExportReportView {
            files: r.files.iter().map(|p| p.display().to_string()).collect(),
            games: r.games,
            skipped_offline: r.skipped_offline,
            skipped_no_folder: r.skipped_no_folder,
            skipped_bad_path: r.skipped_bad_path,
            renamed: r.renamed,
        }
    }
}

/// Export options.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ExportOptions {
    #[serde(default)]
    pub rom_path: Option<String>,
    /// Replace files that are there (the user confirmed, Miguel Q3);
    /// otherwise the export takes a free `name (n).ext`.
    #[serde(default)]
    pub overwrite: bool,
}

/// One item of an import preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportItemView {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<MatchMethod>,
    pub ticked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl ImportItemView {
    fn of(m: &MatchedItem) -> ImportItemView {
        ImportItemView {
            label: m.item.label.clone(),
            path: m.item.path.clone(),
            game_id: m.game_id.clone(),
            method: m.method,
            ticked: m.ticked,
            title: m.title.clone(),
        }
    }
}

/// One list of an import preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportListView {
    /// As the file names it (`''` for favourites).
    pub name: String,
    /// The name a new collection takes (` (2)` when the name is taken);
    /// absent for favourites.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_key: Option<SystemKey>,
    pub smart: bool,
    pub items: Vec<ImportItemView>,
    pub skipped: usize,
}

/// An import preview, kept ten minutes under `token`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportPreviewView {
    pub token: String,
    pub collections: Vec<ImportListView>,
    pub skipped: usize,
}

/// Where one previewed list goes.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ImportTarget {
    pub index: usize,
    /// An existing manual (or system) collection to add to.
    #[serde(default)]
    pub into: Option<String>,
    /// Game ids the user unticked (name-only matches arrive here unless
    /// ticked).
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// A kept preview.
#[derive(Clone, Debug)]
pub struct StoredImport {
    lists: Vec<ImportedList>,
    matched: Vec<Vec<MatchedItem>>,
}

/// The previews kept in memory.
#[derive(Debug, Default)]
pub struct ImportPreviews {
    kept: HashMap<String, (Instant, StoredImport)>,
    next: u64,
}

impl ImportPreviews {
    fn keep(&mut self, now: Instant, stored: StoredImport) -> String {
        self.kept
            .retain(|_, (at, _)| now.duration_since(*at) < IMPORT_TTL);
        while self.kept.len() >= MAX_PREVIEWS {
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
        let token = format!("import-{}-{nanos:08x}", self.next);
        self.kept.insert(token.clone(), (now, stored));
        token
    }

    /// Takes a fresh preview out (so two applies never run it twice) with
    /// when it was made, for [`ImportPreviews::put_back`].
    fn take(&mut self, token: &str, now: Instant) -> Option<(Instant, StoredImport)> {
        let (at, stored) = self.kept.remove(token)?;
        (now.duration_since(at) < IMPORT_TTL).then_some((at, stored))
    }

    /// Returns a preview an apply could not write, so the person can try
    /// again (after connecting the drive) without picking the file again.
    fn put_back(&mut self, token: String, at: Instant, stored: StoredImport) {
        self.kept.insert(token, (at, stored));
    }

    /// Ages every kept preview by `by` (tests).
    pub fn age(&mut self, by: Duration) {
        for (at, _) in self.kept.values_mut() {
            *at = at.checked_sub(by).unwrap_or(*at);
        }
    }
}

fn shelf_view(r: ShelfRow) -> ShelfView {
    ShelfView {
        key: r.key,
        collection_id: r.collection_id,
        sort: r.sort,
        position: r.position,
    }
}

/// The collections and shelves now.
pub fn collections_view(db: &LibraryDb) -> Result<CollectionsView, IpcError> {
    Ok(CollectionsView {
        collections: db.collections()?.iter().map(CollectionView::of).collect(),
        shelves: db.shelves()?.into_iter().map(shelf_view).collect(),
    })
}

fn rule_text(rule: Option<&serde_json::Value>) -> Result<Option<String>, IpcError> {
    rule.map(|r| {
        Rule::from_value(r)
            .map(|r| r.to_json())
            .map_err(|e| IpcError::BadRule(e.to_string()))
    })
    .transpose()
}

pub(crate) fn esde_profile() -> Profile {
    coverly_core::profiles::builtin_profiles()
        .into_iter()
        .find(|p| p.id == "esde")
        .expect("esde is built in")
}

/// The collection side of [`AppState`].
impl AppState {
    pub(crate) fn collections_db(&self) -> Result<LibraryDb, IpcError> {
        let db = self.open_library_db()?.ok_or(IpcError::NoLibrary)?;
        db.library()?.ok_or(IpcError::NoLibrary)?;
        Ok(db)
    }

    fn changed(&self, db: &LibraryDb, undo: i64) -> Result<CollectionChange, IpcError> {
        Ok(CollectionChange {
            view: collections_view(db)?,
            undo,
        })
    }

    /// Every collection and shelf.
    pub fn library_collections(&self) -> Result<CollectionsView, IpcError> {
        let mut db = self.collections_db()?;
        // «Seguir jugando» on a Vitrina set up before tanda C, once (C18).
        db.ensure_continue_shelf(now_unix())?;
        collections_view(&db)
    }

    /// The facts the rule editor, the filters and the Vitrina read
    /// (genres, year, players, languages; tags, variants, player state), by
    /// game id.
    pub fn library_game_facts(&self) -> Result<GameFactsView, IpcError> {
        Ok(self
            .collections_db()?
            .game_facts(&ResolvePrefs::default())?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_collection(
        &self,
        name: &str,
        kind: &str,
        rule: Option<&serde_json::Value>,
        icon: Option<String>,
        color: Option<String>,
        games: Vec<String>,
    ) -> Result<CollectionChange, IpcError> {
        let kind = match kind {
            "manual" => CollectionKind::Manual,
            "smart" => CollectionKind::Smart,
            other => return Err(IpcError::BadRequest(format!("unknown kind {other}"))),
        };
        let mut db = self.collections_db()?;
        db.check_games_online(&games, &*self.resolver())?;
        let (_, undo) = db.create_collection(
            NewCollection {
                name: name.to_string(),
                kind: Some(kind),
                rule_json: rule_text(rule)?,
                icon,
                color,
                games,
            },
            now_unix(),
        )?;
        self.changed(&db, undo)
    }

    pub fn update_collection(
        &self,
        id: &str,
        patch: CollectionPatchIn,
    ) -> Result<CollectionChange, IpcError> {
        let mut db = self.collections_db()?;
        let (_, undo) = db.update_collection(
            id,
            CollectionPatch {
                name: patch.name,
                icon: patch.icon,
                color: patch.color,
                cover_game_id: patch.cover_game_id,
                rule_json: rule_text(patch.rule.as_ref())?,
                sort: patch.sort,
                pinned: patch.pinned,
            },
            now_unix(),
        )?;
        self.changed(&db, undo)
    }

    pub fn delete_collection(&self, id: &str) -> Result<CollectionChange, IpcError> {
        let mut db = self.collections_db()?;
        let undo = db.delete_collection(id, now_unix())?;
        self.changed(&db, undo)
    }

    /// Adds and removes members; a game on a disconnected drive is
    /// refused (K8). Both lists in one call give one undo per side; the
    /// returned one undoes the last.
    pub fn set_collection_members(
        &self,
        id: &str,
        add: &[String],
        remove: &[String],
    ) -> Result<CollectionChange, IpcError> {
        let mut db = self.collections_db()?;
        let all: Vec<String> = add.iter().chain(remove).cloned().collect();
        db.check_games_online(&all, &*self.resolver())?;
        let now = now_unix();
        let mut undo = 0;
        if !add.is_empty() {
            undo = db.add_members(id, add, now)?;
        }
        if !remove.is_empty() {
            undo = db.remove_members(id, remove, now)?;
        }
        self.changed(&db, undo)
    }

    pub fn order_collection(
        &self,
        id: &str,
        games: &[String],
    ) -> Result<CollectionChange, IpcError> {
        let mut db = self.collections_db()?;
        let undo = db.order_members(id, games, now_unix())?;
        self.changed(&db, undo)
    }

    pub fn order_collections(&self, ids: &[String]) -> Result<CollectionChange, IpcError> {
        let mut db = self.collections_db()?;
        let undo = db.reorder_collections(ids, now_unix())?;
        self.changed(&db, undo)
    }

    pub fn convert_collection(
        &self,
        id: &str,
        games: &[String],
    ) -> Result<CollectionChange, IpcError> {
        let mut db = self.collections_db()?;
        let undo = db.convert_to_manual(id, games, now_unix())?;
        self.changed(&db, undo)
    }

    pub fn set_showcase_shelves(
        &self,
        shelves: Vec<ShelfInput>,
    ) -> Result<CollectionChange, IpcError> {
        let mut db = self.collections_db()?;
        let rows: Vec<ShelfRow> = shelves
            .into_iter()
            .enumerate()
            .map(|(i, s)| ShelfRow {
                key: s.key,
                collection_id: s.collection_id,
                sort: s.sort,
                position: i as i64,
            })
            .collect();
        let undo = db.set_shelves(&rows, now_unix())?;
        self.changed(&db, undo)
    }

    pub fn undo_collection_change(&self, undo: i64) -> Result<CollectionsView, IpcError> {
        let mut db = self.collections_db()?;
        db.undo_collection(undo)?;
        collections_view(&db)
    }

    /// How many collections hold games of location `id` (the removal
    /// note, Q-K4).
    pub fn location_collection_count(&self, id: &str) -> Result<usize, IpcError> {
        match self.open_library_db()? {
            Some(db) => Ok(db.location_collection_count(id)?),
            None => Ok(0),
        }
    }

    /// Every location's paths, now and last seen: an export never writes
    /// into one.
    pub(crate) fn location_paths(&self, db: &LibraryDb) -> Result<Vec<PathBuf>, IpcError> {
        let mut out = Vec::new();
        for r in db.roots(&*self.resolver())? {
            if let Some(p) = r.path {
                out.push(p);
            }
            out.push(r.last_path);
        }
        Ok(out)
    }

    pub fn export_collections(
        &self,
        ids: &[String],
        format: &str,
        dest: &str,
        options: ExportOptions,
    ) -> Result<ExportReportView, IpcError> {
        let report = self.with_export(ids, format, dest, &options, export_files)?;
        Ok(report.into())
    }

    /// The files an export would replace (Miguel Q3): the app asks before
    /// replacing them. Nothing is written.
    pub fn export_conflicts(
        &self,
        ids: &[String],
        format: &str,
        dest: &str,
        options: ExportOptions,
    ) -> Result<Vec<String>, IpcError> {
        let paths = self.with_export(ids, format, dest, &options, export_paths)?;
        Ok(paths
            .into_iter()
            .filter(|p| p.exists())
            .map(|p| p.display().to_string())
            .collect())
    }

    /// Gathers what an export of `ids` needs and hands it to `f`.
    fn with_export<R>(
        &self,
        ids: &[String],
        format: &str,
        dest: &str,
        options: &ExportOptions,
        f: impl FnOnce(
            &[(Collection, String, Vec<ExportGame>)],
            &ExportTarget<'_>,
        ) -> Result<R, coverly_core::library::collections::CollectionError>,
    ) -> Result<R, IpcError> {
        let format = ExportFormat::parse(format)
            .ok_or_else(|| IpcError::BadRequest(format!("unknown format {format}")))?;
        if ids.is_empty() {
            return Err(IpcError::BadRequest("no collection to export".into()));
        }
        let db = self.collections_db()?;
        let library = db.library()?.ok_or(IpcError::NoLibrary)?;
        let colls: Vec<Collection> = ids
            .iter()
            .map(|id| db.collection(id))
            .collect::<Result<_, _>>()?;
        let roots = db.roots(&*self.resolver())?;
        let systems = SystemDb::builtin();
        let layout = self.library_layout(&library)?;
        let members = evaluate_all(
            &db,
            &colls,
            &roots,
            &layout,
            &systems,
            &ResolvePrefs::default(),
            // Hidden is a view filter, not a membership change: an export
            // (the JSON one is the backup) keeps hidden members.
            true,
        )?;
        let locale = self.catalog_locale(&self.settings());
        let mut items = Vec::new();
        for c in &colls {
            let ids = members
                .get(&c.id)
                .map(|m| m.members.clone())
                .unwrap_or_default();
            let games = db.export_games(&ids, &roots, &systems)?;
            items.push((c.clone(), display_name(c, locale), games));
        }
        let settings = self.settings();
        let overrides = settings
            .organize
            .folder_names
            .get("esde")
            .cloned()
            .unwrap_or_default();
        let esde = esde_profile();
        let locations = self.location_paths(&db)?;
        let forbidden = self.forbidden_dirs();
        let tag_names = db.tag_name_map()?;
        let dest = std::path::absolute(Path::new(dest)).map_err(|e| IpcError::Io(e.to_string()))?;
        let out = f(
            &items,
            &ExportTarget {
                format,
                dest: &dest,
                rom_path: options.rom_path.as_deref().filter(|p| !p.trim().is_empty()),
                library: (&library.id, &library.name),
                tag_names: &tag_names,
                esde_overrides: &overrides,
                esde: &esde,
                systems: &systems,
                forbidden: &forbidden,
                locations: &locations,
                now: now_unix(),
                overwrite: options.overwrite,
            },
        )?;
        Ok(out)
    }

    /// Reads and matches an import file; nothing is written (K21).
    pub fn preview_collection_import(
        &self,
        path: &str,
        format: &str,
    ) -> Result<ImportPreviewView, IpcError> {
        let format = ImportFormat::parse(format)
            .ok_or_else(|| IpcError::BadRequest(format!("unknown format {format}")))?;
        let db = self.collections_db()?;
        let systems = SystemDb::builtin();
        let lists = read_import(Path::new(path), format, &systems, &esde_profile())?;
        let roots = db.roots(&*self.resolver())?;
        let mut matched = Vec::with_capacity(lists.len());
        let mut views = Vec::with_capacity(lists.len());
        let mut taken: Vec<String> = Vec::new();
        for list in &lists {
            let m = db.match_items(&list.items, &roots, &systems)?;
            let final_name = match list.system_key {
                Some(_) => None,
                None => {
                    let mut name = db.free_name(&list.name)?;
                    let mut n = 2;
                    while taken
                        .iter()
                        .any(|t| t.to_lowercase() == name.to_lowercase())
                    {
                        name = format!("{} ({n})", list.name);
                        n += 1;
                    }
                    taken.push(name.clone());
                    Some(name)
                }
            };
            views.push(ImportListView {
                name: list.name.clone(),
                final_name,
                system_key: list.system_key,
                smart: list.kind == CollectionKind::Smart && list.rule_json.is_some(),
                items: m.iter().map(ImportItemView::of).collect(),
                skipped: list.skipped,
            });
            matched.push(m);
        }
        let skipped = lists.iter().map(|l| l.skipped).sum();
        let token = self
            .import_previews()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keep(Instant::now(), StoredImport { lists, matched });
        Ok(ImportPreviewView {
            token,
            collections: views,
            skipped,
        })
    }

    /// Applies a preview: new collections, Favorites, or an existing
    /// collection; never removes members, never touches files.
    pub fn apply_collection_import(
        &self,
        token: &str,
        targets: &[ImportTarget],
    ) -> Result<CollectionChange, IpcError> {
        let (at, stored) = self
            .import_previews()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(token, Instant::now())
            .ok_or(IpcError::ImportExpired)?;
        let result = self.apply_import(&stored, targets);
        if result.is_err() {
            self.import_previews()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .put_back(token.to_string(), at, stored);
        }
        result
    }

    fn apply_import(
        &self,
        stored: &StoredImport,
        targets: &[ImportTarget],
    ) -> Result<CollectionChange, IpcError> {
        let mut db = self.collections_db()?;
        // Everything is checked before anything is written.
        let mut plans = Vec::new();
        for t in targets {
            let list = stored
                .lists
                .get(t.index)
                .ok_or_else(|| IpcError::BadRequest(format!("no list {}", t.index)))?;
            let ids: Vec<String> = stored.matched[t.index]
                .iter()
                .filter_map(|m| m.game_id.clone())
                .filter(|g| !t.exclude.contains(g))
                .fold(Vec::new(), |mut acc, g| {
                    if !acc.contains(&g) {
                        acc.push(g);
                    }
                    acc
                });
            db.check_games_online(&ids, &*self.resolver())?;
            if let Some(into) = &t.into {
                let c = db.collection(into)?;
                if !c.has_members() {
                    return Err(IpcError::NotManual);
                }
            }
            plans.push((t, list, ids));
        }
        let now = now_unix();
        // One undo takes back the whole import; a list that fails takes
        // back the ones written before it, so a retry starts clean.
        let mut group: Option<i64> = None;
        for (t, list, ids) in plans {
            let step = (|| -> Result<i64, coverly_core::library::collections::CollectionError> {
                Ok(match (&t.into, list.system_key) {
                    (Some(into), _) => db.add_members(into, &ids, now)?,
                    (None, Some(key)) => {
                        let c = db.system_collection(key)?;
                        db.add_members(&c.id, &ids, now)?
                    }
                    (None, None) => {
                        let smart = list.kind == CollectionKind::Smart && list.rule_json.is_some();
                        let rule_json = match (&list.rule_json, smart) {
                            (Some(r), true) => {
                                Some(db.localize_rule_tags(r, &list.tag_names, now)?)
                            }
                            _ => None,
                        };
                        let (_, u) = db.create_collection(
                            NewCollection {
                                name: db.free_name(&list.name)?,
                                kind: Some(if smart {
                                    CollectionKind::Smart
                                } else {
                                    CollectionKind::Manual
                                }),
                                rule_json,
                                games: if smart { Vec::new() } else { ids },
                                ..NewCollection::default()
                            },
                            now,
                        )?;
                        u
                    }
                })
            })()
            .and_then(|u| db.merge_undo(group, u));
            match step {
                Ok(g) => group = Some(g),
                Err(e) => {
                    if let Some(g) = group {
                        let _ = db.undo_collection(g);
                    }
                    return Err(e.into());
                }
            }
        }
        self.changed(&db, group.unwrap_or(0))
    }
}

/// A collection's file name for an export: the system ones in the
/// interface language.
fn display_name(c: &Collection, locale: &str) -> String {
    let es = locale.starts_with("es");
    match c.system_key {
        Some(SystemKey::Favorites) if es => "Favoritos".into(),
        Some(SystemKey::Favorites) => "Favorites".into(),
        Some(SystemKey::Hidden) if es => "Ocultos".into(),
        Some(SystemKey::Hidden) => "Hidden".into(),
        None => c.name.clone(),
    }
}
