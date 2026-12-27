# Integrations, privacy and safety

[Coverly ROMs](../../README.md) › Integrations, privacy and safety · **English** · [Español](integrations.es.md)

## Integrations

Coverly works without any account. Settings → Integrations is where you add
the optional ones, and turn the online services on or off:

| Service               | What it adds                                              | What it needs                                                                                           |
| --------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| libretro              | Covers, screenshots, title screens and logos              | Nothing; on by default                                                                                  |
| SteamGridDB           | Community covers in Fill, and the votes behind Popularity | Your own API key, from [SteamGridDB's API page](https://www.steamgriddb.com/profile/preferences/api)    |
| ScreenScraper         | Identifying files by hash when organising                 | A free account, from [ScreenScraper's sign-up page](https://www.screenscraper.fr/membreinscription.php) |
| RetroAchievements     | Each game's achievements and the ones you have earned     | Your user name and web API key, from [your settings page](https://retroachievements.org/settings)       |
| Switch name catalogue | Switch game names, publisher and date from the title ID   | Nothing; it stays off until you turn it on                                                              |
| GameTDB               | Names, covers, 3D boxes and discs for Wii, GameCube, Wii U, 3DS, DS and PS3 | Nothing; off until you turn it on, and slow: one request every 30 seconds |
| Wikidata              | The exact SteamGridDB game, title, publisher and date from the ID inside a Switch, PS3, PS4, PS5 or Vita game | Nothing; on by default, and you can turn it off |
| x360db                | Name, studio and genres of Xbox 360 games                 | Nothing; on by default, and you can turn it off |
| Coverly updates       | Checks GitHub for a new version of Coverly ROMs           | Nothing; turn it off in Settings → General                                                              |

ScreenScraper also needs a credential of the app, which the published versions
carry since 0.6.4: you only add your account. If you build Coverly yourself,
its card shows "Not available".

**Getting a key.** "How to get the key" on each card opens the service's own
account page, never a third-party site. SteamGridDB: sign in with Steam, open
Preferences › API, generate a key and paste it into the card. ScreenScraper:
create a free account and enter its user name and password. Then press
**Test connection**: the card says whether it works, whether the key is
wrong, whether you are offline or the service is down and, for
ScreenScraper (in builds that include it), how much of the daily quota is
used.

**How they are doing.** «Integrations» is in the status bar of the library, at
the foot of the start screen and at the top of Organize. It shows an icon and
how many services need your attention; point at it to read the sentence. Open it
to see which one does not answer, since when, what you miss meanwhile and what to
do. Everything there is what Coverly saw while it worked, with its time: opening
it asks nobody, and nothing is checked at launch or on a timer. A missing key
shows after Coverly first reads the keychain, as when you open Fill. **Check now**
makes one small request to each service that is on, set up and can be checked
(ScreenScraper has its own test, on its card), and does not ask the same one again
for a minute.

**What is sent.** Each card says it. SteamGridDB gets the name of the game
being looked up and your key; ScreenScraper gets the file name, its size, its
hashes, the serial inside it and the system, with your account, over HTTPS (never the full path or
the file contents); RetroAchievements gets each game's
hash, your user id and your key (never your files, tags or notes); Wikidata gets the Switch title
IDs and PlayStation Store IDs of your games, in groups; GameTDB sees the ID of
the game whose image is asked for, and GitHub the title ID when x360db is on
(never file names, paths or hashes); the Switch catalogue and the update check download public
files and send nothing from your library, except the eShop icons (requested one
game at a time) and the online fallback (the missing title ID) when you turn
them on.

**Where keys are kept.** In the OS keychain: Keychain on macOS, Credential
Manager on Windows and the Secret Service (GNOME Keyring or KWallet) on Linux.
A saved key is never shown again, not in the app, the logs, the settings
export or the CLI; they only say whether one is set. "Forget credentials"
deletes it from the keychain, and turning a service off keeps it for later.

**From the command line.** `coverly integrations` uses the same list and the
same keychain entries as the app:

```bash
coverly integrations list                          # every service, on or off, and which keys are set
coverly integrations set steamgriddb               # asks for the key, without showing what you type
coverly integrations set steamgriddb --from-env COVERLY_SGDB_KEY  # or reads it from a variable
coverly integrations set screenscraper --field user
coverly integrations set screenscraper --field password
coverly integrations set retroachievements-api-key  # the web API key first
coverly integrations set retroachievements-user     # then your user name
coverly integrations test steamgriddb              # one request with the saved key
coverly integrations test libretro                 # one request, no key
coverly integrations forget steamgriddb            # asks first; --yes without a terminal
```

`set` never takes the secret as an argument, so it does not end up in your
shell history; type it at the hidden prompt, pipe it in, or name a variable
with `--from-env`. The flags and exit codes are under
[Command line](command-line.md).

## Privacy and safety

- **No telemetry, no account.** The app only talks to the art sources you
  enable, to the services you set up in Settings → Integrations, to the Switch
  name catalogue if you turn it on and, unless you turn it off, to the update
  check. Each integration card says what it sends.
- **No console keys.** Coverly never reads, asks for, downloads or ships
  them; key and licence files on the card are left untouched.
- **Images are re-encoded** before they are written, so they carry no metadata.
- **Your keys stay in the OS keychain.** The SteamGridDB key is sent only to
  SteamGridDB, as an `Authorization: Bearer` header, and the ScreenScraper
  account only to ScreenScraper, and the RetroAchievements key only to
  RetroAchievements. Nothing shows a saved key again, and logs
  only say whether one is set. Settings, their export and their import never
  carry a key or a password, and `coverly integrations` never prints one.
  Opening Settings or the list of services sends nothing; "Test connection"
  makes one request when you press it, and "Check now" one to each service.
- **The audit only reads.** Fill, organise and duplicates write nothing until
  you apply, never outside the library root, and every job can be undone.
  Duplicates are moved aside or to the Trash, never deleted.
- **Backups and job logs** go to the app's data folder, not to the SD card.
- **No ROMs, BIOS files or game art** ship with Coverly ROMs.
