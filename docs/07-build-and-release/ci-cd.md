# CI/CD

> **TL;DR.** `ci.yml` is the pull-request gate: frontend lint, typecheck, format, tests and a production build on ubuntu, and Rust `fmt`, `clippy` and the workspace tests on Linux, Windows and macOS. A pull request runs what its change needs; `main` and `release/**` always run everything. It builds no installer, reads no secret and publishes nothing. `release.yml` (on a version tag) builds every platform into a **draft** release signed with the project's minisign key, and `release-channels.yml` (on publish) moves the beta channel's manifest. The owner's procedure is [RELEASING.md](../../RELEASING.md); the design is [ADR-0011](../adr/0011-release-pipeline-and-update-key.md).

## Workflows that exist

| Workflow | File | Trigger | Signs? | Publishes? |
|---|---|---|---|---|
| **CI** | `.github/workflows/ci.yml` | `pull_request`, `push` → `main` and `release/**`, `workflow_dispatch` | No | No |
| **Release** | `.github/workflows/release.yml` | `push` of a tag `vX.Y.Z` or `vX.Y.Z-*` | Yes: a throwaway key in `app`, the real key only in `finalize` | A **draft** release (a person publishes it) |
| **Release channels** | `.github/workflows/release-channels.yml` | `release: published` | No | Replaces `latest.json` on the `channel-beta` prerelease (forward only) |

A new commit on a pull request cancels the run of the previous one. Runs of `main` and `release/**` are never cancelled halfway; one that is waiting gives its place to a newer one, which has its changes too. The workflow has `permissions: contents: read` and checks out with `persist-credentials: false`. Every third-party action is pinned to a full commit SHA (with the tag as a comment), the same pins Pluryprint uses.

A pull request takes from 20 to 30 minutes, with the queue; `main` and `release/**` take longer. The measures, why it is built this way and what was left out: [ci-speed.md](./ci-speed.md).

## What each run checks

The `plan` job ([`scripts/ci/plan.sh`](../../scripts/ci/plan.sh)) looks at the files that changed. A path that it does not know asks for everything.

| Run | Frontend | Linux | Windows and macOS |
|---|---|---|---|
| PR, only documents (`docs/**`, `*.md` in the root, `.github/*.md`) | Everything | The Rust tests that read documents: `release_pipeline` and `bundle_resources` | — |
| PR, only the web interface (`src/**`, `locales/**`, `design/**`, its settings) | Everything | fmt, clippy and every Rust test | — |
| PR, anything else | Everything | fmt, clippy, every Rust test, copies on disks | clippy, copies on disks and every Rust test but the ones of the list below |
| `main`, `release/**`, or started by hand | Everything | Everything | Everything |

**The tests that a pull request runs only on Linux** are in one list, with the reason of each one: [`.config/nextest.toml`](../../.config/nextest.toml), profile `pr`. They are six programs of some 340: damaged archives, the 7z parser, and times with many games. A new test file runs on the three systems unless someone adds it there. `scripts/ci/check-test-lists.py` runs in each plan: it fails if a name of the list does not exist or has code for one system, and if a Rust test that is not in the documents job names a document of the repository.

**Before publishing**, everything must have passed on the three systems for the commit of the tag. It runs by itself on `main` and on each `release/**` branch, which are where tags come from, so nobody has to remember to start it. `release.yml` does not check it; the runbook does ([RELEASING.md §4](../../RELEASING.md#4-cutting-a-release)).

## `ci.yml` job by job

All of them are blocking. `result` is the answer of the whole run: it fails if any job failed or was cancelled, and accepts the ones that the plan left out.

| Job | Runs on | What it does |
|---|---|---|
| `plan` | Linux | Says what the run has to check; checks the lists of tests |
| `frontend` | Linux | Node 24 and the pnpm of `package.json`. `pnpm install --frozen-lockfile --ignore-scripts`, then `tokens:check`, `lint`, `typecheck`, `format:check` and `build` |
| `frontend-tests` | Linux | `pnpm test` (Vitest) |
| `documents` | Linux | Only when nothing but documents changed: the two Rust tests that read them |
| `backend` | Linux, macOS | `cargo fmt` (Linux), `cargo clippy --workspace --all-targets -- -D warnings`, and the tests with cargo-nextest |
| `windows-clippy` | Windows | The same clippy |
| `windows-build` | Windows | Builds the tests once and hands them over as a workflow artifact of one day, which `result` empties |
| `windows-tests` | Windows, 2 machines | Runs half of the tests each. In a pull request the temporary folder is on `D:` (if it is NTFS), which is faster; the full set keeps the one of the system, on `C:` |
| `disks` | 1 Linux, 3 Windows, 2 macOS | Builds `devices_images` and runs it on each format of disk ([the table](../04-architecture/devices.md#the-formats-of-a-disk)), one after another, as root on Linux and as administrator on Windows, where the disks are made and pulled out. One format that fails does not stop the others, and the page of the run says how each one ended. One of macOS runs `card_file_dmg` and `covers_dmg` too |
| `result` | Linux | The answer of the run |

Notes:

- `coverly-core` and `coverly-cli` deal with paths, letter case and hidden files, and the app ships on the three systems: that is why the Rust tests run on each one.
- Linux needs the Tauri 2 system libraries (`libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf build-essential libssl-dev libxdo-dev`).
- `mkdir -p dist`: `tauri::generate_context!` needs `frontendDist` (`../dist`) to exist. The Rust checks do not need the real bundle.
- Rust is the stable one of `rustup`. cargo-nextest comes from its official release, checked against a SHA-256 ([`install-nextest.sh`](../../scripts/ci/install-nextest.sh)).
- The cache holds only the crates of others, built for that version of Rust and that `Cargo.lock`. Only `main` saves it.

## `release.yml` job by job

Top-level `permissions: {}`; each job asks for what it needs. `concurrency: release-<ref>` without cancelling, so a tag's run is never cut in half. Every action is pinned to a full SHA. Only `draft` and `finalize` hold `contents: write`, and neither compiles third-party code; the build jobs are read-only and hand their files to `finalize` as workflow artifacts (ADR-0011).

| Job | Needs | Runs on | Permissions | Secrets | What it does |
|---|---|---|---|---|---|
| `guard` | — | ubuntu-latest | `contents: read` | reads whether `TAURI_SIGNING_PRIVATE_KEY` is set | Refuses a missing secret, a private repository, `updater.pub` still `UNSET`, versions that disagree (`scripts/bump-version.sh --check`), a tag ≠ `Cargo.toml`, or no `## [X.Y.Z]` in `CHANGELOG.md`. |
| `draft` | guard | ubuntu-latest | `contents: write` | `GITHUB_TOKEN` | Runs only `gh`. Creates the draft (prerelease for a `-pre` tag) with `.github/release-notes.md`, or reuses the draft on a re-run; refuses an already published tag. |
| `app` | guard | macos-latest twice (Apple silicon `--target aarch64-apple-darwin`; Intel cross-compiled with `--target x86_64-apple-darwin`), windows-latest (x64), windows-11-arm (ARM64, native), ubuntu-22.04, ubuntu-22.04-arm | `contents: read` | none | On `windows-11-arm`, first checks the toolchain (installs rustup after checking its SHA-256; fails with `::error::` if `clang` is missing), then, on a stable tag, step `netfx` tries to enable .NET Framework 3.5 for WiX (DISM, `continue-on-error`, at most 10 minutes) and sets `outputs.ok`. Generates a throwaway updater key and a `--config` overlay with its public half (`tauri build` decodes `plugins.updater.pubkey`, which is only a marker in the repo), runs `pnpm tauri build` (`--bundles nsis` on Windows for a prerelease tag, and on Windows ARM64 unless `steps.netfx.outputs.ok` is `true`; if the ARM64 build with the `.msi` still fails, it is retried with `--bundles nsis`), flattens the bundles under Tauri's own names (spaces replaced; the macOS `.app.tar.gz` gets the version and the matrix's `tauri_arch`, `aarch64` or `x64`; the throwaway `.sig` files stay behind) and uploads them as the workflow artifact `app-<os>-<arch>`. Release names are chosen in `finalize`, not here. |
| `cli` | guard | the same 6 targets (the Windows ARM64 one on windows-11-arm after the same rustup and `clang` check) | `contents: read` | none | `cargo build --release --locked -p coverly-cli`, staged as `coverly-<version>-<os>-<arch>[.exe]` workflow artifacts (`cli-<os>-<arch>`). |
| `finalize` | draft, app, cli | ubuntu-latest | `contents: write` | the two signing secrets, in one step | Compiles nothing. Downloads the `app-*` and `cli-*` workflow artifacts, each into its own folder; `release_tools.py stage-builds` checks that the run holds exactly the 12 expected artifacts, each with only its own platform's Tauri or Cargo names for this version, and copies every file under its release name (`Coverly-ROMs_<version>_mac_arm.dmg`, `coverly_<version>_windows_arm.exe`, …; spec `docs/superpowers/specs/2026-10-26-release-names.md` §4); signs every update artifact (`release_tools.py updater-artifacts`) and CLI binary with `tauri signer sign --app-version`; writes `latest.json` with `release_tools.py updater-manifest` and `add-cli`, then `check-manifest` (12 required keys: six `<os>-<arch>` and six `cli-<os>-<arch>`, signatures bound to the version; the keys are the ones installed copies already ask for, only the urls carry the release names); `minisign -V` of every file against the committed `updater.pub` and a tampered copy that must fail; `SHA256SUMS` over every file (the `.dmg`, `.msi` and `.deb` included; a stable release must have the x64 `.msi`, the ARM64 one is optional and the job summary says whether it is there); uploads the bundles, their `.sig` files, the CLI binaries, `latest.json` and `SHA256SUMS` to the draft. |

macOS is signed ad hoc (`signingIdentity: "-"`) and Windows installers are not Authenticode-signed (ADR-0008); the release notes explain "Open Anyway" and "Run anyway".

## `release-channels.yml`

Runs when a release is published (drafts and `channel-beta` itself are ignored). One job, `beta-pointer`, with `contents: write`: it downloads the published release's `latest.json`, checks it with `release_tools.py check-manifest` (the same 12 keys, signed version), creates the `channel-beta` prerelease the first time (`--latest=false`), and replaces its `latest.json` only when the new version is higher (`release_tools.py semver-gt`). Stable needs no workflow: `releases/latest` is GitHub's newest published non-prerelease.

## The release helper

`scripts/release/release_tools.py` (Python 3.9+ standard library, run with `python3 -I`) holds every rule the workflows depend on — `semver-gt`, `semver-check`, `stage-builds`, `updater-artifacts`, `updater-manifest`, `check-manifest`, `add-cli`, `pubkey`, and `list-artifacts`/`resign-manifest` for recovery — so `src-tauri/tests/release_pipeline.rs` tests them on a developer machine, together with workflow invariants (pins, permissions, which job sees the secrets) and the docs this page links.

## Running the same checks locally

`make check` runs the same gates, without writing. It uses `cargo test`, which needs nothing installed and runs every test of this system; CI uses cargo-nextest, which runs the same ones at the same time. The copies on disk images are apart ([devices.md](../04-architecture/devices.md#the-formats-of-a-disk)):

```bash
pnpm lint && pnpm typecheck && pnpm format:check && pnpm test
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## What CI does not run (yet)

| Check | Status |
|---|---|
| Installers / bundles (`pnpm tauri build`) | Only in `release.yml`, on a tag; locally `make build` (no update artifacts) or RELEASING.md §7 |
| Dependency audits (`pnpm audit`, `cargo audit`) | Not in CI yet |
| Coverage (`pnpm test:coverage`) | Local only |
