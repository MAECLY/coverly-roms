//! Templates (devices spec V26 and §11.5): a few answers with a name, to
//! start from. Applying one copies them to the device and nothing ties them
//! after. It never changes which games were chosen.

use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::Serialize;

use super::answers::OF_SYSTEM;
use super::choice::{
    forget_item, load_rules, put_rule, resolve, rules_of, ChoicePart, Of, Rules, Take,
};
use super::mods::is_mod;
use super::DeviceError;
use crate::library::{new_id, validate_name, LibraryDb};
use crate::write::name_key;

/// The ones of Coverly: id, name, and what they say of [`OF_SYSTEM`], in its
/// order.
const BUILT_IN: [(&str, &str, [Take; 4]); 3] = [
    (
        "minimal",
        "Minimal",
        [Take::No, Take::No, Take::No, Take::No],
    ),
    (
        "small-card",
        "Small card",
        [Take::Latest, Take::No, Take::All, Take::No],
    ),
    (
        "full",
        "Full",
        [Take::Latest, Take::All, Take::All, Take::All],
    ),
];

/// What the app calls them in Spanish: no other one may be called so, or its
/// menu would show two alike.
const SPANISH: [(&str, &str); 3] = [
    ("minimal", "Mínimo"),
    ("small-card", "Poca tarjeta"),
    ("full", "Completo"),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub built_in: bool,
    pub parts: Vec<(ChoicePart, Take)>,
}

/// What a template would change of what a device says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub part: ChoicePart,
    pub before: Take,
    pub after: Take,
}

/// A template beside a device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offer {
    #[serde(flatten)]
    pub template: Template,
    pub changes: Vec<Change>,
}

/// The answers of the parts of a template that a device does not decide.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Exceptions {
    pub systems: Vec<String>,
    pub games: usize,
}

/// The templates, and what each one would do to a device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offers {
    pub templates: Vec<Offer>,
    pub exceptions: Exceptions,
}

/// What was done with a template.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Applied {
    pub template: Template,
    pub changes: Vec<Change>,
    /// The ones that were taken away, or the ones that stay.
    pub exceptions: Exceptions,
}

/// Coverly's, and then the user's by name.
pub fn templates(db: &LibraryDb) -> Result<Vec<Template>, DeviceError> {
    let built_in = BUILT_IN.map(|(id, name, takes)| Template {
        id: id.into(),
        name: name.into(),
        built_in: true,
        parts: OF_SYSTEM.into_iter().zip(takes).collect(),
    });
    let mut query = (db.conn()).prepare("SELECT id, name, rules_json FROM device_templates")?;
    let rows = query.query_map([], |r| {
        let parts: String = r.get(2)?;
        Ok(Template {
            id: r.get(0)?,
            name: r.get(1)?,
            built_in: false,
            // Only what a template may say, whatever the row has.
            parts: (serde_json::from_str::<Vec<(ChoicePart, Take)>>(&parts).unwrap_or_default())
                .into_iter()
                .filter(|(p, t)| OF_SYSTEM.contains(p) && t.fits(p))
                .collect(),
        })
    })?;
    let mut own = rows.collect::<Result<Vec<_>, _>>()?;
    own.sort_by_cached_key(|t| (name_key(&t.name), t.id.clone()));
    Ok(built_in.into_iter().chain(own).collect())
}

/// By its id, or by its name in any case; Coverly's, in Spanish too.
pub fn template(db: &LibraryDb, which: &str) -> Result<Option<Template>, DeviceError> {
    let all = templates(db)?;
    let key = name_key(which.trim());
    let id = (SPANISH.iter())
        .find(|(_, name)| name_key(name) == key)
        .map_or(which, |(id, _)| id);
    let found =
        (all.iter().find(|t| t.id == id)).or_else(|| all.iter().find(|t| name_key(&t.name) == key));
    Ok(found.cloned())
}

fn changes(rules: &Rules, template: &Template) -> Vec<Change> {
    (template.parts.iter())
        .map(|(part, after)| Change {
            part: part.clone(),
            before: resolve(rules, "", "", part).take,
            after: *after,
        })
        .filter(|c| c.before != c.after)
        .collect()
}

/// The ones that the user sees: not of a game that left the library.
fn exceptions(tx: &rusqlite::Connection, rules: &Rules) -> Result<Exceptions, DeviceError> {
    let says = |s: &&str| {
        let own = rules.parts_of_system(s);
        own.iter().any(|(p, _)| OF_SYSTEM.contains(p))
    };
    let mut out = Exceptions {
        systems: (rules.systems().into_iter().filter(says))
            .map(String::from)
            .collect(),
        games: 0,
    };
    let mut there =
        tx.prepare_cached("SELECT 1 FROM games WHERE id = ?1 AND missing_since IS NULL")?;
    for id in rules.exceptions() {
        if rules.has_own(id, &OF_SYSTEM) && there.exists([id])? {
            out.games += 1;
        }
    }
    Ok(out)
}

/// What each template would do to `device`. Nothing is changed.
pub fn offers(db: &LibraryDb, device: &str) -> Result<Offers, DeviceError> {
    let _snapshot = db.conn().unchecked_transaction()?;
    let rules = load_rules(db, device)?;
    Ok(Offers {
        exceptions: exceptions(db.conn(), &rules)?,
        templates: (templates(db)?.into_iter())
            .map(|template| Offer {
                changes: changes(&rules, &template),
                template,
            })
            .collect(),
    })
}

/// Copies what the template says to `device`. What a system, a game, an
/// update or a DLC answers by itself stays, unless `drop_exceptions`; which
/// games go is never touched, not even then.
pub fn apply(
    db: &LibraryDb,
    device: &str,
    template_id: &str,
    drop_exceptions: bool,
) -> Result<Applied, DeviceError> {
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    let rules = rules_of(&tx, device)?;
    let template = (templates(db)?.into_iter())
        .find(|t| t.id == template_id)
        .ok_or(DeviceError::NoTemplate)?;
    let done = Applied {
        changes: changes(&rules, &template),
        exceptions: exceptions(&tx, &rules)?,
        template,
    };
    for c in &done.changes {
        put_rule(&tx, &rules, device, Of::Device, &c.part, Some(c.after))?;
    }
    if drop_exceptions {
        for part in OF_SYSTEM {
            tx.execute(
                "DELETE FROM device_rules WHERE device_id = ?1 AND part = ?2
                 AND (system_id IS NOT NULL OR game_id IS NOT NULL)",
                [device, &part.key()],
            )?;
        }
        // A mod is no answer to a part: it stays.
        for id in rules.exceptions() {
            for (item, _) in rules.items_of(id).filter(|(item, _)| !is_mod(item)) {
                forget_item(&tx, &rules, device, id, item)?;
            }
        }
    }
    tx.commit()?;
    Ok(done)
}

/// Keeps what `device` says now with a name. One that is taken is refused:
/// nothing that was saved is written over.
pub fn save(db: &LibraryDb, device: &str, name: &str) -> Result<Template, DeviceError> {
    let name = validate_name(name).map_err(|_| DeviceError::BadName)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    let rules = rules_of(&tx, device)?;
    if template(db, &name)?.is_some() {
        return Err(DeviceError::NameTaken);
    }
    let new = Template {
        id: new_id(),
        name,
        built_in: false,
        parts: (OF_SYSTEM.into_iter())
            .map(|p| (p.clone(), resolve(&rules, "", "", &p).take))
            .collect(),
    };
    let json = serde_json::to_string(&new.parts).expect("parts are plain data");
    tx.execute(
        "INSERT INTO device_templates (id, library_id, name, rules_json)
         SELECT ?1, library_id, ?2, ?3 FROM devices WHERE id = ?4",
        params![new.id, new.name, json, device],
    )?;
    tx.commit()?;
    Ok(new)
}

/// Forgets one of the user's. The devices it was applied to stay as they are.
pub fn delete(db: &LibraryDb, template_id: &str) -> Result<String, DeviceError> {
    (db.conn())
        .query_row(
            "DELETE FROM device_templates WHERE id = ?1 RETURNING name",
            [template_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(DeviceError::NoTemplate)
}
