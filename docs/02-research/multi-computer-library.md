# One library across several computers on the home network (TODO item 10)

Research note for Coverly ROMs. Written 2026-12-19.

**Scope.** Someone has several computers (Mac, Windows, Linux) on the same home network. Coverly should manage **one** library across all of them. One Coverly install is the **main** computer. The others join it, their disks become remote locations of the same library, and a library that already exists on another PC can be **adopted** (merged once into the main library). Management over the network was chosen; two-way peer-to-peer database sync was ruled out.

**Conventions.** Every factual claim has a URL. `[unverified]` means I could not confirm the claim from a primary source, or I only saw it in a search snippet or a forum post. Claims that rely on forum posts say so. No ROM, BIOS, key or emulator download sources are named or linked.

Related internal documents: `TODO.md` §3 (library model, Steam style), §3.2 (storage, moving games between locations), §4 (devices and handhelds), and `docs/02-research/library-locations.md` (32 programs on locations).

---

## 0. Summary

- **None of the comparable apps lets two machines write to one database file.** Calibre, Lightroom Classic, Playnite, LaunchBox and SQLite itself all say not to put the live library on a network share, or not to open it from two machines. The answer they converge on is **one process owns the database, and everyone else talks to it**: a server, a core or a content server. Coverly's "management over the network, one main computer" choice matches that.
- **How the main computer is chosen and moved is almost always explicit and manual.** Roon (Server, formerly Core) is the closest match: one active server per account, moved with backup → restore on the new machine → retire the old database, and "you do not want the same database running on two machines." Home Assistant also moves by restoring a backup during onboarding. Nothing in the consumer space elects a main automatically.
- **When the main computer is off,** the client apps of Plex, Jellyfin, Roon and RomM cannot browse the library. Steam is the exception because its library lives in the cloud. Kodi with MySQL breaks without the database server [unverified wording]. For Coverly the safe default is: a linked computer shows a **read-only cached snapshot** of the last-known library, and nothing can be changed until the main computer is reachable.
- **Pairing and security:** the strongest consumer patterns are Syncthing (device ID = certificate hash, allow-list, TLS), RomM (short single-use pairing code → long-lived per-device token) and Steam (LAN transfers off by default unless both sides allow them). For Coverly: mDNS discovery, a 6–8 digit code shown on the main computer, SPAKE2 or a similar PAKE to bind the code to each side's certificate, pinned self-signed TLS (or QUIC) afterwards, and per-device revoke.
- **macOS 15+ Local Network privacy** gates Bonjour, outgoing LAN TCP and incoming multicast for apps. The Tauri app needs `NSLocalNetworkUsageDescription` and `NSBonjourServices`. A launchd *agent* (run at login) is **not** exempt; launchd *daemons* and root processes are.
- **Recommended scope:** phase 1 (must) is pairing, linked computers as remote locations, browse plus art fill and organize on remote disks, a read-only cache when the main computer is off, and moving the main role by backup and handover. Phase 2 (should) is adopting another library, moving games between computers with hash verification and resume, and a headless background agent. Later: remote devices and handhelds attached to linked PCs, Wake-on-LAN, and optional NAS-only mode.

---

## 1. How other software handles multi-computer libraries

### 1.1 Steam (account library, LAN game transfer, remote downloads)

- **The library is the account, not a database on the PC.** Each PC has its own library folders. What you own comes from the account, so every PC "sees" the same library, and each PC installs to its own folders. That is the model Coverly already adopted for locations (TODO §3). Steam does not need a main PC because Valve's backend is the authority. Coverly has no cloud, so that is the part that does not translate.
- **Local Network Game Transfers** (beta Feb 2023, later stable) copy installed game files from one PC or Steam Deck to another on the LAN instead of downloading them. Valve: "No more worries about bandwidth or data caps when all the files you need are already nearby." By default it works only between devices signed into the **same Steam account**; it can be widened to friends or to any user on the LAN (e.g. LAN parties). If a device disconnects mid-transfer, Steam downloads the rest from the internet. https://www.engadget.com/steam-now-allows-you-to-copy-games-to-steam-deck-and-other-pcs-over-a-local-network-174444502.html · https://www.pcgamer.com/steam-game-transfer-over-local-network
- **Settings:** Settings → Downloads → "Game File Transfer Over Local Network", with "Allow transfers from this device to" set to Off / only my own devices / Steam friends / any user. https://www.pocket-lint.com/how-to-transfer-pc-games-to-your-steam-deck/ · https://www.tomshardware.com/how-to/enable-steam-local-network-game-transfer
- **Both sides must agree.** Steam Support says both devices' settings must allow the transfer, and allowing incoming transfers also turns on outgoing ones. Source: search snippet of https://help.steampowered.com/en/faqs/view/46BD-6BA8-B012-CE43 (the page body did not load for me) `[unverified wording]`.
- **Discovery and brokering:** the client looks for other Steam PCs on the LAN that already have the content, then asks the **Steam backend** to contact the other PC's client to start the transfer. Transfer runs on TCP 27040; discovery uses UDP 27031–27036. Source: search snippets of the same Steam Support FAQ `[unverified wording]`. The lesson: Steam uses its cloud as the trust broker for pairing, so devices never pair directly. Coverly has no cloud, so it needs a local pairing step.
- **Encryption of LAN transfers:** I found no official statement. `[unverified]`
- **Remote downloads (closest analogue to "manage the other PC from here"):** you can start an install on another PC from the Steam website or mobile app, as long as Steam is running on that PC. https://help.steampowered.com/faqs/view/1025-BD94-12FC-3409 `[seen as snippet]` · https://www.pocketgamer.biz/steam-app-sees-major-updates-including-remote-downloads. In April 2026 the Steam beta added **Remote Downloads Management**: the Downloads page of one client manages downloads on other Steam clients (e.g. desktop ↔ Deck), and both clients must be on the updated version. https://www.gamingonlinux.com/2026/04/steam-beta-adds-remote-downloads-management
- **What transfers:** game content files only. Saves go through Steam Cloud, not LAN transfer (general knowledge, `[unverified]`).

**Takeaways for Coverly.** (a) Off by default; "only my own devices" maps to "only computers paired with this library". (b) Version gating: remote management requires both sides updated. (c) Fallback: if the peer disappears mid-copy, a transfer must resume or roll back cleanly, never leave half a game.

### 1.2 RomM (self-hosted ROM server with clients)

- **Architecture:** a web server (Docker) owns the library and database. Clients use its REST API. First-party clients: **Argosy Launcher** (Android), **Grout** (muOS and NextUI handhelds), and a **Playnite plugin** (Windows). https://docs.romm.app/4.9.0/ecosystem/first-party-apps/
- **Auth modes:** session cookie (browser UI), HTTP Basic, OAuth2 bearer (short-lived JWT with refresh) and **Client API Tokens** for long-lived companion apps. All of them resolve to one scope model (`*.read` / `*.write`); tokens carry a subset of the user's scopes. https://docs.romm.app/4.9.2/developers/api-authentication/
- **Client API Token:** `rmm_` + 64 hex characters, up to 25 active per user, no expiry unless set, shown once. https://docs.romm.app/4.9.2/developers/api-authentication/
- **Pairing:** typing a 68-character token on a handheld is unrealistic, so the owner generates a **short pairing code** in the web UI. The device sends the code to `POST /api/client-tokens/exchange` and receives the token. Codes are **single-use and last 5 minutes**. In 5.0.0 the code is 8 digits, generated via `POST /api/client-tokens/{id}/pair`. https://docs.romm.app/4.9.2/developers/client-api-tokens/ · https://docs.romm.app/5.0.0/developers/client-api-tokens/. Argosy: "paired over a short code so you don't type a 44-character string." https://docs.romm.app/4.9.0/ecosystem/first-party-apps/
- **Devices** are registered entities bound to a client token (`POST /api/devices`), per RomM's device sync protocol doc. https://docs.romm.app/3.2.0/developers/device-sync-protocol/ (the versioning on that URL looks odd; `[unverified]` which release it applies to).
- **Weak spot:** the Playnite plugin stores the password in plaintext, so RomM tells users to create a separate VIEWER-role account for it. https://docs.romm.app/4.9.0/ecosystem/first-party-apps/

**Takeaways.** The best match in the ROM world for "one authority, many clients": short-lived pairing code → per-device revocable token with scopes. Coverly should copy the shape, use mutual TLS keys instead of bearer strings, and never store a password. RomM requires a server that is always on (Docker), which is the friction Coverly avoids by letting the main computer be an ordinary desktop.

### 1.3 Plex and Jellyfin (media server + clients)

- **Plex discovery (GDM):** UDP 32410, 32412, 32413 and 32414 are used so that "Plex apps and servers … find each other automatically on a local network"; this concerns the server's local firewall, not the router. https://support.plex.tv/articles/201543147-what-network-ports-do-i-need-to-allow-through-my-firewall/ (seen as a search snippet; the page returned 403 to my fetcher).
- **Plex claiming:** a new server is "claimed" to a plex.tv account. Headless/Docker installs use a claim token from plex.tv/claim, and users report having to open `:32400/web` from the same subnet to register. https://forums.plex.tv/t/new-plex-install-now-cannot-find-server-config/827307 · https://forums.plex.tv/t/cant-claim-server-from-different-subnet/717725 (forum posts).
- **Plex local auth:** "List of IP addresses and networks that are allowed without auth" (Settings → Server → Network) lets listed LAN ranges skip authentication; it is meant for legacy apps. https://support.plex.tv/articles/200890058-authentication-for-local-network-access/ · https://support.plex.tv/articles/200430283-network/ (snippets; 403 to my fetcher).
- **Jellyfin:** UDP 7359 "Allows clients to discover Jellyfin on the local network … Automatic discovery only works locally and should not be exposed externally." Local ranges are configured under Networking → Local Networks (CIDR). HTTPS is recommended but off by default because it needs a certificate. Remote access has to be exposed manually. https://jellyfin.org/docs/general/post-install/networking/
- Jellyfin discovery is a UDP broadcast ("Who is JellyfinServer?"). It does not cross subnets or Docker bridge networks and does not work on IPv6-only networks. https://forum.jellyfin.org/t-jellyfin-auto-discovery-on-docker-bridge-network?pid=70564 (forum).
- **When the server is off:** clients cannot browse; offline use relies on per-item downloads. General knowledge `[unverified]`.

**Takeaways.** Discovery is a convenience, not a guarantee: always offer "connect by IP address". Treat LAN and remote as different trust levels; Coverly is LAN-only. Plex depends on a cloud account, so Coverly should use local pairing instead.

### 1.4 Playnite

- Library data is stored only on the PC (`%appdata%\Playnite\library`). The FAQ: "**Never combine two different library folders from different Playnite instances**" (it creates duplicates); when moving, replace the folder entirely. Playnite 10 added Backup/Restore. https://api.playnite.link/docs/manual/gettingStarted/helpAndTroubleshooting/faq.html
- The troubleshooting guidance on OneDrive/Google Drive syncing: only sync while Playnite is closed, and avoid running several instances on the same cloud files (summarized from a search snippet of the same FAQ site, `[unverified wording]`).
- No official multi-PC sync. Community answers point to cloud folders, a Category Synchronizer plugin ("alpha") and third-party tools such as LANCommander and Playnite-Web. https://playnite.link/forum/thread-378-newpost.html · https://github.com/andrew-codes/playnite-web
- I found **no official statement** that a network-shared database is unsupported. `[unverified]`

**Takeaway.** Playnite's "never merge two libraries" warning is exactly the problem that "adopt a library" must solve properly with stable IDs and duplicate detection.

### 1.5 LaunchBox / Big Box

- Official help article: keep LaunchBox, its Data folder, emulators, BIOS and active saves **on each PC's local SSD**; put large ROM collections on a NAS via a consistent UNC path. "**Do not open the same writable LaunchBox installation from two PCs simultaneously**". The duplicate-instance protection is local to one Windows system. The safest multi-PC design is a local LaunchBox on each PC that references a shared ROM library, with metadata, playlists, play counts and settings independent per PC. Share ROMs read-only when possible. Mapped drive letters must match on every machine. Cloud sync tools "are not substitutes for versioned backups." https://feedback.launchbox-app.com/help/articles/5942000-using-launchbox-with-nas-network-drives-cloud-sync-and-multiple
- A 2020 staff answer: running LaunchBox/Big Box from a network drive is unsupported, but ROMs on a network drive are fine. https://forums.launchbox-app.com/topic/69805-2-pcs-1-drive/ (forum, may be dated).

**Takeaway.** The LaunchBox "one install per PC, shared ROM share" model is what users get today without Coverly item 10, and it fragments metadata. Item 10 is the step past it: the ROMs can live anywhere, and the metadata has one owner.

### 1.6 Lightroom Classic

- Lightroom Classic refuses to open a catalog on a network volume. The catalog must be on a local or directly attached drive (USB/Thunderbolt). The photos themselves may be on a network drive. Previews must sit next to the catalog. https://community.adobe.com/t5/lightroom-classic-ideas/p-allow-catalog-to-be-stored-on-a-networked-drive/idc-p/14866900 · https://community.adobe.com/t5/lightroom-classic-discussions/lightroom-cannot-launch-with-this-catalog-it-is-either-on-a-network-volume-or-on-a-volume-on-which/m-p/15170097
- **Why:** forum regulars repeat that in 2007 Adobe engineer Dan Tull tested catalogs on a network drive, pulled the cable, saw corruption, and Adobe then blocked network catalogs. https://community.adobe.com/t5/lightroom-classic-ideas/p-allow-catalog-to-be-stored-on-a-networked-drive/idc-p/14866900 (forum lore, `[unverified]` as an official statement). The catalog is SQLite (general knowledge; it matches §1.13).
- The workaround users describe is copy local → work → copy back, i.e. a manual "move the main".

### 1.7 Calibre

- FAQ: "**Do not put your calibre library on a networked drive.**" "calibre libraries should never be shared between users." "if you accidentally run two copies of calibre on the same networked library, bad things will happen." Recommended: "**Run calibre on a single computer and access it via the Content server** or a Remote Desktop solution." https://manual.calibre-ebook.com/faq.html
- Content server: without authentication it runs **read-only** "so as to not allow anonymous users to make changes"; turn on username/password before exposing it to the internet; HTTPS recommended. https://manual.calibre-ebook.com/server.html

**Takeaway.** This is the closest single-app analogue to Coverly's plan: one desktop owns the database, and other machines get a server view. Read-only by default for anything not authenticated.

### 1.8 Kodi (shared MySQL/MariaDB library)

- Kodi can share its video and music library databases across devices by pointing each device's `advancedsettings.xml` at a MySQL/MariaDB server. The wiki covers sharing artwork, backup, upgrading, and portable devices. https://kodi.wiki/view/MySQL · https://kodi.wiki/view/MySQL/Setting_up_Kodi (my fetcher got 403; content from search snippets).
- Known constraints from the wiki and community: every device must run the **same major Kodi version** because the database schema is versioned; paths must be identical on every device (network paths, or path substitution); if the database server is down, the library is unavailable. `[unverified]` I could not load the pages to quote them.
- A Kodi forum post notes that "singular SQLite database files were never designed to be used by multiple users at the same time." https://forum.kodi.tv/showthread.php?tid=368968 (as quoted in a search result).

**Takeaway.** The shared-database path works only for enthusiasts who run a database server, and it brings version lockstep and identical paths. Coverly should not copy it, but it should copy the **version gate**: refuse to link instances with incompatible schemas.

### 1.9 Syncthing (P2P sync; identity and trust model)

- **Device ID = SHA-256 of the device's TLS certificate**, in a human-friendly encoding. All traffic is TLS 1.2/1.3. There is no login: at connection time the peer's certificate fingerprint is checked against the list of accepted devices. Local discovery broadcasts (IPv4) or multicasts (IPv6) the device ID and port every 30 s. Anyone who steals a device's keys and config can impersonate it, so revoke lost devices from the others. https://docs.syncthing.net/users/security.html
- **Introducer:** a device marked as introducer automatically adds the devices it shares folders with. Introducer status propagates; manually removed devices come back while the introducer is still marked as one; two devices should not introduce each other. https://docs.syncthing.net/users/introducer.html
- **Conflicts:** concurrent edits produce `<file>.sync-conflict-<date>-<time>-<modifiedBy>.<ext>`; the **older** modification is renamed and the newer keeps the name; conflict copies sync to every device. https://docs.syncthing.net/users/syncing.html

**Takeaways.** (a) Identity = key fingerprint, with an explicit allow-list and per-device removal. Coverly should do the same. (b) The introducer is effectively "the main computer vouches for new devices", which Coverly can make explicit: only the main computer approves new linked computers. (c) Conflict files are what you get with two-way sync. That is a reason to stay single-writer.

### 1.10 Resilio Sync

- Folders are shared by **keys**. A read-only key is derived from the read-write key, and there is an encrypted read-only variant for untrusted peers. During linking, the recipient finds the host using the key, they open a secure channel, and the host sends the real key over it. Peers on the same subnet try to connect over the LAN first. https://help.resilio.com/hc/en-us/articles/206767810-Key-structure-and-flow
- Encryption is on by default, with an option to turn it off for LAN transfers. https://www.resilio.com/docs/Resilio_Sync_Security_and_Privacy_Brief.pdf
- Changing the key on one peer is not propagated: the others keep syncing among themselves without it. https://help.resilio.com/hc/en-us/articles/206767810-Key-structure-and-flow

**Takeaway.** Capability levels (read-write vs read-only) per device are a cheap, understandable security model. Coverly can give each linked computer a role ("can change the library" vs "view only").

### 1.11 Roon (the best analogue for "the main computer")

- **Architecture:** Roon Server "manages your music and does the main processing" (the brain), **Control** is the app you use, and **Output** is where audio plays. All three can live on one Mac or PC; a headless server is controlled from another device. https://help.roonlabs.com/portal/en/kb/articles/architecture
- **Naming:** Roon dropped "Core" for "**Roon Server**" because "the word 'Core' was actually creating more confusion". The desktop app "will always run as a 'Remote'", and the server runs as a separate background process. https://help.roonlabs.com/portal/en/kb/articles/what-happened-to-the-core. This is a naming lesson for Coverly: use a plain word for the role.
- **One active server per licence.** The cloud tracks which machine is authorized. Moving it: install on the new machine, sign in, and click **Unauthorize** on the old one when prompted. If the old one is dead, you still unauthorize it from the new one; users report trouble when the old server crashed mid-update. https://community.roonlabs.com/t/trouble-moving-core-to-different-computer/238417 · https://community.roonlabs.com/t/unable-to-disconnect-old-roon-core-due-to-dysfunction-ref-ud0dch/313521 (community, including staff replies).
- **Official migration steps:** make sure both machines run the same Roon version and that the old one has finished importing → back up (USB or NAS) → on the new server's first launch choose "**Restore A Backup**" instead of logging in → fix storage locations → on the old machine back up again and then rename or delete the old database folder: "**You do not want the same database running on two machines.**" The database holds edits, playlists, favorites, history, login and settings. https://help.roonlabs.com/portal/en/kb/articles/migration
- Restore **before** connecting music folders, to avoid rescans. Restoring does not include music files. https://help.roonlabs.com/portal/en/kb/articles/restoring-from-a-backup (snippet).
- **Choosing the server on a client:** remotes show "Choose your Roon Core"; after about 60 s a help button lets you enter the IP manually. Users report that firewall and multicast problems are the usual cause of an empty list. https://community.roonlabs.com/t/roon-immediately-goes-to-choose-your-roon-core-on-launch/235449 · https://community.roonlabs.com/t/only-choose-your-roon-core-screen-visible-on-android-solved-firewall/46490 (community).

**Takeaways.** (1) One explicit main computer, changed only on purpose. (2) The move is **backup → restore on the new machine → retire the old database**, with a same-version precondition. (3) Clients show a "choose your main" screen with manual IP entry as fallback. (4) Allow taking over from a dead main computer (Roon does this through its cloud). Coverly needs a local equivalent: promote a linked computer from its latest backup or cache.

### 1.12 Home Assistant and Apple Music Home Sharing

- **Home Assistant:** backups exist to "restore a system or migrate your Home Assistant to new hardware". The new device restores a backup **during onboarding**. https://www.home-assistant.io/common-tasks/general/backups/ · https://yellow.home-assistant.io/guides/restore-backup. Users report restores that fail or hang on large backups, so verify the new system before wiping the old one. https://community.home-assistant.io/t/migrate-ha-to-new-system/166737 (community). This matches the Roon pattern: moving the main = restore a backup in the first-run wizard.
- **Apple Home Sharing:** up to **five computers** on the same home network, all signed in with the same Apple Account. You browse another computer's library and **import** items into your own (with a "items not in my library" view). https://support.apple.com/en-il/108958 · https://support.apple.com/guide/music/mus56cd6f5. This is a good model for "adopt" done item by item: show what is missing from my library and import it.

### 1.13 SQLite over a network (the technical root cause)

- SQLite on NFS/SMB shared by several machines: "Rely upon it at your (and your customers') peril." Network filesystems can reorder or lose writes, and locking and fsync vary by implementation; this "has led to database corruption". Recommended alternatives: a client/server database, or "**host the SQLite database in WAL mode on one machine** … with all reads and writes done locally on that machine" and a proxy that relays requests from remote clients. "SQLite is designed for situations where the data and application coexist on the same machine." https://www.sqlite.org/useovernet.html

**This is option 2 almost word for word, and it is what Coverly's main computer is.** It rules out "put the Coverly database on the NAS" as an official mode.

### 1.14 Patterns across these apps

| Question | What the field does | Sources |
|---|---|---|
| Who owns the database? | One process on one machine. Shared database files are refused or warned against. | SQLite, Calibre, Lightroom, LaunchBox, Playnite, Roon |
| How is the main computer chosen? | Explicitly at setup: you install "the server" (Roon, Plex, Jellyfin, RomM, Calibre content server). Never elected automatically in consumer apps. | Roon architecture, RomM docs |
| How is it moved? | Back up → restore on the new machine in its first-run flow → retire or unauthorize the old one. Same version required. | Roon migration, Home Assistant |
| How do clients find it? | LAN broadcast or multicast (GDM, UDP 7359, mDNS), plus manual IP entry as fallback. | Plex, Jellyfin, Roon |
| How do clients get trust? | Cloud account (Plex, Steam, Roon), a short pairing code → token (RomM), or a key fingerprint allow-list (Syncthing). | RomM, Syncthing |
| What happens when the main computer is off? | Clients cannot browse or change anything (Plex, Jellyfin, Roon, RomM, Calibre). Steam is the exception because its cloud is the authority. | as above |
| Merging two libraries | Mostly unsupported ("never combine two library folders", Playnite). Apple offers item-level import. | Playnite FAQ, Apple Home Sharing |
| Two-way sync | Produces conflict copies (Syncthing). | Syncthing |

---

## 2. Technical design options (Tauri 2 + Rust on a LAN)

### 2.1 Discovery

- **mDNS / DNS-SD** is the cross-platform standard. The Rust crate **`mdns-sd`** (0.23.x) is pure Rust with no async runtime required. It runs its daemon on one thread and talks over a `flume` channel (sync `recv()` or `recv_async()`). It supports browse, register, resolve and monitor, and handles name conflicts per RFC 6762 §9. It is multicast only. https://docs.rs/mdns-sd/latest/mdns_sd/
- Alternative: **iroh** (QUIC with key-addressed endpoints) has opt-in mDNS local discovery via the `discovery-local-network` feature. It would also bring relay and hole punching, which Coverly does not want (LAN only). https://docs.iroh.computer/connecting/local-discovery.md · https://docs.rs/crate/iroh/1.6.0
- Proposed service type: `_coverly._tcp` with TXT records: `lib` = library ID hash (not the library name, for privacy), `role=main|linked`, `proto` = protocol version, `fp` = short key fingerprint. Instance name = the computer's display name.
- **Always** offer "Connect by address…" (IP:port). Discovery fails across VLANs and guest Wi-Fi, and when multicast is filtered (Jellyfin and Roon users hit exactly this; §1.3, §1.11).

### 2.2 OS gates: firewall and macOS Local Network privacy

- **macOS 15+ Local Network privacy** (TN3179). It covers outgoing TCP to LAN addresses, UDP unicast send, any multicast or broadcast **send or receive**, `.local` resolution, and **all Bonjour register/browse/resolve**. *Accepting* incoming TCP and *receiving* incoming UDP unicast are **not** gated. The app needs `NSLocalNetworkUsageDescription` and `NSBonjourServices` (list `_coverly._tcp`). Exempt: launchd **daemons**, anything running as root, and Terminal/SSH tools. **launchd agents are not exempt.** An agent not installed via `SMAppService` should set `AssociatedBundleIdentifiers` so the prompt names the app. Very short-lived processes may fail to show the prompt (FB16131937). Tracking relies on the code signature and main-executable UUID, so ad-hoc-signed dev builds behave unreliably. The system may deny the first operation **before** the user answers, so retry. Since macOS 27.2 the Local Network list has +/- buttons, so a mistaken denial can be reset. https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy
- It is implemented as a Network Extension packet filter, not TCC; it does not replace a firewall. https://eclecticlight.co/2026/10/22/local-network-privacy-is-getting-better/
- **Windows Defender Firewall** blocks unsolicited inbound traffic until a rule allows it. Rules are per profile (domain / private / public), and you can allow an app on private but not public networks. Installers commonly add the rule. https://learn.microsoft.com/windows/security/operating-system-security/network-security/windows-firewall · https://learn.microsoft.com/windows/security/operating-system-security/network-security/windows-firewall/rules. **Recommendation:** the installer adds an inbound rule for Coverly scoped to the **Private** profile only. If the network is marked Public, explain why linking does not work ("Windows thinks this is a public network").
- **Linux:** firewalld blocks mDNS by default even with Avahi running; the fix is `firewall-cmd --permanent --add-service=mdns` (UDP 5353 to 224.0.0.251 / ff02::fb). https://docs.fedoraproject.org/az/fedora-server/services/mdns/ · https://sources.debian.org/src/firewalld/2.4.0-1/config/services/mdns.xml. Coverly also needs its TCP/UDP port open. Show a copyable command or script (that matches the owner's "scripts, not commands" preference) rather than changing the firewall silently. A possible conflict with a running Avahi on UDP 5353 when using `mdns-sd`: `[unverified]`, needs testing.

### 2.3 Pairing

Goal: the user should not have to type keys, and an attacker on the same Wi-Fi must not be able to slip in.

1. On the main computer: **Settings → Computers → "Link a computer"** shows a **short code** (6–8 digits or 2 words) and a QR code. The code is valid for **5 minutes, single use**, as RomM does: https://docs.romm.app/4.9.2/developers/client-api-tokens/
2. On the other computer: **"Join a library on this network"** lists the main computers found over mDNS (plus manual address entry). Pick one and type the code.
3. Both sides run a **PAKE** (SPAKE2) keyed by the code and bound to both certificate fingerprints, then exchange long-term public keys over the resulting key. An active attacker gets **one guess per attempt**, and eavesdroppers learn nothing. https://docs.rs/spake2/latest/spake2/ · https://www.rfc-editor.org/rfc/rfc9382.html
   - The `spake2` crate (0.4.0) has **no independent audit and is probably not constant-time** by its own README. That is acceptable for a 5-minute LAN pairing window with attempt limits, but note it in SECURITY.md. https://docs.rs/spake2/latest/spake2/
   - A simpler alternative without a PAKE: TOFU plus **both screens show the same 6-digit verification number** derived from both fingerprints, and the user confirms it matches (Bluetooth-style). Weaker against a careless user, and trivial to build. `[design opinion]`
4. Each side stores the other's **public key fingerprint** in an allow-list (Syncthing model: https://docs.syncthing.net/users/security.html). The main computer gives the device a **role**: "Can change the library" or "View only" (Resilio-style capability levels: https://help.resilio.com/hc/en-us/articles/206767810-Key-structure-and-flow).
5. **Rate-limit** code attempts (for example, 5 wrong codes → code invalidated).

### 2.4 Transport

- **Option A: HTTPS (or HTTP/2 + WebSocket) with self-signed certificates pinned at pairing.** rustls supports custom verification via `rustls::client::danger::ServerCertVerifier`. A pinning verifier must still verify the TLS 1.2/1.3 handshake signatures (`verify_tls12_signature` / `verify_tls13_signature`), or a copied certificate alone would pass. https://docs.rs/rustls/latest/rustls/client/danger/trait.ServerCertVerifier.html. Use **mutual TLS**, so both sides present their pinned certificates. Pros: easy to debug, and works with `axum`/`hyper` and `reqwest`. Cons: one TCP connection is slow for many large file streams unless you add multiple connections.
- **Option B: QUIC via `quinn`** (0.11.x, rustls-based, TLS 1.3, runtime-agnostic, streams plus datagrams). One connection carries many parallel streams (commands, events, and several file transfers) without head-of-line blocking. https://docs.rs/quinn/latest/quinn/. Cons: UDP is more often blocked by host firewalls, and debugging is harder.
- **Option C: iroh** (QUIC + key-addressed endpoints + mDNS) covers discovery, identity and transport in one crate, but its defaults lean toward relays and the internet. You would have to disable them for a LAN-only promise. https://docs.iroh.computer/connecting/local-discovery.md
- **Recommendation:** start with **A (mutual TLS over HTTPS/WebSocket)** on one fixed default port with fallback; add QUIC later only if transfer throughput demands it. Noise (`snow`) is possible, but TLS gives better tooling `[design opinion]`.
- **Protocol shape:** versioned JSON or CBOR RPC. Commands go to the main computer (`apply_plan`, `fill_art`, `organize`), events come back from it (job progress, library changes as a monotonic change log with a sequence number), and the file service runs on each agent (`list`, `stat`, `hash`, `read_range`, `write_temp`, `commit`, `delete_to_trash`).

### 2.5 Agent or background mode on each computer

- For the main computer to fill art or organize on a linked PC's disks, something must run on that PC. Options:
  1. **The Coverly app itself, kept running in the tray or menu bar** (simplest). With the **Tauri autostart plugin** it starts at login. On macOS it uses a `LaunchAgent` and can pass args such as `--background`. https://v2.tauri.app/plugin/autostart/. Note that a LaunchAgent **is subject to** Local Network privacy, so the user grants it once, and the agent must not exit right after a denied operation (FB16131937). https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy
  2. **A separate headless service** (a `coverly-agent` binary: a Windows service, macOS launchd daemon or Linux systemd unit). It survives logout, and a launchd daemon is exempt from the Local Network prompt. But it needs admin install, runs as root/SYSTEM, and makes permissions on user disks harder. Later phase.
- **Recommendation:** phase 1 uses the app with "Keep Coverly running in the background to share this computer's disks" (off by default, turned on during linking). Phase 2 or later adds an optional headless agent.

### 2.6 Remote file operations

- **The main computer plans and the linked computer executes locally.** Art fill and organize should run as jobs **on the computer that owns the disk**: the main computer sends the plan and the agent applies it with Coverly's existing job engine (pause, resume, undo) and streams progress. This avoids pushing every file over the network and reuses the "pause when the disk leaves" behaviour from TODO §3 (PR #70/#72). Downloaded art can be fetched by the agent directly from the source if it has internet, or relayed by the main computer `[design choice]`.
- **Moving games between computers** (the cross-computer version of §3.2 "move games between locations"):
  - Check free space first. Copy into a temporary name on the destination, verify a **hash per file** (BLAKE3 or SHA-256; reuse the content keys already used for duplicates), then rename atomically, then update the database on the main computer, and only then delete the source to the system trash (undoable).
  - **Resume:** copy in chunks with a per-file offset and a partial hash, kept in a job journal, so a sleep or disconnect resumes instead of restarting. That is the same promise Steam makes by falling back on disconnect: https://www.engadget.com/steam-now-allows-you-to-copy-games-to-steam-deck-and-other-pcs-over-a-local-network-174444502.html
  - Default **copy, not move**, as in TODO §3 ("Importar copia por defecto").
- **Integrity:** never mark a remote copy done until the hash matches. Never delete the source without a verified destination.

### 2.7 Remote locations that are offline

- Reuse the existing model: a disk on a linked computer is a location whose availability is **(computer reachable) AND (disk mounted on it)**. Its games stay in the list, greyed out and read-only, with the reason: "On «Salón-PC» — computer off" or "On «Salón-PC» — disk «WD 4TB» not connected". Cleanups refuse to run on it (TODO §3, already the rule for disks).
- The volume UUID stays the identity of the disk. The computer's key fingerprint becomes the identity of the computer, so a location key becomes (computer ID, volume UUID).
- **Wake:** optional Wake-on-LAN later. macOS has "Wake for network access" (Settings → Energy, or Battery → Options on laptops). https://support.apple.com/guide/mac-help/mchle41a6ccd/mac. Laptops on Wi-Fi often will not wake `[unverified in general]`, so do not promise it.
- **Sleep during jobs:** while the agent runs a job, it should hold a "prevent idle sleep" assertion (macOS IOPM assertion, Windows `SetThreadExecutionState`, Linux systemd-inhibit) and release it at the end `[general knowledge, unverified here]`.

### 2.8 Database authority

- **A single writer on the main computer.** Linked computers never write the library database. They send commands, and the main computer validates them, applies them in a transaction and appends to a change log (WAL mode, local disk: https://www.sqlite.org/useovernet.html).
- **Linked computers keep a read-only cache** (a local SQLite copy filled from the change log with a sequence cursor, plus cached cover thumbnails) so that browsing is fast and still works when the main computer is off.
- **When the main computer is off:** browsing the cached library, searching and viewing game details all work. Any change (edit metadata, collections, organize, art) is **disabled with a reason**. An offline edit queue is **not** recommended in phase 1: queued edits replayed later are conflict merging by another name (Syncthing conflict copies, §1.9). Possibly later: a small queue only for low-risk, last-writer-wins fields such as favourites and collections membership, `[design opinion]`.
- **Latency and large libraries:** the initial sync of a 50k-game library is a full snapshot (compressed database export or paged rows), then deltas by sequence. Thumbnails are fetched lazily and cached, and full art loads on demand. File listings of remote disks are produced by the agent and only diffs are sent `[design]`.

### 2.9 Version compatibility

- The handshake exchanges `app_version`, `protocol_version` and `schema_version`. Rule: **the protocol must match on the major version; the main computer's schema decides**. A linked computer that is older is told "Update Coverly on this computer to keep using the library" and drops to the read-only cache. A newer linked computer works if it speaks the main computer's protocol. Steam required both clients updated for remote download management (https://www.gamingonlinux.com/2026/04/steam-beta-adds-remote-downloads-management); Roon requires both on the latest version before migrating (https://help.roonlabs.com/portal/en/kb/articles/migration); Kodi's shared DB needs matching versions (§1.8, `[unverified]`).
- Coverly's updater should nudge every linked computer when the main computer updates `[design]`.

### 2.10 NAS / SMB as the simpler path

- **ROMs on a NAS share + Coverly on one computer** already works if the share is added as a location. It is the LaunchBox-recommended pattern (https://feedback.launchbox-app.com/help/articles/5942000-using-launchbox-with-nas-network-drives-cloud-sync-and-multiple). Item 10 should **not** remove that path. Coverly should recognize network shares as locations: the identity is server + share instead of a volume UUID `[needs check of how §3 identifies network volumes]`.
- **Putting Coverly's database on the NAS for several computers is not supported** (SQLite, Calibre, Lightroom; §1.6, §1.7, §1.13). If the database path is on a network volume, warn and refuse, as Lightroom does.

---

## 3. Security and privacy

- **LAN only by default.** No cloud relay, no port forwarding, no UPnP. Listen only on private-range interfaces (RFC 1918, link-local, ULA). Jellyfin's docs also say discovery "should not be exposed externally". https://jellyfin.org/docs/general/post-install/networking/. Off until the user links a computer (Steam LAN transfers are opt-in per device and need both sides: https://www.engadget.com/steam-now-allows-you-to-copy-games-to-steam-deck-and-other-pcs-over-a-local-network-174444502.html).
- **Identity = key pair per install**, generated locally. The private key is stored in the OS keychain (Keychain, Credential Manager, Secret Service) where possible, otherwise in a 0600 file. Syncthing's warning applies: whoever copies the key plus config can impersonate the device. https://docs.syncthing.net/users/security.html
- **Revoke:** the main computer has a "Computers" list with last seen, role and "Unlink". Unlinking removes the fingerprint from the allow-list and closes connections immediately. A linked computer can also "Leave this library", which keeps its local cache as a read-only export or deletes it (user choice).
- **What a compromised linked computer could do:**
  - With the role "can change the library": rename, move or **delete** files on any connected location of any computer through organize plans, and overwrite metadata. Mitigations: destructive operations go to the **trash of the computer that owns the disk**, never permanent deletion over the network. Every remote command is logged in the main computer's history with the device name, and is undoable. An optional "Ask on the main computer before other computers delete or move files" `[design]`.
  - With "view only": read the library list and file names (privacy leak) and download files that the agent exposes. Mitigation: the agent serves file bytes only for jobs the main computer authorized (a job token), not arbitrary paths. Paths are confined to registered locations (no `..` and no symlink escape).
  - **Eavesdropper on the Wi-Fi:** sees mDNS adverts (computer name, that Coverly is running). The TXT record should not include the library name or game counts. Traffic is encrypted. Syncthing documents the same discovery leak: https://docs.syncthing.net/users/security.html
- **Console keys, licence files, BIOS, firmware:**
  - Current policy (TODO §2 "Claves aportadas por el usuario"): Coverly identifies games **without keys**. A possible future "use your own keys" mode is off by default, uses keys only in memory, and keys "Nunca se incluyen, descargan, enlazan, copian ni registran".
  - **Recommendation:** the network protocol has a **hard deny-list**: files recognised as keys or licence material (`prod.keys`, `title.keys`, `keys.txt`, `*.keys`, console key or ticket stores, and BIOS/firmware sets if Coverly ever classifies them) are **never sent over the network by Coverly**, not by sync, not by adoption, and not by art jobs. They are referenced **by name only** (e.g. "this computer has a key file configured: yes/no").
  - **Policy question for the owner (flagged):** when the user **moves their own game folder** between their own computers and that folder contains such a file (e.g. inside `Extras/`), does Coverly (a) skip the file and say so (**safe default**), (b) copy it as an ordinary user file because it is the user's own move of their own files, or (c) ask each time? Also: the "use your own keys" mode, if built, would be configured **per computer** and never copied from the main computer. This needs a legal review per TODO §2.
- **Updates and supply chain:** pairing must not work across different build channels without a warning, and an unsigned build should not be able to pair with a signed main computer `[design opinion]`.

---

## 4. Recommendation for Coverly

### 4.1 Role names

| Role | Spanish (UI) | English (UI) | Notes |
|---|---|---|---|
| The computer that owns the library database | **Equipo principal** («Principal») | **Main computer** («Main») | Roon moved from "Core" to "Server" because "Core" confused people (https://help.roonlabs.com/portal/en/kb/articles/what-happened-to-the-core). Avoid "servidor", "núcleo" and "maestro". |
| Any other computer joined to it | **Equipo enlazado** | **Linked computer** | Its disks become locations of the one library. |
| Disk of a linked computer | **Ubicación de {equipo}** («WD 4TB · en Salón-PC») | **Location on {computer}** | Same location concept as §3. |
| A separate library being merged | **Adoptar biblioteca** | **Adopt library** | One-off merge into the main library, undoable. |
| Pairing action | **Enlazar un equipo** / **Unirse a una biblioteca de la red** | **Link a computer** / **Join a library on this network** | |
| Permission levels | **Puede cambiar la biblioteca** / **Solo ver** | **Can change the library** / **View only** | Resilio-style. |
| Background mode | **Compartir los discos de este equipo en segundo plano** | **Share this computer's disks in the background** | |

### 4.2 Phased scope

**Must (phase 1, the minimum that keeps "una sola biblioteca"):**
1. Identity per install (key pair), mDNS advert plus "connect by address", and pairing with a 5-minute single-use code and PAKE (or verification-number TOFU), with allow-list, roles and unlink.
2. Linked computer = client of the main computer: full library browsing from a read-only cache plus live updates, and commands sent to the main computer.
3. Disks of linked computers registered as **remote locations** (computer + volume UUID). Online and offline status: "computer off" and "disk not connected" are distinct reasons.
4. Run jobs (art fill, organize, verify) **on the computer that owns the disk**, planned from any computer, with progress, pause/resume and undo. The same "pause the moment it disappears / never auto-resume" rules as PR #70/#72.
5. **The main computer is off:** a read-only cache on linked computers, with a clear banner: «La biblioteca está en {Mac-Estudio}, que está apagado. Puedes mirar, pero no cambiar nada.»
6. **Change the main computer** (handover flow, §4.3), plus "promote from backup" when the old one is dead.
7. Version gate in the handshake.
8. Network deny-list for key and licence files (§3).

**Should (phase 2):**
1. **Adopt a library** from another computer (§4.5).
2. **Move or copy games between computers** with space check, per-file hash verification, resume and undo (extends §3.2).
3. Optional headless agent (service or daemon) that runs without login.
4. Storage screen (§3.2) showing each computer's locations grouped by computer.
5. Per-device approval for destructive remote operations.

**Later:**
1. Handhelds and devices (block 4) plugged into a **linked** computer appear as devices of the library and can be synced from the main computer.
2. Wake-on-LAN for the computer that owns a needed disk.
3. A small offline edit queue for low-risk fields (favourites, collections).
4. QUIC transport for throughput.
5. Read-only "view only" companion (e.g. a phone browser view) `[out of scope idea]`.

### 4.3 How to choose and change the main computer

- **Choosing:** the first Coverly install that creates a library is the main computer. A second computer that finds a main computer on the network during first-run gets three choices: «Unirse a la biblioteca de {equipo}» / «Adoptar mi biblioteca en la suya» (if it already has one) / «Seguir con una biblioteca separada en este equipo» (allowed but discouraged: two libraries).
- **Changing (handover)** from Settings → Computers → «Hacer principal a este equipo», started on either side:
  1. Preconditions: both computers online, same Coverly version (Roon rule: https://help.roonlabs.com/portal/en/kb/articles/migration), no job running (or jobs paused and listed).
  2. The old main computer **freezes writes** (read-only banner everywhere) and makes a **full backup** of the database, art cache and settings (excluding any key material) with a checksum.
  3. The backup streams to the new main computer, is verified, restored and opened.
  4. The new main computer starts advertising `role=main` with a **new epoch number**. Linked computers verify that the new main computer is signed into the same library (library ID plus a handover certificate signed by the old main computer's key) and reconnect automatically.
  5. The old main computer becomes a linked computer and **keeps its old database as a dated backup, not opened** ("You do not want the same database running on two machines": https://help.roonlabs.com/portal/en/kb/articles/migration).
  6. Undo window: «Volver a hacer principal a {anterior}» is a reverse handover, available while no new changes have been made, or always via backup restore.
- **Dead main computer (cannot do the handover):** on a linked computer choose «El equipo principal no volverá» → choose a backup (a Coverly backup file, or the local read-only cache marked "may be missing the last changes made at {time}") → promote with a **new epoch**. If the old main computer ever comes back with a lower epoch, it sees a newer main computer, refuses to serve as main, and offers to become linked. Its newer-than-backup changes are offered for **adoption** (§4.5), not silently merged. This is the local equivalent of Roon's "Unauthorize the old Core" (https://community.roonlabs.com/t/unable-to-disconnect-old-roon-core-due-to-dysfunction-ref-ud0dch/313521).
- **Backups:** the main computer makes scheduled backups (e.g. daily, keep N) and can **replicate the latest backup to each linked computer**, so a dead main computer is recoverable. This is the main reason linked computers keep more than a cache `[design]`.

### 4.4 What the user sees on a linked computer

- The **same library UI** (the same unified view, collections and details) with a small header chip: «Biblioteca de {Mac-Estudio} · conectada» / «… · sin conexión (solo lectura)».
- **Locations** grouped by computer: «Este equipo», «Mac-Estudio (principal)», «Salón-PC». Games on another computer's disk can be browsed and organized (jobs run there), but cannot be **opened or played locally** unless copied here. Show «Copiar a este equipo» (phase 2).
- Settings that belong to the library (organize profile, art sources, collections) are **edited on the main computer** and shown read-only elsewhere, or edited remotely with role «Puede cambiar la biblioteca».
- Per-computer settings stay local: theme and layout, which local disks are shared, background mode, and in future any user key file path.

### 4.5 Adopting a library

The goal is to merge another computer's existing Coverly library into the main library **once**, after which that computer becomes a linked computer.

1. **Preview, not action** (Apple Home Sharing's "items not in my library" view: https://support.apple.com/guide/music/mus56cd6f5). The main computer reads the other library (read-only) and shows: new games · same game already in the main library (with the location of each copy) · conflicts in metadata or collections.
2. **Identity rules:**
   - Every game has a **stable game ID** (UUID created once, never derived from a path). Adoption keeps the adopted library's IDs as **aliases**, so history and undo entries still resolve.
   - **Same game = same content key** (the existing duplicate detection by hash / serial / title ID, TODO §1.5/§3), never the name. Same content on two computers → **one game with two copies** (two locations). That is not a duplicate to delete; the duplicates screen can later suggest freeing space.
   - Different revisions or regions stay separate games grouped as versions (TODO §2.1).
3. **Metadata conflicts:**
   - **Manual edits win over scraped data** on either side (the TODO already says corrections must survive rescans).
   - Both sides manually edited the same field → **ask**, with a default of the **main library's value** and the other value kept in the field history. Avoid a silent "newest wins": clocks on home PCs disagree, and Syncthing-style newest-wins only works because it keeps the loser as a conflict copy (https://docs.syncthing.net/users/syncing.html).
   - Scraped vs scraped → keep the main computer's value; refresh later.
   - Art choices (TODO §3 "la elección no se pierda"): a manual choice wins; if both chose, ask.
4. **Collections:** union by name. Same name on both sides → merge members (union) and keep the main computer's order, with an optional «Mantener separadas» that renames the incoming one «{nombre} ({equipo})». Smart collections: keep the main computer's rule; if the rules differ, import the other as «{nombre} ({equipo})».
5. **Player state** (played, rating, playtime): played = OR, playtime = max (or sum if sessions are distinct), rating = ask on difference, defaulting to the main computer's value `[design opinion]`.
6. **Files do not move during adoption.** The other computer's disks simply become locations. Moving or copying files is a separate, later action (§3.2 / phase 2).
7. **Undo:** adoption is one job in the history with a full **pre-adoption backup** of the main database. «Deshacer adopción» restores it and returns the other computer to its own library, untouched, because adoption only **read** it. The other computer keeps its old database archived (not open) until the user deletes it, following Playnite's "replace, never combine folders" logic (https://api.playnite.link/docs/manual/gettingStarted/helpAndTroubleshooting/faq.html).

### 4.6 Relation to other items

- **§3 (library, locations):** item 10 extends the location key from (volume UUID) to (computer ID, volume UUID) and adds the "computer off" status. Nothing in the §3 decisions changes. The "one location per disk" decision (TODO §3.2, per Miguel, Steam-like) applies per computer.
- **§3.2 (storage):** the Storage screen groups locations by computer. "Move games between locations" becomes "between locations, possibly on another computer", with hash verification, resume and undo. Build §3.2's local move first, then extend it over the network.
- **§4 (devices and handhelds):** a handheld SD plugged into **any** linked computer should appear as a device of the one library (identity by volume UUID or USB serial, already planned). Sync runs on the computer it is plugged into, planned from any computer. Do this after phase 1.
- **§5 (saves):** saves may live on several computers; save sync across computers is a separate, harder problem (two-way, conflicts). Leave it out of item 10 except "show where saves are".
- **§8 (integrations: SGDB keys and accounts):** API keys and accounts belong to the main computer. Art jobs on a linked computer either use the main computer as a proxy, or the main computer sends a **job-scoped** credential. Never copy the raw API key to linked computers by default `[design opinion]`.
- **The planned "Exportar / importar la biblioteca y su base de datos" (§3 tasks)** is the same machinery as the handover backup and adoption reading, so build it first.

### 4.7 Dependencies and rough order

1. §3 export/import of the library database (backup format with checksum) → also used for handover and adoption.
2. Stable game IDs and content keys confirmed in the schema (check that §3 PR #67 already gives every game a UUID; `[check codebase]`).
3. Identity and pairing (keys, mDNS, code, allow-list, roles, unlink). Firewall rules in the installers, macOS plist keys.
4. Read-only client: snapshot and change log, cache, chip and banner, version gate.
5. Remote locations: agent file service, mount monitor reporting over the network, greyed-out states.
6. Remote jobs: art fill, organize and verify executed by the owning computer.
7. Handover, backup replication and promote-from-backup.
8. (Phase 2) Adoption → cross-computer move/copy (after §3.2 local move) → headless agent.
9. (Later) Block 4 devices on linked computers, Wake-on-LAN.

---

## 5. Open questions for the owner (each with a safe default)

1. **When the main computer is off, can linked computers make any change at all?** Safe default: **no, read-only**, with a banner. Later perhaps favourites and collections only.
2. **Who may link a new computer?** Safe default: **only from the main computer** (shows the code), and new computers start as **«Solo ver»**. The owner upgrades them to «Puede cambiar la biblioteca».
3. **Can a linked computer delete or move files on another computer's disk?** Safe default: **yes for «Puede cambiar» computers, but always to that computer's trash, logged and undoable**; optional "ask on the main computer first".
4. **Key and licence files inside a game folder when moving between computers.** Safe default: **skip them and say so**; never send key material over the network. Needs a decision plus the legal review already required in TODO §2.
5. **Background mode at login on linked computers?** Safe default: **off**, proposed during linking with a clear explanation; tray/menu-bar icon visible while active.
6. **Promote a linked computer when the main computer is dead, using its cache (possibly missing recent changes)?** Safe default: **allowed only with explicit confirmation showing the snapshot time**; prefer a real backup if one exists.
7. **Should the main computer replicate its backups to linked computers?** Safe default: **yes, the latest backup only**, excluding any key material, with a size shown.
8. **Merge conflicts when adopting: ask per field, or "main always wins"?** Safe default: **manual edits win over scraped; if both manual → main wins and the other is kept in history**, with a one-screen review before applying.
9. **Allow two separate libraries on the same network (not linked)?** Safe default: **allowed but discouraged**; first-run offers «Unirse» or «Adoptar» first.
10. **Listen on Wi-Fi networks Windows marks as Public?** Safe default: **no**; explain how to mark the network Private.
11. **Pairing UX: code + PAKE, or verification number (TOFU)?** Safe default: **code + PAKE** (stronger, RomM-like UX), with the verification number shown as well for transparency.
12. **Will a phone or tablet ever be a client?** Safe default: **out of scope for item 10**; keep the protocol versioned so it could be added.
13. **Port:** fixed default (e.g. one high TCP port) with automatic fallback? Safe default: **fixed default, configurable**, because firewalls and manual-address entry need a predictable port.

---

## Sources (all URLs cited above)

- Steam: https://www.engadget.com/steam-now-allows-you-to-copy-games-to-steam-deck-and-other-pcs-over-a-local-network-174444502.html · https://www.pcgamer.com/steam-game-transfer-over-local-network · https://www.pocket-lint.com/how-to-transfer-pc-games-to-your-steam-deck/ · https://www.tomshardware.com/how-to/enable-steam-local-network-game-transfer · https://help.steampowered.com/en/faqs/view/46BD-6BA8-B012-CE43 · https://help.steampowered.com/faqs/view/1025-BD94-12FC-3409 · https://www.pocketgamer.biz/steam-app-sees-major-updates-including-remote-downloads · https://www.gamingonlinux.com/2026/04/steam-beta-adds-remote-downloads-management
- RomM: https://docs.romm.app/4.9.2/developers/api-authentication/ · https://docs.romm.app/4.9.2/developers/client-api-tokens/ · https://docs.romm.app/5.0.0/developers/client-api-tokens/ · https://docs.romm.app/4.9.0/ecosystem/first-party-apps/ · https://docs.romm.app/3.2.0/developers/device-sync-protocol/
- Plex / Jellyfin: https://support.plex.tv/articles/201543147-what-network-ports-do-i-need-to-allow-through-my-firewall/ · https://support.plex.tv/articles/200430283-network/ · https://support.plex.tv/articles/200890058-authentication-for-local-network-access/ · https://forums.plex.tv/t/cant-claim-server-from-different-subnet/717725 · https://forums.plex.tv/t/new-plex-install-now-cannot-find-server-config/827307 · https://jellyfin.org/docs/general/post-install/networking/ · https://forum.jellyfin.org/t-jellyfin-auto-discovery-on-docker-bridge-network?pid=70564
- Playnite: https://api.playnite.link/docs/manual/gettingStarted/helpAndTroubleshooting/faq.html · https://playnite.link/forum/thread-378-newpost.html · https://github.com/andrew-codes/playnite-web
- LaunchBox: https://feedback.launchbox-app.com/help/articles/5942000-using-launchbox-with-nas-network-drives-cloud-sync-and-multiple · https://forums.launchbox-app.com/topic/69805-2-pcs-1-drive/
- Lightroom Classic: https://community.adobe.com/t5/lightroom-classic-ideas/p-allow-catalog-to-be-stored-on-a-networked-drive/idc-p/14866900 · https://community.adobe.com/t5/lightroom-classic-discussions/lightroom-cannot-launch-with-this-catalog-it-is-either-on-a-network-volume-or-on-a-volume-on-which/m-p/15170097
- Calibre: https://manual.calibre-ebook.com/faq.html · https://manual.calibre-ebook.com/server.html
- Kodi: https://kodi.wiki/view/MySQL · https://kodi.wiki/view/MySQL/Setting_up_Kodi · https://forum.kodi.tv/showthread.php?tid=368968
- Syncthing: https://docs.syncthing.net/users/security.html · https://docs.syncthing.net/users/introducer.html · https://docs.syncthing.net/users/syncing.html
- Resilio: https://help.resilio.com/hc/en-us/articles/206767810-Key-structure-and-flow · https://www.resilio.com/docs/Resilio_Sync_Security_and_Privacy_Brief.pdf
- Roon: https://help.roonlabs.com/portal/en/kb/articles/architecture · https://help.roonlabs.com/portal/en/kb/articles/what-happened-to-the-core · https://help.roonlabs.com/portal/en/kb/articles/migration · https://help.roonlabs.com/portal/en/kb/articles/restoring-from-a-backup · https://community.roonlabs.com/t/trouble-moving-core-to-different-computer/238417 · https://community.roonlabs.com/t/unable-to-disconnect-old-roon-core-due-to-dysfunction-ref-ud0dch/313521 · https://community.roonlabs.com/t/roon-immediately-goes-to-choose-your-roon-core-on-launch/235449 · https://community.roonlabs.com/t/only-choose-your-roon-core-screen-visible-on-android-solved-firewall/46490
- Home Assistant: https://www.home-assistant.io/common-tasks/general/backups/ · https://yellow.home-assistant.io/guides/restore-backup · https://community.home-assistant.io/t/migrate-ha-to-new-system/166737
- Apple: https://support.apple.com/en-il/108958 · https://support.apple.com/guide/music/mus56cd6f5 · https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy · https://support.apple.com/guide/mac-help/mchle41a6ccd/mac · https://eclecticlight.co/2026/10/22/local-network-privacy-is-getting-better/
- SQLite: https://www.sqlite.org/useovernet.html
- Rust crates and protocols: https://docs.rs/mdns-sd/latest/mdns_sd/ · https://docs.rs/spake2/latest/spake2/ · https://www.rfc-editor.org/rfc/rfc9382.html · https://docs.rs/rustls/latest/rustls/client/danger/trait.ServerCertVerifier.html · https://docs.rs/quinn/latest/quinn/ · https://docs.iroh.computer/connecting/local-discovery.md · https://docs.rs/crate/iroh/1.6.0 · https://v2.tauri.app/plugin/autostart/
- Firewalls: https://learn.microsoft.com/windows/security/operating-system-security/network-security/windows-firewall · https://learn.microsoft.com/windows/security/operating-system-security/network-security/windows-firewall/rules · https://docs.fedoraproject.org/az/fedora-server/services/mdns/ · https://sources.debian.org/src/firewalld/2.4.0-1/config/services/mdns.xml
