//! What one run saw of the services it asked, from their HTTP answers
//! alone: for those whose answers nobody else reports. One summary per
//! service and run, and a single broken page is not an outage.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use super::status::Seen;
use crate::fill::Endpoints;
use crate::gather::CATALOGUES_ID;
use crate::net::{BodySink, Http, HttpRequest, HttpResponse, NetError};
use crate::time::now_unix;

#[derive(Default)]
struct Tally {
    seen: Option<Seen>,
    /// The address of the last server fault, while nothing else answered.
    broken: Option<String>,
}

/// An [`Http`] that remembers how each service answered.
pub struct Watched<'a> {
    inner: &'a dyn Http,
    /// A service and the start of its addresses.
    addresses: Vec<(String, &'static str)>,
    tally: Mutex<BTreeMap<&'static str, Tally>>,
}

/// The services whose HTTP answers say how they stand. Not here:
/// ScreenScraper, whose codes have their own meaning, and the listings of
/// libretro, that can be empty with a 200. Their sources report them.
fn addresses(e: &Endpoints) -> Vec<(String, &'static str)> {
    [
        (&e.database, CATALOGUES_ID),
        (&e.steamgriddb, "steamgriddb"),
        (&e.gametdb, "gametdb"),
        (&e.gametdb_art, "gametdb"),
        (&e.wikidata, "wikidata"),
        (&e.wikidata_sparql, "wikidata"),
        (&e.x360db, "x360db"),
    ]
    .into_iter()
    .map(|(base, id)| (base.clone(), id))
    .collect()
}

impl<'a> Watched<'a> {
    pub fn new(inner: &'a dyn Http, endpoints: &Endpoints) -> Watched<'a> {
        Watched {
            inner,
            addresses: addresses(endpoints),
            tally: Mutex::default(),
        }
    }

    /// Watches the addresses that start with `base` too.
    pub fn with(mut self, base: impl Into<String>, id: &'static str) -> Watched<'a> {
        self.addresses.push((base.into(), id));
        self
    }

    /// What was seen of each service, once.
    pub fn seen(&self) -> Vec<(&'static str, Seen)> {
        let tally = self.tally.lock().unwrap_or_else(PoisonError::into_inner);
        tally
            .iter()
            .filter_map(|(id, t)| Some((*id, t.seen?)))
            .collect()
    }

    fn note(&self, url: &str, result: &Result<HttpResponse, NetError>) {
        let mine = self.addresses.iter().filter(|(b, _)| url.starts_with(b));
        let Some((_, id)) = mine.max_by_key(|(base, _)| base.len()) else {
            return;
        };
        let keyed = crate::integrations::get(id).is_some_and(|e| !e.fields.is_empty());
        let mut tally = self.tally.lock().unwrap_or_else(PoisonError::into_inner);
        let t = tally.entry(id).or_default();
        let seen = match result {
            Ok(r) if keyed && matches!(r.status, 401 | 403) => Seen::Refused,
            // It does not have that page, and is there to say it.
            Ok(r) if (200..400).contains(&r.status) || r.status == 404 => Seen::Answered,
            Err(NetError::Offline(_) | NetError::Timeout) => Seen::Offline,
            Err(NetError::RateLimited { retry_after, .. }) => Seen::Limited {
                until: retry_after.map(|w| {
                    now_unix().saturating_add(i64::try_from(w.as_secs()).unwrap_or(i64::MAX))
                }),
            },
            Err(NetError::Status { status, .. }) if *status >= 500 => {
                let last = t.broken.replace(url.to_string());
                if last.is_none_or(|last| last == url) {
                    return;
                }
                Seen::Down { closed: false }
            }
            _ => return,
        };
        if !matches!(seen, Seen::Down { .. }) {
            t.broken = None;
        }
        t.seen = Some(seen);
    }
}

impl Http for Watched<'_> {
    fn get(&self, req: &HttpRequest) -> Result<HttpResponse, NetError> {
        let result = self.inner.get(req);
        self.note(&req.url, &result);
        result
    }

    fn get_stream(&self, req: &HttpRequest, sink: &mut BodySink) -> Result<HttpResponse, NetError> {
        let result = self.inner.get_stream(req, sink);
        self.note(&req.url, &result);
        result
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Answers each address with what its path says.
    struct Fake;

    impl Http for Fake {
        fn get(&self, req: &HttpRequest) -> Result<HttpResponse, NetError> {
            let url = req.url.clone();
            let code = url.rsplit('/').next().unwrap_or_default();
            let code = code.split('-').next().unwrap_or_default();
            match code {
                "offline" => Err(NetError::Offline("no route".into())),
                "timeout" => Err(NetError::Timeout),
                "wait" => Err(NetError::RateLimited {
                    host: "x".into(),
                    status: 429,
                    retry_after: Some(Duration::from_secs(90)),
                }),
                "big" => Err(NetError::TooLarge { limit: 1 }),
                n => match n.parse::<u16>().unwrap() {
                    status if status >= 500 => Err(NetError::Status { status, url }),
                    status => Ok(HttpResponse {
                        status,
                        etag: None,
                        last_modified: None,
                        content_type: None,
                        retry_after: None,
                        body: Vec::new(),
                    }),
                },
            }
        }
    }

    fn endpoints() -> Endpoints {
        Endpoints {
            libretro: "https://thumbs.test".into(),
            database: "https://dats.test".into(),
            steamgriddb: "https://sgdb.test".into(),
            screenscraper: "https://ss.test".into(),
            gametdb: "https://gtdb.test".into(),
            gametdb_art: "https://gart.test".into(),
            wikidata: "https://wd.test/api".into(),
            wikidata_sparql: "https://wd.test/sparql".into(),
            x360db: "https://x360.test".into(),
            ..Endpoints::default()
        }
    }

    fn ask(urls: &[&str]) -> Vec<(&'static str, Seen)> {
        let watched = Watched::new(&Fake, &endpoints()).with("https://igdb.test", "igdb");
        for url in urls {
            let _ = watched.get(&HttpRequest::get(*url));
        }
        watched.seen()
    }

    #[test]
    fn every_kind_of_answer_says_how_the_service_stands() {
        let dats = |s| vec![(CATALOGUES_ID, s)];
        let down = Seen::Down { closed: false };
        assert_eq!(ask(&["https://dats.test/200"]), dats(Seen::Answered));
        assert_eq!(ask(&["https://dats.test/304"]), dats(Seen::Answered));
        // It does not have that page: it is there to say it.
        assert_eq!(ask(&["https://dats.test/404"]), dats(Seen::Answered));
        assert_eq!(ask(&["https://dats.test/offline"]), dats(Seen::Offline));
        assert_eq!(ask(&["https://dats.test/timeout"]), dats(Seen::Offline));
        assert_eq!(
            ask(&["https://dats.test/500-a", "https://dats.test/503-b"]),
            dats(down)
        );
        assert_eq!(
            ask(&["https://sgdb.test/401"]),
            [("steamgriddb", Seen::Refused)]
        );
        assert_eq!(ask(&["https://igdb.test/403"]), [("igdb", Seen::Refused)]);
        let before = now_unix();
        let [(_, Seen::Limited { until: Some(until) })] = ask(&["https://dats.test/wait"])[..]
        else {
            panic!("it said how long to wait");
        };
        assert!((before + 90..=now_unix() + 90).contains(&until));
    }

    #[test]
    fn one_broken_page_or_a_fault_of_ours_says_nothing() {
        assert_eq!(ask(&["https://dats.test/500-a"]), []);
        // The same page twice is one broken page.
        assert_eq!(
            ask(&["https://dats.test/500-a", "https://dats.test/500-a"]),
            []
        );
        assert_eq!(
            ask(&[
                "https://dats.test/500-a",
                "https://dats.test/200",
                "https://dats.test/500-b"
            ]),
            [(CATALOGUES_ID, Seen::Answered)],
            "not two in a row"
        );
        assert_eq!(ask(&["https://dats.test/big"]), []);
        // Without a key nobody can be refused: it is a page it guards.
        assert_eq!(ask(&["https://dats.test/403"]), []);
    }

    #[test]
    fn the_last_news_of_a_service_counts_and_each_has_its_own() {
        assert_eq!(
            ask(&[
                "https://wd.test/api/offline",
                "https://dats.test/200",
                "https://wd.test/sparql/200",
                "https://gtdb.test/200",
                "https://gart.test/offline",
            ]),
            [
                ("gametdb", Seen::Offline),
                (CATALOGUES_ID, Seen::Answered),
                ("wikidata", Seen::Answered),
            ]
        );
    }

    #[test]
    fn sources_that_report_themselves_are_not_watched() {
        assert_eq!(
            ask(&[
                "https://thumbs.test/200",
                "https://ss.test/403",
                "https://elsewhere.test/offline"
            ]),
            []
        );
    }
}
