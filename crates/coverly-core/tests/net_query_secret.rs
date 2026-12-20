//! Secret query parameters (tanda D spec T3): the RetroAchievements key
//! travels as `y=` but is appended only on the wire, so the request's URL,
//! its `Debug`, every `NetError` and log line never hold it.

use coverly_core::credentials::Secret;
use coverly_core::net::hosts;
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::{Http, HttpRequest, NetConfig, NetError, PoliteHttp, UreqHttp};

fn cfg() -> NetConfig {
    NetConfig {
        retries: 0,
        ..NetConfig::default()
    }
}

#[test]
fn query_secret_never_in_url_debug_or_error() {
    let server = MockServer::start();
    server.mock_prefix("/API/API_GetUserProfile.php", MockResponse::status(500));
    let req = HttpRequest::get(server.url("/API/API_GetUserProfile.php?u=someone"))
        .query_secret("y", Secret::new("K3Y"));
    assert!(!req.url.contains("K3Y") && !req.url.contains("y="));
    let dbg = format!("{req:?}");
    assert!(!dbg.contains("K3Y"), "{dbg}");
    let http = PoliteHttp::new(UreqHttp::new(&cfg()), &cfg());
    let err = http.get(&req).unwrap_err();
    assert!(matches!(err, NetError::Status { status: 500, .. }));
    for text in [err.to_string(), format!("{err:?}")] {
        assert!(!text.contains("K3Y") && !text.contains("y="), "{text}");
    }
    // The server did get the key, percent-encoded as a query parameter.
    let seen = server.requests();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].path.ends_with("?u=someone&y=K3Y"),
        "{}",
        seen[0].path
    );
}

#[test]
fn query_secret_is_percent_encoded_and_starts_a_query() {
    let server = MockServer::start();
    server.mock_prefix("/x", MockResponse::ok("{}"));
    let req = HttpRequest::get(server.url("/x")).query_secret("y", Secret::new("a b&c=d"));
    UreqHttp::new(&cfg()).get(&req).unwrap();
    assert_eq!(server.requests()[0].path, "/x?y=a%20b%26c%3Dd");
}

#[test]
fn transport_error_never_holds_the_key() {
    // Nothing listens on port 9 of loopback: an offline error.
    let req = HttpRequest::get("http://127.0.0.1:9/API/API_GetGameList.php?i=7")
        .query_secret("y", Secret::new("S3CRETKEY"));
    let err = UreqHttp::new(&cfg()).get(&req).unwrap_err();
    for text in [err.to_string(), format!("{err:?}")] {
        assert!(!text.contains("S3CRETKEY"), "{text}");
    }
}

#[test]
fn ra_hosts_allowed() {
    assert!(hosts::allowed(
        "https://retroachievements.org/API/API_GetGameList.php?i=7&h=1",
        &[]
    ));
    assert!(hosts::allowed(
        "https://media.retroachievements.org/Badge/12345.png",
        &[]
    ));
    assert!(!hosts::allowed("https://retroachievements.org/other", &[]));
    let ra: Vec<_> = hosts::ENDPOINTS
        .iter()
        .filter(|e| e.credit == Some("retroachievements"))
        .collect();
    assert_eq!(ra.len(), 2);
    assert!(ra.iter().any(|e| e.credentials));
}
