//! How each service stands (integration status spec §2): availability and
//! key are two facts, nothing is claimed that was not seen, and every
//! answer says when. Pure: callers bring what they saw and the time.

use std::collections::BTreeMap;

use serde::Serialize;

use super::{Reason, SeenQuota, State};
use crate::plan::Plan;
use crate::sources::{KeyCheck, SourceTrouble, TroubleKind};

/// What one run, or one check, saw of a service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Answered,
    /// It answered, but not about this many systems.
    Partial {
        missing: u32,
    },
    /// It refused the user's key or account.
    Refused,
    /// It does not accept this version of Coverly.
    AppRejected,
    /// It asked to wait, until this time when it said so (Unix seconds).
    Limited {
        until: Option<i64>,
    },
    /// The daily quota is used up.
    UsedUp,
    /// `closed`: it said that it is too busy.
    Down {
        closed: bool,
    },
    /// It could not be reached.
    Offline,
}

impl Seen {
    /// Whether the service itself said something.
    fn is_answer(self) -> bool {
        !matches!(self, Seen::Down { .. } | Seen::Offline)
    }
}

impl Seen {
    /// What a trouble of a run says; `None` when it is not about the
    /// service (no key, not in this build).
    pub fn of_trouble(kind: TroubleKind) -> Option<Seen> {
        Some(match kind {
            TroubleKind::MissingKey | TroubleKind::NotInBuild => return None,
            TroubleKind::Auth => Seen::Refused,
            TroubleKind::Exhausted => Seen::UsedUp,
            TroubleKind::NotResponding => Seen::Down { closed: false },
            TroubleKind::Closed => Seen::Down { closed: true },
            TroubleKind::Limited => Seen::Limited { until: None },
            TroubleKind::Offline => Seen::Offline,
            TroubleKind::AppRejected => Seen::AppRejected,
        })
    }

    /// What a connection test says; `None` without a key.
    pub fn of_check(check: KeyCheck) -> Option<Seen> {
        Some(match check {
            KeyCheck::Missing => return None,
            KeyCheck::Ok => Seen::Answered,
            KeyCheck::Invalid => Seen::Refused,
            KeyCheck::Offline => Seen::Offline,
            KeyCheck::RateLimited => Seen::Limited { until: None },
            KeyCheck::Unavailable => Seen::Down { closed: false },
        })
    }
}

impl Plan {
    /// What its gather saw of each service, once: the trouble when there
    /// was one, whatever it answered before.
    pub fn seen(&self) -> Vec<(String, Seen)> {
        let trouble = |t: &SourceTrouble| {
            let seen = match Seen::of_trouble(t.kind)? {
                Seen::Down { closed: false } => match self.search.partial.get(&t.source) {
                    Some(&missing) => Seen::Partial { missing },
                    None => Seen::Down { closed: false },
                },
                Seen::Limited { .. } => Seen::Limited {
                    until: self.search.waits.get(&t.source).copied(),
                },
                other => other,
            };
            Some((t.source.clone(), seen))
        };
        let mut out: Vec<(String, Seen)> = self.troubles.iter().filter_map(trouble).collect();
        for id in &self.answered {
            if !out.iter().any(|(told, _)| told == id) {
                let seen = match self.search.partial.get(id) {
                    Some(&missing) => Seen::Partial { missing },
                    None => Seen::Answered,
                };
                out.push((id.clone(), seen));
            }
        }
        out
    }
}

/// Who saw it: a run that uses the service, or a check of its server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Run,
    Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mark {
    seen: Seen,
    /// The first time this was seen, without anything else in between.
    since: i64,
    at: i64,
}

/// What is known of one service: its account and its server, apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Observed {
    account: Option<Mark>,
    server: Option<Mark>,
    last_answer: Option<i64>,
    last_offline: Option<i64>,
    /// Why the server is out of reach, once another service answered.
    cause: Option<Cause>,
}

/// Whose fault it was that a service could not be reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    Connection,
    Itself,
}

/// What was seen of every service: one alone cannot tell its own outage
/// from a lost connection.
#[derive(Clone, Debug, Default)]
pub struct Sightings(BTreeMap<String, Observed>);

impl Sightings {
    /// Adds what was seen of service `id` at that time.
    pub fn note(&mut self, id: &str, seen: Seen, at: i64, origin: Origin) {
        if seen.is_answer() {
            self.settle(id, at);
        }
        self.0
            .entry(id.to_string())
            .or_default()
            .note(seen, at, origin);
    }

    /// The connection works, `id` says so `at` that time: those out of
    /// reach until now were so because of the connection when another one
    /// was too, and closer to that moment than this answer is.
    fn settle(&mut self, id: &str, at: i64) {
        // What came before an answer is another story.
        let answered = self.0.values().filter_map(|o| o.last_answer).max();
        let lost: Vec<(String, i64)> = self
            .0
            .iter()
            .filter_map(|(other, o)| Some((other.clone(), o.last_offline?)))
            .filter(|(_, lost)| answered.is_none_or(|a| *lost >= a))
            .collect();
        for (other, o) in &mut self.0 {
            let Some(m) = o.server.filter(|m| m.seen == Seen::Offline) else {
                continue;
            };
            if other == id || o.cause.is_some() {
                continue;
            }
            let shared = lost
                .iter()
                .any(|(also, when)| also != other && (when - m.at).abs() < at - m.at);
            o.cause = Some(if shared {
                Cause::Connection
            } else {
                Cause::Itself
            });
        }
    }

    /// The key or the account of `id` changed.
    pub fn forget_account(&mut self, id: &str) {
        if let Some(o) = self.0.get_mut(id) {
            o.forget_account();
        }
    }

    /// How service `id` stands.
    pub fn status(
        &self,
        id: &str,
        card: (State, Option<Reason>),
        quota: Option<SeenQuota>,
    ) -> ServiceStatus {
        let others = || self.0.iter().filter(|(o, _)| *o != id).map(|(_, o)| o);
        service_status(&StatusInput {
            card,
            observed: self.0.get(id).copied().unwrap_or_default(),
            quota,
            others_answered: others().filter_map(|o| o.last_answer).max(),
            others_offline: others().filter_map(|o| o.last_offline).max(),
        })
    }
}

/// What a card shows of its service now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServiceState {
    AppRejected,
    NotInBuild,
    Off,
    Keychain,
    NotSetUp,
    LimitedDaily,
    Limited,
    Refused,
    Down,
    Offline,
    Partial,
    Ok,
    Unchecked,
}

/// A state with its times (Unix seconds).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ServiceStatus {
    pub state: ServiceState,
    /// The first time it was seen like this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// The last time it was seen like this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// From then on it is told in the past: nobody has asked since. It
    /// never stops being shown for that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fresh_until: Option<i64>,
    /// Systems without an answer (`partial`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<u32>,
    /// It said that it is too busy (`down`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    /// The last time it did answer, whatever came after.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<i64>,
}

/// Everything [`service_status`] looks at.
#[derive(Clone, Copy, Debug)]
pub struct StatusInput {
    /// The card's state and reason ([`super::state`]).
    pub card: (State, Option<Reason>),
    pub observed: Observed,
    /// The last quota numbers, when the service gives them.
    pub quota: Option<SeenQuota>,
    /// The last time any other service answered.
    pub others_answered: Option<i64>,
    /// The last time any other service was out of reach.
    pub others_offline: Option<i64>,
}

const MINUTE: i64 = 60;
const OK_FRESH: i64 = 30 * MINUTE;
const DOWN_FRESH: i64 = 15 * MINUTE;
const OFFLINE_FRESH: i64 = 5 * MINUTE;
/// How long a service that did not say it is left alone.
pub const LIMITED_FRESH: i64 = 10 * MINUTE;

impl Observed {
    /// Adds what was seen `at` that time.
    fn note(&mut self, seen: Seen, at: i64, origin: Origin) {
        let mark = |before: Option<Mark>| {
            let same =
                before.filter(|m| std::mem::discriminant(&m.seen) == std::mem::discriminant(&seen));
            Some(Mark {
                seen,
                since: same.map_or(at, |m| m.since),
                at,
            })
        };
        if seen.is_answer() {
            self.last_answer = Some(at);
        }
        if seen == Seen::Offline {
            self.last_offline = Some(at);
        }
        // Asked again, its own outage is still its own.
        if seen != Seen::Offline || self.cause == Some(Cause::Connection) {
            self.cause = None;
        }
        match seen {
            // Whoever refuses an account is up.
            Seen::Refused | Seen::UsedUp => {
                self.account = mark(self.account);
                self.server = None;
            }
            Seen::Answered | Seen::Partial { .. } => {
                self.account = None;
                // The server is up, but nobody asked about those systems.
                let missing = self.server.is_some_and(|m| {
                    matches!(m.seen, Seen::Partial { .. }) && at - m.at < DOWN_FRESH
                });
                if !(missing && seen == Seen::Answered && origin == Origin::Check) {
                    self.server = mark(self.server);
                }
            }
            _ => self.server = mark(self.server),
        }
    }

    /// The key or the account changed: what the old one was answered says
    /// nothing now. A server that is down still is.
    fn forget_account(&mut self) {
        self.account = None;
        self.server = self.server.filter(|m| {
            matches!(
                m.seen,
                Seen::Down { .. } | Seen::Offline | Seen::AppRejected
            )
        });
    }

    /// When it last answered, if nothing went wrong with it since.
    fn answered_at(&self) -> Option<i64> {
        let last = self.server.or(self.account)?;
        last.seen.is_answer().then_some(last.at)
    }
}

/// How the service stands. The first that applies wins.
pub fn service_status(i: &StatusInput) -> ServiceStatus {
    use ServiceState as S;
    let bare = |state| ServiceStatus {
        state,
        since: None,
        at: None,
        fresh_until: None,
        missing: None,
        closed: false,
        answered_at: i.observed.last_answer,
    };
    let told = |state, m: Mark, fresh_until| ServiceStatus {
        since: Some(m.since),
        at: Some(m.at),
        fresh_until,
        ..bare(state)
    };
    let Observed {
        account, server, ..
    } = i.observed;
    if let Some(m) = server.filter(|m| m.seen == Seen::AppRejected) {
        return told(S::AppRejected, m, None);
    }
    match i.card {
        (State::Unavailable, _) => return bare(S::NotInBuild),
        (State::Off, _) => return bare(S::Off),
        (State::Error, Some(Reason::Keychain(_))) => return bare(S::Keychain),
        (State::NotConfigured, _) => return bare(S::NotSetUp),
        _ => {}
    }
    let day = super::QUOTA_TTL_SECS;
    if let Some(m) = account.filter(|m| m.seen == Seen::UsedUp) {
        return told(S::LimitedDaily, m, Some(m.at + day));
    }
    let answered = i.observed.answered_at();
    let numbers = i
        .quota
        .filter(|q| q.quota.used_up() && answered.is_none_or(|at| at - q.at < day));
    if let Some(q) = numbers {
        let m = Mark {
            seen: Seen::UsedUp,
            since: q.at,
            at: q.at,
        };
        return told(S::LimitedDaily, m, Some(q.at + day));
    }
    if let Some(m) = server {
        if let Seen::Limited { until } = m.seen {
            return told(S::Limited, m, until.or(Some(m.at + LIMITED_FRESH)));
        }
    }
    if let Some(m) = account {
        return told(S::Refused, m, None);
    }
    let Some(m) = server else {
        return bare(S::Unchecked);
    };
    match m.seen {
        Seen::Down { closed } => ServiceStatus {
            closed,
            ..told(S::Down, m, Some(m.at + DOWN_FRESH))
        },
        // It was the connection, and it is back: nobody has asked this
        // one since.
        Seen::Offline if i.observed.cause == Some(Cause::Connection) => {
            match i.observed.last_answer {
                Some(at) => ServiceStatus {
                    since: Some(at),
                    at: Some(at),
                    fresh_until: Some(at + OK_FRESH),
                    ..bare(S::Ok)
                },
                None => bare(S::Unchecked),
            }
        }
        // The connection works: somebody else answered after it, or just
        // before and nobody was lost since.
        Seen::Offline
            if i.observed.cause == Some(Cause::Itself)
                || i.others_answered.is_some_and(|at| {
                    at >= m.at - MINUTE && i.others_offline.is_none_or(|lost| lost < at)
                }) =>
        {
            told(S::Down, m, Some(m.at + DOWN_FRESH))
        }
        Seen::Offline => told(S::Offline, m, Some(m.at + OFFLINE_FRESH)),
        Seen::Partial { missing } => ServiceStatus {
            missing: Some(missing),
            ..told(S::Partial, m, Some(m.at + DOWN_FRESH))
        },
        _ => told(S::Ok, m, Some(m.at + OK_FRESH)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Input, KeychainKind, SsQuota};
    use super::*;
    use crate::sources::KeyCheck;

    const MIN: i64 = 60;
    const T: i64 = 1_000_000;

    fn of(notes: &[(Seen, i64)]) -> Observed {
        let mut o = Observed::default();
        for (seen, at) in notes {
            o.note(*seen, *at, Origin::Run);
        }
        o
    }

    fn input(observed: Observed) -> StatusInput {
        StatusInput {
            card: (State::Saved, None),
            observed,
            quota: None,
            others_answered: None,
            others_offline: None,
        }
    }

    fn state(observed: Observed) -> ServiceState {
        service_status(&input(observed)).state
    }

    #[test]
    fn each_thing_seen_has_its_state() {
        let down = |closed| Seen::Down { closed };
        for (seen, want) in [
            (Seen::Answered, ServiceState::Ok),
            (Seen::Partial { missing: 2 }, ServiceState::Partial),
            (Seen::Refused, ServiceState::Refused),
            (Seen::AppRejected, ServiceState::AppRejected),
            (Seen::Limited { until: None }, ServiceState::Limited),
            (Seen::UsedUp, ServiceState::LimitedDaily),
            (down(false), ServiceState::Down),
            (down(true), ServiceState::Down),
            (Seen::Offline, ServiceState::Offline),
        ] {
            let s = service_status(&input(of(&[(seen, T)])));
            assert_eq!(s.state, want, "{seen:?}");
            assert_eq!((s.since, s.at), (Some(T), Some(T)), "{seen:?}");
            assert_eq!(s.closed, seen == down(true), "{seen:?}");
        }
        let nobody = service_status(&input(Observed::default()));
        assert_eq!(nobody.state, ServiceState::Unchecked);
        assert_eq!(
            (nobody.since, nobody.at, nobody.fresh_until),
            (None, None, None)
        );
        let partial = service_status(&input(of(&[(Seen::Partial { missing: 2 }, T)])));
        assert_eq!(partial.missing, Some(2));
    }

    #[test]
    fn what_the_card_knows_goes_before_what_was_seen() {
        let down = of(&[(Seen::Down { closed: false }, T)]);
        for (card, want) in [
            ((State::Off, None), ServiceState::Off),
            ((State::Unavailable, None), ServiceState::NotInBuild),
            (
                (State::Error, Some(Reason::Keychain(KeychainKind::Denied))),
                ServiceState::Keychain,
            ),
            (
                (State::NotConfigured, Some(Reason::Missing(Input::ApiKey))),
                ServiceState::NotSetUp,
            ),
            // A failed check is told by what was seen, not by the card.
            (
                (State::Error, Some(Reason::Check(KeyCheck::Unavailable))),
                ServiceState::Down,
            ),
        ] {
            let i = StatusInput {
                card,
                ..input(down)
            };
            assert_eq!(service_status(&i).state, want, "{card:?}");
        }
        // Nobody can fix it by turning it off or on.
        let i = StatusInput {
            card: (State::Off, None),
            ..input(of(&[(Seen::AppRejected, T)]))
        };
        assert_eq!(service_status(&i).state, ServiceState::AppRejected);
    }

    #[test]
    fn the_account_and_the_server_are_two_facts() {
        let mut o = of(&[(Seen::Refused, T), (Seen::Offline, T + 1)]);
        assert_eq!(state(o), ServiceState::Refused, "the key is still wrong");
        o.forget_account();
        assert_eq!(state(o), ServiceState::Offline, "a new key, the same net");
        // An answer that uses the key settles both.
        let o = of(&[(Seen::Refused, T), (Seen::Answered, T + 1)]);
        assert_eq!(state(o), ServiceState::Ok);
        // Whoever refuses a key is up.
        let mut o = of(&[(Seen::Offline, T), (Seen::Refused, T + 1)]);
        o.forget_account();
        assert_eq!(state(o), ServiceState::Unchecked);
        // What the old key was answered says nothing of the new one.
        let mut o = of(&[(Seen::Answered, T)]);
        o.forget_account();
        assert_eq!(state(o), ServiceState::Unchecked);
        let o = of(&[(Seen::Refused, T), (Seen::Limited { until: None }, T + 1)]);
        assert_eq!(state(o), ServiceState::Limited);
    }

    #[test]
    fn since_is_the_first_time_of_the_same_news() {
        let down = Seen::Down { closed: false };
        let s = service_status(&input(of(&[
            (Seen::Answered, T),
            (down, T + 10),
            (down, T + 20),
        ])));
        assert_eq!((s.since, s.at), (Some(T + 10), Some(T + 20)));
    }

    #[test]
    fn age_never_changes_the_state_only_until_when_it_is_news() {
        for (seen, minutes) in [
            (Seen::Answered, 30),
            (Seen::Down { closed: false }, 15),
            (Seen::Partial { missing: 1 }, 15),
            (Seen::Offline, 5),
            (Seen::Limited { until: None }, 10),
            (Seen::UsedUp, 24 * 60),
        ] {
            let s = service_status(&input(of(&[(seen, T)])));
            assert_eq!(s.fresh_until, Some(T + minutes * MIN), "{seen:?}");
        }
        let told = Seen::Limited {
            until: Some(T + 90),
        };
        let s = service_status(&input(of(&[(told, T)])));
        assert_eq!(s.fresh_until, Some(T + 90), "it said how long");
        for seen in [Seen::Refused, Seen::AppRejected] {
            let s = service_status(&input(of(&[(seen, T)])));
            assert_eq!(s.fresh_until, None, "{seen:?} waits for an answer");
        }
    }

    /// Notes `(service, seen, at)` in that order.
    fn seen_by(notes: &[(&str, Seen, i64)]) -> Sightings {
        let mut all = Sightings::default();
        for (id, seen, at) in notes {
            all.note(id, *seen, *at, Origin::Check);
        }
        all
    }

    fn state_of(all: &Sightings, id: &str) -> ServiceState {
        all.status(id, (State::Saved, None), None).state
    }

    const OK: Seen = Seen::Answered;
    const GONE: Seen = Seen::Offline;

    #[test]
    fn one_service_out_of_reach_while_another_answers_is_down() {
        for (other, want) in [
            (None, ServiceState::Offline),
            // Too long ago to say that the connection works.
            (Some(T - 61), ServiceState::Offline),
            // The same check, in one order or the other.
            (Some(T - 1), ServiceState::Down),
            (Some(T), ServiceState::Down),
            (Some(T + 1), ServiceState::Down),
            (Some(T + 5000), ServiceState::Down),
        ] {
            let mut notes = vec![("lib", GONE, T)];
            notes.extend(other.map(|at| ("sg", OK, at)));
            notes.sort_by_key(|n| n.2);
            assert_eq!(state_of(&seen_by(&notes), "lib"), want, "{other:?}");
        }
        // Another one is lost too after that answer: it is the connection.
        let all = seen_by(&[("sg", OK, T - 1), ("lib", GONE, T), ("ra", GONE, T + 1)]);
        assert_eq!(state_of(&all, "lib"), ServiceState::Offline);
        assert_eq!(state_of(&all, "ra"), ServiceState::Offline);
    }

    /// Everybody offline at T. With the connection back, libretro still
    /// cannot be reached and SteamGridDB answers.
    #[test]
    fn unreachable_after_an_offline_spell_is_down() {
        let spell = [
            ("lib", OK, T - 3600),
            ("sg", OK, T - 3600),
            ("lib", GONE, T),
            ("sg", GONE, T + 1),
        ];
        for back in [20, 600] {
            let at = T + back;
            let first = [("lib", GONE, at), ("sg", OK, at + 1)];
            let second = [("sg", OK, at), ("lib", GONE, at + 1)];
            for asked in [first, second] {
                let all = seen_by(&[&spell[..], &asked[..]].concat());
                assert_eq!(state_of(&all, "lib"), ServiceState::Down, "{asked:?}");
                assert_eq!(state_of(&all, "sg"), ServiceState::Ok, "{asked:?}");
            }
        }
    }

    /// «Check now» without a connection asks one after another. Then only
    /// libretro is used: nobody has asked the others since.
    #[test]
    fn the_last_one_asked_offline_is_not_blamed() {
        let spell = [
            ("sg", OK, T - 90),
            ("lib", GONE, T),
            ("sg", GONE, T + 1),
            ("ra", GONE, T + 2),
        ];
        for back in ["lib", "ra"] {
            let all = seen_by(&[&spell[..], &[(back, OK, T + 120)]].concat());
            let sg = all.status("sg", (State::Saved, None), None);
            assert_eq!((sg.state, sg.at), (ServiceState::Ok, Some(T - 90)));
            assert_eq!(sg.fresh_until, Some(T - 90 + 30 * MIN));
            let other = if back == "lib" { "ra" } else { "lib" };
            assert_eq!(state_of(&all, other), ServiceState::Unchecked, "{other}");
        }
    }

    #[test]
    fn why_it_was_out_of_reach_is_settled_once() {
        // Its own outage stays so, whatever happens to the others later,
        // and when it is asked again.
        let mut all = seen_by(&[("lib", GONE, T), ("sg", OK, T + 1)]);
        for (id, seen, at) in [
            ("sg", GONE, T + 3600),
            ("sg", OK, T + 3700),
            ("lib", GONE, T + 9000),
        ] {
            all.note(id, seen, at, Origin::Check);
            assert_eq!(state_of(&all, "lib"), ServiceState::Down, "{at}");
        }
        // An earlier outage of another one, over since, explains nothing.
        let all = seen_by(&[
            ("sg", GONE, T - 100),
            ("sg", OK, T - 70),
            ("lib", GONE, T),
            ("sg", OK, T + 5000),
        ]);
        assert_eq!(state_of(&all, "lib"), ServiceState::Down);
    }

    /// «Last known»: without a connection, when each one answered last.
    #[test]
    fn an_outage_keeps_when_the_service_last_answered() {
        let s = service_status(&input(of(&[
            (Seen::Answered, T),
            (Seen::Offline, T + 9),
            (Seen::Offline, T + 20),
        ])));
        assert_eq!((s.state, s.answered_at), (ServiceState::Offline, Some(T)));
        assert_eq!(s.since, Some(T + 9));
        let never = service_status(&input(of(&[(Seen::Offline, T)])));
        assert_eq!(never.answered_at, None);
    }

    #[test]
    fn a_check_of_the_server_does_not_say_that_every_system_is_back() {
        let mut o = of(&[(Seen::Partial { missing: 3 }, T)]);
        o.note(Seen::Answered, T + 14 * MIN, Origin::Check);
        assert_eq!(state(o), ServiceState::Partial);
        o.note(Seen::Answered, T + 15 * MIN, Origin::Check);
        assert_eq!(state(o), ServiceState::Ok, "old news");
        let o = of(&[(Seen::Partial { missing: 3 }, T), (Seen::Answered, T + 1)]);
        assert_eq!(state(o), ServiceState::Ok, "a run did use them");
    }

    #[test]
    fn a_quota_seen_used_up_in_the_numbers_counts() {
        let numbers = |requests_today| SeenQuota {
            quota: SsQuota {
                requests_today,
                max_requests_per_day: 10,
                ..SsQuota::default()
            },
            at: T,
        };
        let i = |n| StatusInput {
            quota: Some(numbers(n)),
            ..input(of(&[(Seen::Answered, T)]))
        };
        let s = service_status(&i(10));
        assert_eq!(s.state, ServiceState::LimitedDaily);
        assert_eq!((s.at, s.fresh_until), (Some(T), Some(T + 24 * 60 * MIN)));
        assert_eq!(service_status(&i(9)).state, ServiceState::Ok);
        // It answered a day later: the quota came back.
        let i = StatusInput {
            quota: Some(numbers(10)),
            ..input(of(&[(Seen::Answered, T + 24 * 60 * MIN)]))
        };
        assert_eq!(service_status(&i).state, ServiceState::Ok);
    }

    #[test]
    fn states_serialise_as_the_ui_expects() {
        let j = |s: ServiceState| serde_json::to_value(s).unwrap();
        assert_eq!(j(ServiceState::AppRejected), "app-rejected");
        assert_eq!(j(ServiceState::LimitedDaily), "limited-daily");
        assert_eq!(j(ServiceState::NotSetUp), "not-set-up");
        let s = service_status(&input(Observed::default()));
        assert_eq!(
            serde_json::to_value(s).unwrap(),
            serde_json::json!({ "state": "unchecked" })
        );
    }
}
