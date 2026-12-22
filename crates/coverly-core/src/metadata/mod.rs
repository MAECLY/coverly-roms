//! The game sheet (block 3 tanda B): every fact of a game with where it
//! comes from, resolved by a fixed per-field source priority, with the
//! person's own edits always on top (spec B1, B2).

pub mod fields;
pub mod gametdb;
pub mod gametdb_store;
pub mod gametdb_xml;
pub mod gather;
pub mod igdb;
pub mod libretro_meta;
pub mod resolve;
pub mod sheet;
pub mod source;
pub mod store;
pub mod titledb;
pub mod wikidata;
pub mod x360db;

pub use fields::{validate, FieldError, FieldId, FieldValue, PartialDate, AGE_RATING_ORGS};
pub use resolve::{resolve, ResolvePrefs, ResolvedField};
pub use source::{FieldRow, GameIdKind, SourceId, SourceNote};
pub use store::{ExtIdRow, GameRow, SheetState};
