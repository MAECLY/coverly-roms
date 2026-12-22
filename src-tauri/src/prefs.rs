//! Settings on the wire, the fixed links the About screen may open and
//! the credit links of «Agradecimientos».

use coverly_core::archive::external::FoundTool;
use coverly_core::archive::Tool;
use coverly_core::credits::CreditLink;
use coverly_core::settings::{FieldError, LoadNotice, LoadReport, Settings};
use serde::{Deserialize, Serialize};

use crate::error::IpcError;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SettingsView {
    pub settings: Settings,
    /// What loading had to do (shown once as a notice).
    pub notice: Option<LoadNotice>,
    /// File holding what was on disk, when loading set it aside or copied it.
    pub backup: Option<String>,
    /// Fields that fell back to their defaults.
    pub fixed: Vec<String>,
    /// The external archive tools found on this machine, in preference
    /// order (Configuración → Organizar; archives spec §5.2). Listed
    /// whatever `settings.organize.external_tools` says, so the screen can
    /// show what turning it on would use.
    pub external_tools_found: Vec<FoundToolView>,
}

impl SettingsView {
    /// The view with no external tool listed; see [`Self::with_tools`].
    pub fn new(settings: Settings, report: &LoadReport) -> SettingsView {
        SettingsView {
            settings,
            notice: report.notice,
            backup: report.backup.as_ref().map(|p| p.display().to_string()),
            fixed: report.fixed.clone(),
            external_tools_found: Vec::new(),
        }
    }

    /// Lists `found` as the external tools of this machine.
    pub fn with_tools(mut self, found: &[FoundTool]) -> SettingsView {
        self.external_tools_found = found.iter().map(FoundToolView::from).collect();
        self
    }
}

/// One external archive tool found on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FoundToolView {
    pub tool: Tool,
    /// From the tool's banner (`24.08`, `7.01`).
    pub version: String,
    /// Absolute path of the executable.
    pub path: String,
}

impl From<&FoundTool> for FoundToolView {
    fn from(t: &FoundTool) -> Self {
        FoundToolView {
            tool: t.tool,
            version: t.version.clone(),
            path: t.path.display().to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SettingsUpdateView {
    /// The saved settings (unchanged when `errors` is not empty).
    pub settings: Settings,
    pub errors: Vec<FieldError>,
    /// The open library must be reopened to show the change.
    pub reopen: bool,
}

/// Links the webview may ask to open (never an arbitrary URL).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LinkId {
    Repo,
    License,
    Notices,
    Trademarks,
    Releases,
    Issues,
    /// The public roadmap page the «Próximamente» list of Integraciones
    /// links to.
    Roadmap,
}

pub fn link_url(id: LinkId) -> &'static str {
    match id {
        LinkId::Repo => "https://github.com/MAECLY/coverly-roms",
        LinkId::License => "https://github.com/MAECLY/coverly-roms/blob/main/LICENSE",
        LinkId::Notices => {
            "https://github.com/MAECLY/coverly-roms/blob/main/THIRD-PARTY-NOTICES.md"
        }
        LinkId::Trademarks => "https://github.com/MAECLY/coverly-roms/blob/main/TRADEMARKS.md",
        LinkId::Releases => "https://github.com/MAECLY/coverly-roms/releases",
        LinkId::Issues => "https://github.com/MAECLY/coverly-roms/issues",
        LinkId::Roadmap => "https://coverly-roms.maecly.com/roadmap/",
    }
}

/// The public game page of external id `value` of `kind` (tanda B §6.4):
/// game pages only, never a download. The id is validated again here; a
/// kind with no page (`store`) or a bad id is `bad-ext-id`.
pub fn ext_id_url(kind: &str, value: &str) -> Result<String, IpcError> {
    use coverly_core::metadata::GameIdKind as K;
    let bad = || IpcError::BadExtId(kind.chars().take(40).collect());
    let k = K::parse(kind).ok_or_else(bad)?;
    let id = k.validate(value).ok_or_else(bad)?;
    Ok(match k {
        K::Screenscraper => format!("https://www.screenscraper.fr/gameinfos.php?gameid={id}"),
        K::Steamgriddb => format!("https://www.steamgriddb.com/game/{id}"),
        K::Igdb => {
            // IGDB's short game links name the id in base 36.
            let n: u64 = id.parse().map_err(|_| bad())?;
            format!("https://www.igdb.com/g/{}", base36(n))
        }
        K::Wikidata => format!("https://www.wikidata.org/wiki/{id}"),
        K::Steam => format!("https://store.steampowered.com/app/{id}/"),
        K::Retroachievements => format!("https://retroachievements.org/game/{id}"),
        K::Store => return Err(bad()),
    })
}

fn base36(mut n: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// Whether `url` is an image a browser may open: one of the public art
/// servers of the credits. ScreenScraper's need the user's account, so
/// they are never opened.
pub fn is_art_page(url: &str) -> bool {
    use coverly_core::net::hosts;
    hosts::allowed(url, &[])
        && [
            hosts::LIBRETRO_THUMBNAILS,
            hosts::LIBRETRO_THUMBNAILS_RAW,
            hosts::GAMETDB_ART,
            hosts::STEAMGRIDDB_CDN,
            hosts::ESHOP_ICONS,
        ]
        .iter()
        .any(|p| url.starts_with(p))
}

/// The link `which` of credit entry `id`, from the compiled-in
/// `credits/credits.json` (adjustments D27): the webview names an id,
/// never a URL. An unknown id, or an entry without that link (emulator
/// sources carry none), is a bad request.
pub fn credit_url(id: &str, which: CreditLink) -> Result<&'static str, IpcError> {
    let Some(credit) = coverly_core::credits::credit(id) else {
        return Err(IpcError::BadRequest(format!("unknown credit `{id}`")));
    };
    coverly_core::credits::link(&credit.id, which)
        .ok_or_else(|| IpcError::BadRequest(format!("credit `{id}` has no {which:?} link")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_art_servers_open() {
        assert!(is_art_page(
            "https://art.gametdb.com/wii/cover/EN/GTSE01.png"
        ));
        for bad in [
            "https://api.screenscraper.fr/api2/mediaJeu.php?gameid=1",
            "https://art.gametdb.com.evil/x.png",
            "http://art.gametdb.com/x.png",
            "https://raw.githubusercontent.com/other/x.png",
            "file:///etc/hosts",
        ] {
            assert!(!is_art_page(bad), "{bad}");
        }
    }

    #[test]
    fn found_tools_are_listed_with_kind_version_and_path() {
        let found = FoundTool {
            tool: Tool::Unrar,
            path: "/opt/homebrew/bin/unrar".into(),
            version: "7.01".into(),
            rar5: true,
        };
        let view = SettingsView::new(Settings::default(), &LoadReport::default())
            .with_tools(std::slice::from_ref(&found));
        assert_eq!(
            serde_json::to_value(&view.external_tools_found).unwrap(),
            serde_json::json!([{
                "tool": "unrar",
                "version": "7.01",
                "path": "/opt/homebrew/bin/unrar",
            }])
        );
    }

    #[test]
    fn links_are_https_on_the_project_repo_or_site() {
        for id in [
            LinkId::Repo,
            LinkId::License,
            LinkId::Notices,
            LinkId::Trademarks,
            LinkId::Releases,
            LinkId::Issues,
        ] {
            assert!(
                link_url(id).starts_with("https://github.com/MAECLY/coverly-roms"),
                "{id:?}"
            );
        }
        assert_eq!(
            link_url(LinkId::Roadmap),
            "https://coverly-roms.maecly.com/roadmap/"
        );
        assert_eq!(
            serde_json::to_value(LinkId::Trademarks).unwrap(),
            "trademarks"
        );
        assert_eq!(serde_json::to_value(LinkId::Roadmap).unwrap(), "roadmap");
    }
}
