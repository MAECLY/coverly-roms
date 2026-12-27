//! Release invariants (M7): one version source, the bump script, and (Task 10)
//! the release workflows and their Python helper.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(repo().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn workspace_version(cargo_toml: &str) -> String {
    let v: toml::Value = toml::from_str(cargo_toml).unwrap();
    v["workspace"]["package"]["version"]
        .as_str()
        .unwrap()
        .to_string()
}

fn lock_version(lock: &str, name: &str) -> Option<String> {
    let v: toml::Value = toml::from_str(lock).unwrap();
    v["package"].as_array()?.iter().find_map(|p| {
        (p["name"].as_str() == Some(name)).then(|| p["version"].as_str().unwrap().to_string())
    })
}

#[test]
fn version_sources_agree() {
    let ws = workspace_version(&read("Cargo.toml"));
    assert_eq!(
        ws,
        env!("CARGO_PKG_VERSION"),
        "src-tauri inherits the workspace version"
    );
    let pkg: serde_json::Value = serde_json::from_str(&read("package.json")).unwrap();
    assert_eq!(
        pkg["version"],
        ws.as_str(),
        "package.json: run scripts/bump-version.sh"
    );
    let conf: serde_json::Value = serde_json::from_str(&read("src-tauri/tauri.conf.json")).unwrap();
    assert!(
        conf.get("version").is_none(),
        "tauri.conf.json must not pin a version: Cargo.toml is the only source"
    );
    for manifest in [
        "crates/coverly-core/Cargo.toml",
        "crates/coverly-cli/Cargo.toml",
        "src-tauri/Cargo.toml",
    ] {
        assert!(
            read(manifest).contains("version.workspace = true"),
            "{manifest}"
        );
    }
    let lock = read("Cargo.lock");
    for name in ["coverly-core", "coverly-cli", "coverly-roms"] {
        assert_eq!(
            lock_version(&lock, name).as_deref(),
            Some(ws.as_str()),
            "Cargo.lock {name}"
        );
    }
}

#[test]
fn changelog_follows_keep_a_changelog() {
    let log = read("CHANGELOG.md");
    assert!(log.starts_with("# Changelog"));
    assert!(log.contains("https://keepachangelog.com/en/1.1.0/"));
    assert!(log.contains("## [Unreleased]"));
}

/// The script tests run `bash` and `python3`: never on Windows (its `bash`
/// may be WSL's, which cannot see this checkout), and only where bash finds
/// a python3.
fn scripts_runnable() -> bool {
    !cfg!(windows)
        && Command::new("bash")
            .args(["-c", "command -v python3"])
            .output()
            .is_ok_and(|o| o.status.success())
}

fn bash() -> Option<&'static str> {
    scripts_runnable().then_some("bash")
}

/// A scratch checkout with just the files the script edits.
fn scratch_checkout() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for rel in ["Cargo.toml", "package.json", "Cargo.lock"] {
        std::fs::copy(repo().join(rel), dir.path().join(rel)).unwrap();
    }
    dir
}

#[test]
fn bump_version_writes_every_source_and_check_agrees() {
    let Some(bash) = bash() else {
        eprintln!("no bash with python3 here (or Windows); bump-version.sh not exercised");
        return;
    };
    let dir = scratch_checkout();
    let script = repo().join("scripts/bump-version.sh");
    let ok = Command::new(bash)
        .arg(&script)
        .args(["--root"])
        .arg(dir.path())
        .arg("1.2.3-beta.4")
        .status()
        .unwrap();
    assert!(ok.success());
    let cargo = std::fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
    assert_eq!(workspace_version(&cargo), "1.2.3-beta.4");
    let pkg: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("package.json")).unwrap())
            .unwrap();
    assert_eq!(pkg["version"], "1.2.3-beta.4");
    let lock = std::fs::read_to_string(dir.path().join("Cargo.lock")).unwrap();
    for name in ["coverly-core", "coverly-cli", "coverly-roms"] {
        assert_eq!(
            lock_version(&lock, name).as_deref(),
            Some("1.2.3-beta.4"),
            "{name}"
        );
    }
    let check = Command::new(bash)
        .arg(&script)
        .args(["--root"])
        .arg(dir.path())
        .arg("--check")
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
}

#[test]
fn bump_version_refuses_a_non_semver_and_check_catches_drift() {
    let Some(bash) = bash() else { return };
    let dir = scratch_checkout();
    let script = repo().join("scripts/bump-version.sh");
    for bad in ["v1.2.3", "1.2", "1.2.3+build"] {
        let st = Command::new(bash)
            .arg(&script)
            .arg("--root")
            .arg(dir.path())
            .arg(bad)
            .status()
            .unwrap();
        assert_eq!(st.code(), Some(2), "{bad}");
    }
    let pkg_path = dir.path().join("package.json");
    let text = std::fs::read_to_string(&pkg_path).unwrap();
    std::fs::write(
        &pkg_path,
        text.replacen("\"version\": \"", "\"version\": \"9", 1),
    )
    .unwrap();
    let check = Command::new(bash)
        .arg(&script)
        .arg("--root")
        .arg(dir.path())
        .arg("--check")
        .output()
        .unwrap();
    assert_eq!(check.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&check.stderr).contains("disagree"));
}

fn python() -> Option<&'static str> {
    scripts_runnable().then_some("python3")
}

fn tool(args: &[&str]) -> std::process::Output {
    Command::new(python().unwrap())
        .arg("-I")
        .arg(repo().join("scripts/release/release_tools.py"))
        .args(args)
        .output()
        .unwrap()
}

/// A job key line: exactly two spaces of indent, then `name:`.
fn is_job_key(line: &str) -> bool {
    line.starts_with("  ")
        && !line.starts_with("   ")
        && line.trim_end().ends_with(':')
        && !line.trim_start().starts_with('#')
}

/// The text of job `name` in a workflow (its key line up to the next job key).
fn job(workflow: &str, name: &str) -> String {
    let key = format!("  {name}:");
    let mut lines = workflow.lines().skip_while(|l| l.trim_end() != key);
    let first = lines.next().unwrap_or_else(|| panic!("no job {name}"));
    let mut out = vec![first];
    out.extend(lines.take_while(|l| !is_job_key(l)));
    out.join("\n")
}

/// Every job key of a workflow, in order.
fn job_names(workflow: &str) -> Vec<String> {
    workflow
        .lines()
        .skip_while(|l| l.trim_end() != "jobs:")
        .skip(1)
        .filter(|l| is_job_key(l))
        .map(|l| l.trim().trim_end_matches(':').to_string())
        .collect()
}

#[test]
fn only_draft_and_finalize_can_write_and_neither_builds_third_party_code() {
    let wf = read(".github/workflows/release.yml");
    let names = job_names(&wf);
    assert_eq!(names, ["guard", "draft", "app", "cli", "finalize"]);
    for name in &names {
        let j = job(&wf, name);
        let writes = j.contains("contents: write");
        assert_eq!(
            writes,
            name == "draft" || name == "finalize",
            "{name}: only draft and finalize hold contents: write"
        );
        if !writes {
            assert!(j.contains("contents: read"), "{name}");
        }
    }
    // The jobs that compile (crates, build scripts, npm packages) are
    // read-only and hand their files over as workflow artifacts.
    let app = job(&wf, "app");
    assert!(app.contains(
        "pnpm tauri build $ARGS $bundles --config \"$RUNNER_TEMP/updater-overlay.json\""
    ));
    assert!(app.contains("actions/upload-artifact@"));
    assert!(app.contains("name: app-${{ matrix.slug }}"));
    assert!(
        !wf.contains("tauri-action"),
        "no job uploads to the draft while it builds"
    );
    assert!(!wf.contains("releaseId") && !wf.contains("tagName"));
    assert!(job(&wf, "cli").contains("actions/upload-artifact@"));
    // draft only runs gh; finalize compiles nothing and uploads.
    let draft = job(&wf, "draft");
    for needle in ["pnpm", "cargo", "npm", "rustup", "setup-node", "tauri"] {
        assert!(!draft.contains(needle), "draft runs {needle}");
    }
    let finalize = job(&wf, "finalize");
    for needle in [
        "cargo",
        "tauri build",
        "rustup",
        "apt-get install -y --no-install-recommends",
    ] {
        assert!(!finalize.contains(needle), "finalize runs {needle}");
    }
    assert!(finalize.contains("actions/download-artifact@") && finalize.contains("stage-builds"));
    assert!(finalize.contains("updater-manifest") && finalize.contains("add-cli"));
    assert!(finalize.contains("gh release upload"));
    assert!(
        !wf.contains("universal-apple-darwin"),
        "no universal build any more"
    );
    for needle in [
        "--target aarch64-apple-darwin",
        "--target x86_64-apple-darwin",
        "platform: windows-11-arm",
        "ubuntu-22.04-arm",
    ] {
        assert!(wf.contains(needle), "{needle}");
    }
    let app = job(&wf, "app");
    assert_eq!(app.matches("slug: ").count(), 6, "six app builds");
    for slug in [
        "darwin-aarch64",
        "darwin-x86_64",
        "windows-x86_64",
        "windows-aarch64",
        "linux-x86_64",
        "linux-aarch64",
    ] {
        assert!(app.contains(&format!("slug: {slug}\n")), "{slug}");
    }
    let cli = job(&wf, "cli");
    assert_eq!(cli.matches("target: ").count(), 6, "six CLI builds");
    assert!(cli.contains("target: aarch64-pc-windows-msvc"));
}

/// The `run: |` script of the step named `step` in `job_text`, dedented.
fn step_script(job_text: &str, step: &str) -> String {
    let mut lines = job_text
        .lines()
        .skip_while(|l| !l.contains(&format!("name: {step}")))
        .skip_while(|l| l.trim() != "run: |")
        .skip(1)
        .peekable();
    let indent = lines
        .peek()
        .map(|l| l.len() - l.trim_start().len())
        .expect("a run block");
    lines
        .take_while(|l| l.trim().is_empty() || l.len() - l.trim_start().len() >= indent)
        .map(|l| l.get(indent..).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_app_job_stages_bundles_that_finalize_can_map() {
    if !scripts_runnable() {
        return;
    }
    let script = step_script(
        &job(&read(".github/workflows/release.yml"), "app"),
        "Stage the bundles for finalize",
    );
    // What `tauri build` leaves on each runner, the artifact it becomes and
    // the matrix tauri_arch.
    type Runner<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);
    let runners: [Runner; 3] = [
        (
            "app-darwin-aarch64",
            "aarch64",
            &[
                ("target/aarch64-apple-darwin/release/bundle/macos/Coverly ROMs.app.tar.gz", "mac"),
                ("target/aarch64-apple-darwin/release/bundle/macos/Coverly ROMs.app.tar.gz.sig", "throwaway"),
                ("target/aarch64-apple-darwin/release/bundle/macos/Coverly ROMs.app/Contents/Info.plist", "x"),
                ("target/aarch64-apple-darwin/release/bundle/dmg/Coverly ROMs_0.3.0_aarch64.dmg", "dmg"),
            ],
        ),
        (
            "app-darwin-x86_64",
            "x64",
            &[
                ("target/x86_64-apple-darwin/release/bundle/macos/Coverly ROMs.app.tar.gz", "mac"),
                ("target/x86_64-apple-darwin/release/bundle/dmg/Coverly ROMs_0.3.0_x64.dmg", "dmg"),
            ],
        ),
        (
            "app-windows-aarch64",
            "",
            &[
                ("target/release/bundle/nsis/Coverly ROMs_0.3.0_arm64-setup.exe", "nsis"),
                ("target/release/bundle/nsis/Coverly ROMs_0.3.0_arm64-setup.exe.sig", "throwaway"),
                ("target/release/bundle/msi/Coverly ROMs_0.3.0_arm64_en-US.msi", "msi"),
            ],
        ),
    ];
    let root = tempfile::tempdir().unwrap();
    // The rest of the release, as stage-builds expects it.
    downloaded_builds(&root.path().join("downloads"), "0.3.0", true);
    for (artifact, tauri_arch, files) in runners {
        let d = root.path().join(artifact.replace("app-", "runner-"));
        for (rel, body) in files {
            // Component by component, never slash text (Windows CI leg).
            let mut p = d.clone();
            for part in rel.split('/') {
                p.push(part);
            }
            write_pinned(&p, body.as_bytes());
        }
        let out = Command::new("bash")
            .arg("-c")
            .arg(&script)
            .current_dir(&d)
            .env("GITHUB_REF_NAME", "v0.3.0")
            .env("TAURI_ARCH", tauri_arch)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{artifact}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        // The staged folder replaces that artifact's fixture.
        let dl = root.path().join("downloads").join(artifact);
        std::fs::remove_dir_all(&dl).unwrap();
        std::fs::rename(d.join("staged"), &dl).unwrap();
    }
    assert_eq!(
        listing(&root.path().join("downloads").join("app-darwin-x86_64")),
        [
            "Coverly.ROMs_0.3.0_x64.app.tar.gz",
            "Coverly.ROMs_0.3.0_x64.dmg"
        ],
        "no throwaway .sig, no spaces, the macOS archive versioned with its arch"
    );
    let out = stage_builds(root.path(), "0.3.0");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        listing(&root.path().join("bundles")),
        release_files("0.3.0", true).0
    );

    // An ARM64 runner without .NET Framework 3.5 leaves no .msi: staged
    // and accepted all the same.
    let d = root.path().join("runner-windows-aarch64-nsis");
    let mut p = d.clone();
    for part in "target/release/bundle/nsis/Coverly ROMs_0.3.0_arm64-setup.exe".split('/') {
        p.push(part);
    }
    write_pinned(&p, b"nsis");
    let out = Command::new("bash")
        .arg("-c")
        .arg(&script)
        .current_dir(&d)
        .env("GITHUB_REF_NAME", "v0.3.0")
        .env("TAURI_ARCH", "")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        listing(&d.join("staged")),
        ["Coverly.ROMs_0.3.0_arm64-setup.exe"]
    );
    let dl = root.path().join("downloads").join("app-windows-aarch64");
    std::fs::remove_dir_all(&dl).unwrap();
    std::fs::rename(d.join("staged"), &dl).unwrap();
    std::fs::remove_dir_all(root.path().join("bundles")).unwrap();
    std::fs::remove_dir_all(root.path().join("cli")).unwrap();
    let out = stage_builds(root.path(), "0.3.0");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut expected = release_files("0.3.0", true).0;
    expected.retain(|n| !n.ends_with("_windows_arm.msi"));
    assert_eq!(listing(&root.path().join("bundles")), expected);
}

#[test]
fn the_app_job_refuses_a_macos_archive_without_tauri_arch() {
    if !scripts_runnable() {
        return;
    }
    let script = step_script(
        &job(&read(".github/workflows/release.yml"), "app"),
        "Stage the bundles for finalize",
    );
    let dir = tempfile::tempdir().unwrap();
    let mut p = dir.path().to_path_buf();
    for part in
        "target/aarch64-apple-darwin/release/bundle/macos/Coverly ROMs.app.tar.gz".split('/')
    {
        p.push(part);
    }
    write_pinned(&p, b"mac");
    let out = Command::new("bash")
        .arg("-c")
        .arg(&script)
        .current_dir(dir.path())
        .env("GITHUB_REF_NAME", "v0.3.0")
        .env("TAURI_ARCH", "")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("no tauri_arch"));
}

#[test]
fn every_action_is_pinned_and_checkouts_keep_no_credentials() {
    for name in ["release.yml", "release-channels.yml", "ci.yml"] {
        let wf = read(&format!(".github/workflows/{name}"));
        for line in wf.lines().filter(|l| {
            l.trim_start().starts_with("- uses:") || l.trim_start().starts_with("uses:")
        }) {
            let r = line.split("uses:").nth(1).unwrap().trim();
            let sha = r
                .split('@')
                .nth(1)
                .unwrap_or("")
                .split_whitespace()
                .next()
                .unwrap_or("");
            assert!(
                sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit()),
                "{name}: {line}"
            );
        }
        assert_eq!(
            wf.matches("actions/checkout@").count(),
            wf.matches("persist-credentials: false").count(),
            "{name}"
        );
    }
}

#[test]
fn the_real_signing_key_reaches_only_the_finalize_sign_step() {
    let wf = read(".github/workflows/release.yml");
    assert_eq!(
        wf.matches("secrets.TAURI_SIGNING_PRIVATE_KEY }}").count(),
        1,
        "only the finalize sign step (guard checks `!= ''`, not the value)"
    );
    let finalize = job(&wf, "finalize");
    assert!(finalize.contains("secrets.TAURI_SIGNING_PRIVATE_KEY }}"));
    assert!(finalize.contains("secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}"));
    assert!(!finalize.contains("tauri build") && !finalize.contains("cargo build"));
    for name in ["app", "cli"] {
        assert!(!job(&wf, name).contains("secrets.TAURI_SIGNING"), "{name}");
    }
    assert!(
        job(&wf, "app").contains("signer generate"),
        "the build signs with a throwaway key"
    );
    assert!(
        job(&wf, "app").contains("--config \"$RUNNER_TEMP/updater-overlay.json\""),
        "tauri build decodes plugins.updater.pubkey: overlay the throwaway public key"
    );
    assert!(wf.contains("permissions: {}"));
}

#[test]
fn guard_refuses_what_the_updater_would_reject() {
    let guard = job(&read(".github/workflows/release.yml"), "guard");
    for needle in [
        "TAURI_SIGNING_PRIVATE_KEY",
        "bump-version.sh",
        "CHANGELOG.md",
        "updater.pub",
        "private",
    ] {
        assert!(guard.contains(needle), "guard does not check {needle}");
    }
}

#[test]
fn finalize_requires_every_platform_and_writes_sha256sums() {
    let finalize = job(&read(".github/workflows/release.yml"), "finalize");
    for key in [
        "darwin-aarch64",
        "darwin-x86_64",
        "windows-x86_64",
        "windows-aarch64",
        "linux-x86_64",
        "linux-aarch64",
        "cli-darwin-aarch64",
        "cli-darwin-x86_64",
        "cli-windows-x86_64",
        "cli-windows-aarch64",
        "cli-linux-x86_64",
        "cli-linux-aarch64",
    ] {
        assert!(finalize.contains(&format!("--require {key}")), "{key}");
    }
    assert!(finalize.contains("--app-version"));
    assert!(finalize.contains("--signed-version"));
    assert!(finalize.contains("SHA256SUMS"));
    assert!(
        finalize.contains("cp bundles/* cli/* all/"),
        "SHA256SUMS covers every asset, the .dmg, .msi and .deb included"
    );
    for kind in ["dmg", "deb", "AppImage"] {
        assert!(finalize.contains(&format!("'\\.{kind}'")), "{kind}");
    }
    // The x64 .msi on a stable release; the ARM64 one is optional.
    assert!(finalize.contains("'_windows_x64\\.msi'"));
    assert!(finalize.contains("minisign -V"));
    assert!(finalize.contains("tampered"));
}

/// The `--require` keys of a workflow text, sorted.
fn required_keys(text: &str) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut keys: Vec<String> = words
        .windows(2)
        .filter(|w| w[0] == "--require")
        .map(|w| w[1].trim_end_matches('\\').to_string())
        .collect();
    keys.sort();
    keys
}

#[test]
fn release_channels_require_the_same_keys_as_finalize() {
    let finalize = required_keys(&job(&read(".github/workflows/release.yml"), "finalize"));
    assert_eq!(finalize.len(), 12);
    assert_eq!(
        required_keys(&read(".github/workflows/release-channels.yml")),
        finalize
    );
}

#[test]
fn the_windows_arm_jobs_check_their_toolchain_without_secrets() {
    let wf = read(".github/workflows/release.yml");
    for name in ["app", "cli"] {
        let j = job(&wf, name);
        let step: String = j
            .lines()
            .skip_while(|l| !l.contains("name: Windows ARM64 toolchain"))
            .take_while(|l| !l.contains("name: Rust toolchain"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !step.is_empty(),
            "{name}: no Windows ARM64 toolchain step before Rust toolchain"
        );
        assert!(
            step.contains("if: matrix.platform == 'windows-11-arm'"),
            "{name}"
        );
        assert!(
            step.contains(
                "static.rust-lang.org/rustup/dist/aarch64-pc-windows-msvc/rustup-init.exe"
            ),
            "{name}"
        );
        assert!(
            step.contains(".sha256") && step.contains("Get-FileHash"),
            "{name}: rustup-init is checked"
        );
        assert!(
            step.contains("::error::clang is not installed on this runner"),
            "{name}"
        );
        assert!(
            !step.contains("secrets."),
            "{name}: the toolchain step sees no secret"
        );
        assert!(!step.contains("uses:"), "{name}: no third-party action");
    }
    assert!(!job(&wf, "cli").contains("NDP\\v3.5"));
}

/// The text of the step named `step` in `job_text`, up to the next step.
fn step_text(job_text: &str, step: &str) -> String {
    let mut lines = job_text
        .lines()
        .skip_while(|l| !l.contains(&format!("name: {step}")));
    let first = lines.next().expect("the step");
    std::iter::once(first)
        .chain(lines.take_while(|l| !l.trim_start().starts_with("- ")))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_windows_arm_msi_is_best_effort_on_dotnet_3_5() {
    let app = job(&read(".github/workflows/release.yml"), "app");
    // The toolchain check no longer fails the build over .NET 3.5.
    let toolchain = step_text(&app, "Windows ARM64 toolchain");
    assert!(!toolchain.contains("NDP\\v3.5"), "{toolchain}");
    // A separate step tries to enable it, bounded, and never fails the job.
    let netfx = step_text(&app, "Windows ARM64 .NET Framework 3.5");
    for needle in [
        "id: netfx",
        // Only a stable tag builds the .msi, so only it needs .NET 3.5.
        "if: matrix.platform == 'windows-11-arm' && !contains(github.ref_name, '-')",
        "continue-on-error: true",
        "timeout-minutes: 15",
        "/FeatureName:NetFx3",
        "/NoRestart",
        "WaitForExit(600000)",
        "NDP\\v3.5",
        "GITHUB_OUTPUT",
    ] {
        assert!(netfx.contains(needle), "netfx step lacks {needle}");
    }
    assert!(!netfx.contains("secrets."), "the netfx step sees no secret");
    assert!(!netfx.contains("uses:"), "no third-party action");
    assert!(
        !netfx.contains("exit 1"),
        "a missing .NET 3.5 is not an error"
    );
    // The build reads its outcome.
    let build = step_text(&app, "Build the bundles");
    assert!(build.contains("NETFX_OK: ${{ steps.netfx.outputs.ok }}"));
    assert!(build.contains("PLATFORM: ${{ matrix.platform }}"));
}

/// The rows of a job's `matrix.include`, each as its `key: value` pairs in
/// order (block rows `- name: …` and flow rows `- { … }` alike), quotes
/// dropped.
fn matrix_rows(job_text: &str) -> Vec<Vec<(String, String)>> {
    let body: Vec<&str> = job_text
        .lines()
        .skip_while(|l| l.trim() != "include:")
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with("runs-on:") && l.trim() != "steps:")
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect();
    let text = body.join("\n");
    text.split("\n          - ")
        .map(|row| {
            row.trim()
                .trim_start_matches("- ")
                .trim_matches(|c| c == '{' || c == '}' || char::is_whitespace(c))
                .split(['\n', ','])
                .map(str::trim)
                .filter(|kv| !kv.is_empty() && *kv != "}")
                .map(|kv| {
                    let (k, v) = kv.split_once(':').unwrap_or_else(|| panic!("{kv}"));
                    (
                        k.trim().to_string(),
                        v.trim().trim_matches('\'').to_string(),
                    )
                })
                .collect()
        })
        .collect()
}

fn pick(row: &[(String, String)], keys: &[&str]) -> Vec<String> {
    keys.iter()
        .map(|k| {
            row.iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| panic!("row without {k}: {row:?}"))
        })
        .collect()
}

#[test]
fn every_build_runs_on_its_own_runner_and_names_its_artifact_for_stage_builds() {
    let wf = read(".github/workflows/release.yml");
    // slug (artifact app-<slug>), runner, rustup targets, tauri args and the
    // token Tauri puts in that build's .dmg.
    let app: Vec<Vec<String>> = matrix_rows(&job(&wf, "app"))
        .iter()
        .map(|r| pick(r, &["slug", "platform", "targets", "args", "tauri_arch"]))
        .collect();
    let row = |v: [&str; 5]| v.map(String::from).to_vec();
    assert_eq!(
        app,
        [
            row([
                "darwin-aarch64",
                "macos-latest",
                "aarch64-apple-darwin",
                "--target aarch64-apple-darwin",
                "aarch64"
            ]),
            row([
                "darwin-x86_64",
                "macos-latest",
                "x86_64-apple-darwin",
                "--target x86_64-apple-darwin",
                "x64"
            ]),
            row([
                "windows-x86_64",
                "windows-latest",
                "x86_64-pc-windows-msvc",
                "",
                ""
            ]),
            row([
                "windows-aarch64",
                "windows-11-arm",
                "aarch64-pc-windows-msvc",
                "",
                ""
            ]),
            row([
                "linux-x86_64",
                "ubuntu-22.04",
                "x86_64-unknown-linux-gnu",
                "",
                ""
            ]),
            row([
                "linux-aarch64",
                "ubuntu-22.04-arm",
                "aarch64-unknown-linux-gnu",
                "",
                ""
            ]),
        ]
    );
    // os-arch is the artifact (cli-<os>-<arch>) and the binary name that
    // stage-builds checks against the target.
    let cli: Vec<Vec<String>> = matrix_rows(&job(&wf, "cli"))
        .iter()
        .map(|r| pick(r, &["platform", "target", "os", "arch"]))
        .collect();
    let row = |v: [&str; 4]| v.map(String::from).to_vec();
    assert_eq!(
        cli,
        [
            row(["macos-latest", "aarch64-apple-darwin", "darwin", "aarch64"]),
            row(["macos-latest", "x86_64-apple-darwin", "darwin", "x86_64"]),
            row([
                "windows-latest",
                "x86_64-pc-windows-msvc",
                "windows",
                "x86_64"
            ]),
            row([
                "windows-11-arm",
                "aarch64-pc-windows-msvc",
                "windows",
                "aarch64"
            ]),
            row([
                "ubuntu-22.04",
                "x86_64-unknown-linux-gnu",
                "linux",
                "x86_64"
            ]),
            row([
                "ubuntu-22.04-arm",
                "aarch64-unknown-linux-gnu",
                "linux",
                "aarch64"
            ]),
        ]
    );
}

#[test]
fn the_beta_channel_tag_is_the_one_the_app_reads() {
    let wf = read(".github/workflows/release-channels.yml");
    assert!(wf.contains(&format!("BETA_TAG: {}", coverly_core::update::BETA_TAG)));
    assert!(wf.contains("semver-gt"));
}

#[test]
fn bundle_targets_and_macos_signing() {
    let conf: serde_json::Value = serde_json::from_str(&read("src-tauri/tauri.conf.json")).unwrap();
    let targets: Vec<&str> = conf["bundle"]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t.as_str())
        .collect();
    for t in ["app", "dmg", "nsis", "msi", "appimage", "deb"] {
        assert!(targets.contains(&t), "{t}");
    }
    assert_eq!(
        conf["bundle"]["macOS"]["signingIdentity"], "-",
        "ad hoc: an unsigned arm64 app does not launch on Apple silicon"
    );
}

#[test]
fn release_notes_explain_gatekeeper_and_smartscreen_in_en_and_es() {
    let notes = read(".github/release-notes.md");
    for needle in [
        "Open Anyway",
        "Abrir igualmente",
        "Run anyway",
        "Ejecutar de todas formas",
        "SHA256SUMS",
        "<version>",
        "<versión>",
        "## English",
        "## Español",
        // The app bundle's name has a space: the command only works quoted.
        "xattr -rd com.apple.quarantine \"/Applications/Coverly ROMs.app\"",
        "«Windows protegió su PC»",
        "libwebkit2gtk-4.1-0",
        // The names stage-builds publishes (spec §4), in both languages.
        "Coverly-ROMs_<version>_mac_arm.dmg",
        "Coverly-ROMs_<version>_mac_intel.dmg",
        "Coverly-ROMs_<version>_windows_x64-setup.exe",
        "Coverly-ROMs_<version>_windows_arm-setup.exe",
        "Coverly-ROMs_<version>_linux_arm.AppImage",
        "Coverly-ROMs_<versión>_mac_arm.dmg",
        "Coverly-ROMs_<versión>_windows_x64-setup.exe",
        "Coverly-ROMs_<versión>_windows_arm-setup.exe",
        "coverly_<version>_<system>",
        "coverly_<versión>_<sistema>",
        "Windows 11 (ARM64)",
        "\"Chip\" means Apple silicon",
        "«Chip» es Apple silicon",
        "xattr -d com.apple.quarantine coverly_<version>_mac_arm",
    ] {
        assert!(notes.contains(needle), "{needle}");
    }
    for old in [
        "Coverly.ROMs_",
        "_universal",
        "_amd64",
        "_x64_en-US",
        "coverly-<",
    ] {
        assert!(!notes.contains(old), "old release name left: {old}");
    }
    assert!(!notes.contains("Coverly ROMs_<"), "use the uploaded names");
    assert!(!notes.contains('!'), "brand voice: no exclamation marks");
}

/// Every app name in a language's section of the release notes, with its
/// version placeholder replaced by `0.2.0`, read up to the closing backtick.
fn app_names_in(section: &str, placeholder: &str) -> Vec<String> {
    section
        .match_indices("Coverly-ROMs_")
        .map(|(at, _)| {
            let rest = &section[at..];
            let end = rest.find('`').unwrap_or(rest.len());
            rest[..end].replace(placeholder, "0.2.0")
        })
        .collect()
}

#[test]
fn release_notes_list_every_download_by_its_release_name_in_en_and_es() {
    let notes = read(".github/release-notes.md");
    let (en, es) = notes
        .split_once("## Español")
        .expect("an English and a Spanish section");
    // The `.app.tar.gz` archives are for the updater only; people download
    // the rest, so the table names each of them, in both languages.
    let downloads: Vec<&str> = BUNDLES
        .iter()
        .copied()
        .filter(|name| !name.ends_with(".app.tar.gz"))
        .collect();
    for (lang, section, placeholder, system) in [
        ("en", en, "<version>", "<system>"),
        ("es", es, "<versión>", "<sistema>"),
    ] {
        let listed = app_names_in(section, placeholder);
        for name in &listed {
            assert!(
                downloads.contains(&name.as_str()),
                "{lang}: not a name stage-builds publishes: {name}"
            );
        }
        for name in &downloads {
            assert!(
                listed.iter().any(|l| l == name),
                "{lang}: download missing from the table: {name}"
            );
        }
        // The CLI row names the pattern and every platform suffix of §4.
        assert!(
            section.contains(&format!("`coverly_{placeholder}_{system}`")),
            "{lang}: CLI name pattern"
        );
        for (suffix, os, _) in PLATFORMS {
            let file = if os == "windows" {
                format!("`{suffix}.exe`")
            } else {
                format!("`{suffix}`")
            };
            assert!(section.contains(&file), "{lang}: CLI platform {file}");
        }
        // A browser-downloaded CLI on either Mac is quarantined.
        assert!(
            section.contains(&format!(
                "xattr -d com.apple.quarantine coverly_{placeholder}_mac_arm`"
            )) && section.contains("`_mac_intel`"),
            "{lang}: CLI quarantine line names both Mac builds"
        );
    }
    // The draft job substitutes both placeholders, but each section keeps
    // its own language's.
    assert!(!en.contains("<versión>"), "en: uses <version>");
    assert!(!es.contains("<version>"), "es: uses <versión>");
}

#[test]
fn release_tools_build_and_check_a_signed_manifest() {
    if python().is_none() {
        eprintln!("no python; release_tools.py not exercised");
        return;
    }
    use coverly_core::update::testing::TestKey;
    let key = TestKey::generate();
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // tauri-action's manifest with throwaway signatures.
    let manifest = serde_json::json!({
        "version": "0.2.0", "notes": "n", "pub_date": "2026-10-16T00:00:00Z",
        "platforms": { "darwin-aarch64": { "url": "https://github.com/MAECLY/coverly-roms/releases/download/v0.2.0/Coverly%20ROMs.app.tar.gz", "signature": "throwaway" } }
    });
    std::fs::write(d.join("latest.json"), manifest.to_string()).unwrap();
    let out = tool(&[
        "list-artifacts",
        "--manifest",
        d.join("latest.json").to_str().unwrap(),
    ]);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "Coverly ROMs.app.tar.gz"
    );
    // Re-signed with the "real" key, bound to the version.
    let sigdir = d.join("sigs");
    std::fs::create_dir(&sigdir).unwrap();
    std::fs::write(
        sigdir.join("Coverly ROMs.app.tar.gz.sig"),
        key.sign(b"app", "app", Some("0.2.0")),
    )
    .unwrap();
    assert!(tool(&[
        "resign-manifest",
        "--manifest",
        d.join("latest.json").to_str().unwrap(),
        "--sigdir",
        sigdir.to_str().unwrap()
    ])
    .status
    .success());
    // CLI entries.
    let cli = d.join("cli");
    std::fs::create_dir(&cli).unwrap();
    for (name, body) in [
        ("coverly_0.2.0_mac_arm", "a"),
        ("coverly_0.2.0_windows_x64.exe", "w"),
    ] {
        std::fs::write(cli.join(name), body).unwrap();
        std::fs::write(
            cli.join(format!("{name}.sig")),
            key.sign(body.as_bytes(), name, Some("0.2.0")),
        )
        .unwrap();
    }
    let add = tool(&[
        "add-cli",
        "--manifest",
        d.join("latest.json").to_str().unwrap(),
        "--dir",
        cli.to_str().unwrap(),
        "--version",
        "0.2.0",
        "--base-url",
        "https://github.com/MAECLY/coverly-roms/releases/download/v0.2.0",
    ]);
    assert!(
        add.status.success(),
        "{}",
        String::from_utf8_lossy(&add.stderr)
    );
    let m: coverly_core::update::Manifest =
        serde_json::from_slice(&std::fs::read(d.join("latest.json")).unwrap()).unwrap();
    assert_eq!(m.platforms["cli-windows-x86_64"].url, "https://github.com/MAECLY/coverly-roms/releases/download/v0.2.0/coverly_0.2.0_windows_x64.exe");
    coverly_core::update::verify::verify_signed(
        b"a",
        &m.platforms["cli-darwin-aarch64"].signature,
        &key.public_b64(),
        "0.2.0",
    )
    .unwrap();
    let ok = tool(&[
        "check-manifest",
        "--manifest",
        d.join("latest.json").to_str().unwrap(),
        "--version",
        "0.2.0",
        "--signed-version",
        "0.2.0",
        "--require",
        "darwin-aarch64",
        "--require",
        "cli-darwin-aarch64",
    ]);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let wrong = tool(&[
        "check-manifest",
        "--manifest",
        d.join("latest.json").to_str().unwrap(),
        "--version",
        "0.2.0",
        "--signed-version",
        "0.3.0",
        "--require",
        "cli-darwin-aarch64",
    ]);
    assert!(!wrong.status.success());
    let missing = tool(&[
        "check-manifest",
        "--manifest",
        d.join("latest.json").to_str().unwrap(),
        "--version",
        "0.2.0",
        "--require",
        "linux-x86_64",
    ]);
    assert!(!missing.status.success());
}

#[test]
fn release_tools_semver_and_pubkey() {
    if python().is_none() {
        return;
    }
    assert!(tool(&["semver-gt", "0.2.0", "0.2.0-beta.3"])
        .status
        .success());
    assert!(!tool(&["semver-gt", "0.1.5", "0.2.0-beta.3"])
        .status
        .success());
    assert_eq!(
        tool(&["semver-check", "v0.2.0-beta.1"]).status.code(),
        Some(0)
    );
    for bad in ["", "0.2", "latest"] {
        assert_eq!(tool(&["semver-check", bad]).status.code(), Some(2), "{bad}");
    }
    assert_eq!(
        tool(&["semver-gt", "0.2.0", "not-a-version"]).status.code(),
        Some(2),
        "release-channels.yml moves the pointer past a broken current manifest"
    );
    let key_file = repo().join("crates/coverly-core/updater.pub");
    let out = tool(&["pubkey", "--file", key_file.to_str().unwrap()]);
    assert_eq!(
        out.status.success(),
        coverly_core::update::release_pubkey().is_some()
    );
}

#[test]
fn the_runbook_names_every_owner_step() {
    let r = read("RELEASING.md");
    for needle in [
        "pnpm tauri signer generate",
        "TAURI_SIGNING_PRIVATE_KEY",
        "TAURI_SIGNING_PRIVATE_KEY_PASSWORD",
        "crates/coverly-core/updater.pub",
        "public",
        "scripts/bump-version.sh",
        "git tag v",
        "coverly update check",
        "channel-beta",
        "createUpdaterArtifacts",
    ] {
        assert!(r.contains(needle), "RELEASING.md lacks {needle}");
    }
    for (readme, guide) in [
        ("README.md", "docs/guide/install.md"),
        ("README.es.md", "docs/guide/install.es.md"),
    ] {
        assert!(read(readme).contains(guide), "{readme} lacks {guide}");
        let t = read(guide);
        assert!(t.contains("SHA256SUMS"), "{guide}");
        assert!(
            t.contains("Open Anyway") || t.contains("Abrir igualmente"),
            "{guide}"
        );
    }
    assert!(read("docs/adr/0011-release-pipeline-and-update-key.md").contains("updater.pub"));
}

/// The runbook, the install guides and the architecture docs name the files
/// `stage-builds` publishes (spec §4), never the old universal or Tauri ones.
#[test]
fn the_docs_use_the_release_names() {
    let checks: [(&str, &[&str]); 7] = [
        (
            "RELEASING.md",
            &[
                "Coverly-ROMs_<version>_mac_arm.dmg",
                "Coverly-ROMs_<version>_mac_intel.dmg",
                "Coverly-ROMs_<version>_windows_arm-setup.exe",
                "coverly_<version>_<platform>",
                "windows-11-arm",
                "windows-aarch64",
                "cli-windows-aarch64",
                "12 platform keys",
                "not a release name",
                "feat/release-names",
                "clang is not installed",
            ],
        ),
        (
            "docs/guide/install.md",
            &[
                "Coverly-ROMs_<version>_mac_arm.dmg",
                "Coverly-ROMs_<version>_mac_intel.dmg",
                "Coverly-ROMs_<version>_windows_arm-setup.exe",
                "coverly_<version>_<system>",
                "xattr -d com.apple.quarantine coverly_<version>_mac_arm",
                "Coverly-ROMs_<version>_linux_x64.deb",
                "Windows 11 (ARM64)",
                "\"Chip\" means Apple silicon",
            ],
        ),
        (
            "docs/guide/install.es.md",
            &[
                "Coverly-ROMs_<versión>_mac_arm.dmg",
                "Coverly-ROMs_<versión>_mac_intel.dmg",
                "Coverly-ROMs_<versión>_windows_arm-setup.exe",
                "coverly_<versión>_<sistema>",
                "xattr -d com.apple.quarantine coverly_<versión>_mac_arm",
                "Coverly-ROMs_<versión>_linux_x64.deb",
                "Windows 11 (ARM64)",
                "«Chip» es Apple silicon",
            ],
        ),
        (
            "docs/07-build-and-release/ci-cd.md",
            &[
                "windows-11-arm",
                "--target x86_64-apple-darwin",
                "the same 6 targets",
                "stage-builds",
            ],
        ),
        (
            "docs/04-architecture/updates.md",
            &[
                "six `<os>-<arch>` keys",
                "six `cli-<os>-<arch>` keys",
                "Coverly-ROMs_0.3.0_mac_arm.app.tar.gz",
                "Coverly-ROMs_0.3.0_mac_intel.app.tar.gz",
                "\"windows-aarch64\"",
                "\"cli-windows-aarch64\"",
                "coverly_0.3.0_windows_arm.exe",
            ],
        ),
        (
            "docs/adr/0011-release-pipeline-and-update-key.md",
            &["## Amended 2026-10-26", "windows-aarch64", "stage-builds"],
        ),
        (
            "CHANGELOG.md",
            &["Coverly-ROMs_<version>_mac_arm.dmg", "Windows on ARM64"],
        ),
    ];
    for (doc, needles) in checks {
        let text = read(doc);
        for needle in needles {
            assert!(text.contains(needle), "{doc} lacks {needle}");
        }
    }
    for doc in [
        "RELEASING.md",
        "README.md",
        "docs/guide/install.md",
        "README.es.md",
        "docs/guide/install.es.md",
        "docs/07-build-and-release/ci-cd.md",
        "docs/04-architecture/updates.md",
    ] {
        let text = read(doc);
        for old in [
            "_universal",
            "universal-apple-darwin",
            "the same 5 targets",
            "10 platform keys",
            "five `",
            "Coverly.ROMs_<",
            "Coverly.ROMs_0.",
        ] {
            assert!(!text.contains(old), "{doc} still says {old}");
        }
    }
    for doc in [
        "README.md",
        "docs/guide/install.md",
        "README.es.md",
        "docs/guide/install.es.md",
        "docs/04-architecture/updates.md",
    ] {
        let text = read(doc);
        for old in ["coverly-<", "coverly-0.", "_amd64", "_arm64.deb"] {
            assert!(!text.contains(old), "{doc} still says {old}");
        }
    }
}

/// A failure the workflow log shows as an annotation: exit 1, `::error::`, no
/// Python traceback.
fn assert_clean_failure(out: &std::process::Output, what: &str) {
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{what}: {err}");
    assert!(err.starts_with("::error::"), "{what}: {err}");
    assert!(!err.contains("Traceback"), "{what}: {err}");
}

#[test]
fn release_tools_refuse_asset_names_that_are_paths() {
    if python().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let m = dir.path().join("latest.json");
    let base = "https://github.com/MAECLY/coverly-roms/releases/download/v0.2.0/";
    for url in [
        format!("{base}..%2Fevil.tar.gz"),
        format!("{base}a%2Fb.tar.gz"),
        format!("{base}a%5Cb.tar.gz"),
        format!("{base}%2E%2E"),
        format!("{base}.."),
        String::new(),
    ] {
        let manifest = serde_json::json!({
            "version": "0.2.0",
            "platforms": { "darwin-aarch64": { "url": url, "signature": "s" } }
        });
        std::fs::write(&m, manifest.to_string()).unwrap();
        let out = tool(&["list-artifacts", "--manifest", m.to_str().unwrap()]);
        assert_clean_failure(&out, &url);
        let out = tool(&[
            "resign-manifest",
            "--manifest",
            m.to_str().unwrap(),
            "--sigdir",
            dir.path().to_str().unwrap(),
        ]);
        assert_clean_failure(&out, &url);
    }
}

#[test]
fn release_tools_report_malformed_manifests_without_a_traceback() {
    if python().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let m = dir.path().join("latest.json");
    for body in [
        "not json",
        "[]",
        r#"{"version": "0.2.0", "platforms": []}"#,
        r#"{"version": "0.2.0", "platforms": {"linux-x86_64": "x"}}"#,
        r#"{"version": "0.2.0", "platforms": {"linux-x86_64": {}}}"#,
        r#"{"version": "0.2.0", "platforms": {"linux-x86_64": {"url": 3}}}"#,
    ] {
        std::fs::write(&m, body).unwrap();
        for args in [
            vec!["list-artifacts", "--manifest", m.to_str().unwrap()],
            vec![
                "check-manifest",
                "--manifest",
                m.to_str().unwrap(),
                "--version",
                "0.2.0",
                "--require",
                "linux-x86_64",
            ],
            vec![
                "resign-manifest",
                "--manifest",
                m.to_str().unwrap(),
                "--sigdir",
                dir.path().to_str().unwrap(),
            ],
        ] {
            assert_clean_failure(&tool(&args), &format!("{} {body}", args[0]));
        }
    }
    let missing = dir.path().join("missing.json");
    assert_clean_failure(
        &tool(&[
            "check-manifest",
            "--manifest",
            missing.to_str().unwrap(),
            "--version",
            "0.2.0",
        ]),
        "missing file",
    );
}

#[test]
fn release_tools_read_a_key_file_with_a_bom() {
    if python().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("updater.pub");
    std::fs::write(&f, "\u{feff}dW50cnVzdGVk\n").unwrap();
    let out = tool(&["pubkey", "--file", f.to_str().unwrap()]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim_end(),
        "dW50cnVzdGVk"
    );
    std::fs::write(&f, "\u{feff}UNSET\n").unwrap();
    assert_clean_failure(&tool(&["pubkey", "--file", f.to_str().unwrap()]), "UNSET");
}

/// What `stage-builds` leaves in `bundles/` for 0.2.0 (stable), spec §4.
const BUNDLES: [&str; 12] = [
    "Coverly-ROMs_0.2.0_mac_arm.app.tar.gz",
    "Coverly-ROMs_0.2.0_mac_arm.dmg",
    "Coverly-ROMs_0.2.0_mac_intel.app.tar.gz",
    "Coverly-ROMs_0.2.0_mac_intel.dmg",
    "Coverly-ROMs_0.2.0_windows_x64-setup.exe",
    "Coverly-ROMs_0.2.0_windows_x64.msi",
    "Coverly-ROMs_0.2.0_windows_arm-setup.exe",
    "Coverly-ROMs_0.2.0_windows_arm.msi",
    "Coverly-ROMs_0.2.0_linux_x64.AppImage",
    "Coverly-ROMs_0.2.0_linux_x64.deb",
    "Coverly-ROMs_0.2.0_linux_arm.AppImage",
    "Coverly-ROMs_0.2.0_linux_arm.deb",
];

fn write_bundles(dir: &Path, names: &[&str]) {
    for name in names {
        std::fs::write(dir.join(name), name.as_bytes()).unwrap();
    }
}

fn updater_artifacts(dir: &Path) -> Vec<String> {
    let out = tool(&["updater-artifacts", "--dir", dir.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(String::from)
        .collect()
}

fn updater_manifest(dir: &Path, out_file: &Path, extra: &[&str]) -> std::process::Output {
    let mut args = vec![
        "updater-manifest",
        "--dir",
        dir.to_str().unwrap(),
        "--version",
        "0.2.0",
        "--base-url",
        "https://github.com/MAECLY/coverly-roms/releases/download/v0.2.0",
        "--output",
        out_file.to_str().unwrap(),
        "--pub-date",
        "2026-10-16T00:00:00Z",
    ];
    args.extend_from_slice(extra);
    tool(&args)
}

#[test]
fn release_tools_map_the_update_artifacts_to_platform_keys() {
    if python().is_none() {
        return;
    }
    use coverly_core::update::testing::TestKey;
    let key = TestKey::generate();
    let dir = tempfile::tempdir().unwrap();
    let bundles = dir.path().join("bundles");
    std::fs::create_dir(&bundles).unwrap();
    write_bundles(&bundles, &BUNDLES);
    // Only these are signed for latest.json; the .dmg is not.
    let artifacts = updater_artifacts(&bundles);
    assert_eq!(
        artifacts,
        [
            "Coverly-ROMs_0.2.0_linux_arm.AppImage",
            "Coverly-ROMs_0.2.0_linux_arm.deb",
            "Coverly-ROMs_0.2.0_linux_x64.AppImage",
            "Coverly-ROMs_0.2.0_linux_x64.deb",
            "Coverly-ROMs_0.2.0_mac_arm.app.tar.gz",
            "Coverly-ROMs_0.2.0_mac_intel.app.tar.gz",
            "Coverly-ROMs_0.2.0_windows_arm-setup.exe",
            "Coverly-ROMs_0.2.0_windows_arm.msi",
            "Coverly-ROMs_0.2.0_windows_x64-setup.exe",
            "Coverly-ROMs_0.2.0_windows_x64.msi",
        ]
    );
    // finalize signs each with the real key, bound to the version.
    for name in &artifacts {
        std::fs::write(
            bundles.join(format!("{name}.sig")),
            key.sign(name.as_bytes(), name, Some("0.2.0")),
        )
        .unwrap();
    }
    let changelog = dir.path().join("CHANGELOG.md");
    std::fs::write(
        &changelog,
        "# Changelog\n\n## [Unreleased]\n\n## [0.2.0] - 2026-10-16\n\n### Added\n\n- Updates.\n\n## [0.1.0] - 2026-10-01\n\n- First.\n",
    )
    .unwrap();
    let latest = dir.path().join("latest.json");
    let out = updater_manifest(
        &bundles,
        &latest,
        &["--changelog", changelog.to_str().unwrap()],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let m: coverly_core::update::Manifest =
        serde_json::from_slice(&std::fs::read(&latest).unwrap()).unwrap();
    assert_eq!(m.version, "0.2.0");
    assert_eq!(m.notes.as_deref(), Some("### Added\n\n- Updates."));
    assert_eq!(m.pub_date.as_deref(), Some("2026-10-16T00:00:00Z"));
    let file = |k: &str| m.platforms[k].url.rsplit('/').next().unwrap().to_string();
    for (k, suffix) in [
        ("darwin-aarch64", "mac_arm.app.tar.gz"),
        ("darwin-aarch64-app", "mac_arm.app.tar.gz"),
        ("darwin-x86_64", "mac_intel.app.tar.gz"),
        ("darwin-x86_64-app", "mac_intel.app.tar.gz"),
        ("windows-x86_64", "windows_x64-setup.exe"),
        ("windows-x86_64-nsis", "windows_x64-setup.exe"),
        ("windows-x86_64-msi", "windows_x64.msi"),
        ("windows-aarch64", "windows_arm-setup.exe"),
        ("windows-aarch64-nsis", "windows_arm-setup.exe"),
        ("windows-aarch64-msi", "windows_arm.msi"),
        ("linux-x86_64", "linux_x64.AppImage"),
        ("linux-x86_64-appimage", "linux_x64.AppImage"),
        ("linux-x86_64-deb", "linux_x64.deb"),
        ("linux-aarch64", "linux_arm.AppImage"),
        ("linux-aarch64-appimage", "linux_arm.AppImage"),
        ("linux-aarch64-deb", "linux_arm.deb"),
    ] {
        assert_eq!(file(k), format!("Coverly-ROMs_0.2.0_{suffix}"), "{k}");
    }
    assert!(!m.platforms.values().any(|e| e.url.ends_with(".dmg")));
    assert_eq!(m.platforms.len(), 16, "6 generic + 10 bundle-specific keys");
    // Each entry carries the real signature of its own file.
    for (k, e) in &m.platforms {
        let name = file(k);
        coverly_core::update::verify::verify_signed(
            name.as_bytes(),
            &e.signature,
            &key.public_b64(),
            "0.2.0",
        )
        .unwrap_or_else(|err| panic!("{k}: {err}"));
    }
    // The CLI entries are added next to them and all twelve keys are checked.
    let cli = dir.path().join("cli");
    std::fs::create_dir(&cli).unwrap();
    for (suffix, os, _arch) in PLATFORMS {
        let ext = if os == "windows" { ".exe" } else { "" };
        let name = format!("coverly_0.2.0_{suffix}{ext}");
        std::fs::write(cli.join(&name), &name).unwrap();
        std::fs::write(
            cli.join(format!("{name}.sig")),
            key.sign(name.as_bytes(), &name, Some("0.2.0")),
        )
        .unwrap();
    }
    assert!(tool(&[
        "add-cli",
        "--manifest",
        latest.to_str().unwrap(),
        "--dir",
        cli.to_str().unwrap(),
        "--version",
        "0.2.0",
        "--base-url",
        "https://github.com/MAECLY/coverly-roms/releases/download/v0.2.0",
    ])
    .status
    .success());
    let wf = read(".github/workflows/release.yml");
    let mut args = vec![
        "check-manifest".to_string(),
        "--manifest".into(),
        latest.to_str().unwrap().into(),
        "--version".into(),
        "0.2.0".into(),
        "--signed-version".into(),
        "0.2.0".into(),
    ];
    // Exactly the keys finalize requires.
    for word in job(&wf, "finalize")
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
    {
        if word[0] == "--require" {
            args.push("--require".into());
            args.push(word[1].trim_end_matches('\\').to_string());
        }
    }
    assert_eq!(args.len(), 7 + 24, "finalize requires the twelve keys");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let ok = tool(&args);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
}

#[test]
fn a_stable_release_without_the_arm64_msi_still_maps_every_required_key() {
    if python().is_none() {
        return;
    }
    use coverly_core::update::testing::TestKey;
    let key = TestKey::generate();
    let dir = tempfile::tempdir().unwrap();
    let bundles = dir.path().join("bundles");
    std::fs::create_dir(&bundles).unwrap();
    // The windows-11-arm runner had no .NET Framework 3.5: 11 app files.
    let eleven: Vec<&str> = BUNDLES
        .iter()
        .copied()
        .filter(|n| *n != "Coverly-ROMs_0.2.0_windows_arm.msi")
        .collect();
    assert_eq!(eleven.len(), 11);
    write_bundles(&bundles, &eleven);
    for name in updater_artifacts(&bundles) {
        std::fs::write(
            bundles.join(format!("{name}.sig")),
            key.sign(name.as_bytes(), &name, Some("0.2.0")),
        )
        .unwrap();
    }
    let latest = dir.path().join("latest.json");
    let out = updater_manifest(&bundles, &latest, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let m: coverly_core::update::Manifest =
        serde_json::from_slice(&std::fs::read(&latest).unwrap()).unwrap();
    let file = |k: &str| m.platforms[k].url.rsplit('/').next().unwrap().to_string();
    for k in ["windows-aarch64", "windows-aarch64-nsis"] {
        assert_eq!(file(k), "Coverly-ROMs_0.2.0_windows_arm-setup.exe", "{k}");
    }
    assert_eq!(
        file("windows-x86_64-msi"),
        "Coverly-ROMs_0.2.0_windows_x64.msi"
    );
    assert!(!m.platforms.contains_key("windows-aarch64-msi"));
    assert_eq!(m.platforms.len(), 15, "6 generic + 9 bundle-specific keys");
    // Every app key finalize requires is still there.
    let wf = read(".github/workflows/release.yml");
    let mut args = vec![
        "check-manifest".to_string(),
        "--manifest".into(),
        latest.to_str().unwrap().into(),
        "--version".into(),
        "0.2.0".into(),
        "--signed-version".into(),
        "0.2.0".into(),
    ];
    for k in required_keys(&job(&wf, "finalize")) {
        if !k.starts_with("cli-") {
            args.push("--require".into());
            args.push(k);
        }
    }
    assert_eq!(args.len(), 7 + 12, "six app keys");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let ok = tool(&args);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
}

#[test]
fn release_tools_fall_back_to_the_msi_and_refuse_ambiguous_or_unsigned_bundles() {
    if python().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let latest = dir.path().join("latest.json");
    let sign_all = |d: &Path| {
        for name in updater_artifacts(d) {
            std::fs::write(d.join(format!("{name}.sig")), "c2ln").unwrap();
        }
    };
    // No NSIS installer: windows-x86_64 is the MSI.
    let msi_only = dir.path().join("msi");
    std::fs::create_dir(&msi_only).unwrap();
    write_bundles(&msi_only, &["Coverly-ROMs_0.2.0_windows_x64.msi"]);
    sign_all(&msi_only);
    assert!(updater_manifest(&msi_only, &latest, &[]).status.success());
    let m: serde_json::Value = serde_json::from_slice(&std::fs::read(&latest).unwrap()).unwrap();
    assert!(m["platforms"]["windows-x86_64"]["url"]
        .as_str()
        .unwrap()
        .ends_with(".msi"));
    assert!(m["notes"].is_null());
    std::fs::remove_file(&latest).unwrap();
    // A missing .sig, two AppImages for one platform, a name that is not a
    // release name, or a CHANGELOG without the version: nothing is written.
    let cases: [(&str, &[&str], bool); 3] = [
        (
            "unsigned",
            &["Coverly-ROMs_0.2.0_linux_x64.AppImage"],
            false,
        ),
        (
            "twice",
            &[
                "Coverly-ROMs_0.2.0_linux_x64.AppImage",
                "Coverly-ROMs_0.2.1_linux_x64.AppImage",
            ],
            true,
        ),
        ("no-arch", &["Coverly.ROMs.app.tar.gz"], true),
    ];
    for (name, files, signed) in cases {
        let d = dir.path().join(name);
        std::fs::create_dir(&d).unwrap();
        write_bundles(&d, files);
        if signed {
            for f in files {
                std::fs::write(d.join(format!("{f}.sig")), "c2ln").unwrap();
            }
        }
        assert_clean_failure(&updater_manifest(&d, &latest, &[]), name);
        assert!(!latest.exists(), "{name}");
    }
    let changelog = dir.path().join("CHANGELOG.md");
    std::fs::write(&changelog, "# Changelog\n\n## [0.1.0]\n- x\n").unwrap();
    assert_clean_failure(
        &updater_manifest(
            &msi_only,
            &latest,
            &["--changelog", changelog.to_str().unwrap()],
        ),
        "changelog",
    );
    assert!(!latest.exists());
    assert_clean_failure(
        &updater_manifest(&dir.path().join("empty-missing"), &latest, &[]),
        "missing dir",
    );
}

#[test]
fn updater_manifest_refuses_names_that_are_not_release_names() {
    if python().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let latest = dir.path().join("latest.json");
    for (case, name) in [
        ("old tauri name", "Coverly.ROMs_0.2.0_x64-setup.exe"),
        ("old universal", "Coverly.ROMs_0.2.0_universal.app.tar.gz"),
        (
            "suffix of another os",
            "Coverly-ROMs_0.2.0_mac_arm-setup.exe",
        ),
        ("linux suffix on a msi", "Coverly-ROMs_0.2.0_linux_x64.msi"),
        ("a space", "Coverly ROMs_0.2.0_linux_x64.AppImage"),
        (
            "unknown platform",
            "Coverly-ROMs_0.2.0_mac_silicon.app.tar.gz",
        ),
    ] {
        let d = dir.path().join(case.replace(' ', "-"));
        std::fs::create_dir(&d).unwrap();
        write_pinned(&d.join(name), name.as_bytes());
        write_pinned(&d.join(format!("{name}.sig")), b"c2ln");
        let out = updater_manifest(&d, &latest, &[]);
        assert_clean_failure(&out, case);
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("not a release name"),
            "{case}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!latest.exists(), "{case}");
    }
    // A prerelease name is a release name too: stage-builds gives a beta's
    // files `Coverly-ROMs_<V>-beta.N_<platform><kind>`.
    let beta = dir.path().join("beta");
    std::fs::create_dir(&beta).unwrap();
    let name = "Coverly-ROMs_0.3.0-beta.1_windows_arm-setup.exe";
    write_pinned(&beta.join(name), name.as_bytes());
    write_pinned(&beta.join(format!("{name}.sig")), b"c2ln");
    let out = updater_manifest(&beta, &latest, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let m: serde_json::Value = serde_json::from_slice(&std::fs::read(&latest).unwrap()).unwrap();
    let keys: Vec<&str> = m["platforms"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["windows-aarch64", "windows-aarch64-nsis"]);
}

#[test]
fn add_cli_reads_release_names() {
    if python().is_none() {
        return;
    }
    let add_version = |dir: &Path, manifest: &Path, version: &str| {
        tool(&[
            "add-cli",
            "--manifest",
            manifest.to_str().unwrap(),
            "--dir",
            dir.to_str().unwrap(),
            "--version",
            version,
            "--base-url",
            "https://github.com/MAECLY/coverly-roms/releases/download/v0.3.0",
        ])
    };
    let add = |dir: &Path, manifest: &Path| add_version(dir, manifest, "0.3.0");
    let root = tempfile::tempdir().unwrap();
    let good = root.path().join("good");
    for (suffix, os, _arch) in PLATFORMS {
        let ext = if os == "windows" { ".exe" } else { "" };
        let name = format!("coverly_0.3.0_{suffix}{ext}");
        write_pinned(&good.join(&name), name.as_bytes());
        write_pinned(&good.join(format!("{name}.sig")), b"c2ln");
    }
    let manifest = root.path().join("latest.json");
    let out = add(&good, &manifest);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let m: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    for (suffix, os, arch) in PLATFORMS {
        let ext = if os == "windows" { ".exe" } else { "" };
        assert!(
            m["platforms"][format!("cli-{os}-{arch}")]["url"]
                .as_str()
                .unwrap()
                .ends_with(&format!("/coverly_0.3.0_{suffix}{ext}")),
            "{os}-{arch}"
        );
    }
    for bad in [
        "coverly_0.3.0_linux_x64.exe",
        "coverly_0.3.0_mac_arm.exe",
        "coverly_0.3.0_windows_x64",
        "coverly_0.3.0_windows_arm",
        "coverly-0.3.0-linux-x86_64",
        "coverly-0.3.0-windows-aarch64.exe",
        "coverly_0.2.9_linux_x64",
        "coverly_0.3.0_mac_silicon",
        "Coverly-ROMs_0.3.0_linux_x64.AppImage",
    ] {
        let d = root.path().join(bad);
        write_pinned(&d.join(bad), b"x");
        write_pinned(&d.join(format!("{bad}.sig")), b"c2ln");
        let m = root.path().join(format!("{bad}.json"));
        let out = add(&d, &m);
        assert_clean_failure(&out, bad);
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(&format!("unexpected file {bad}")),
            "{bad}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!m.exists(), "{bad}");
    }
    // A beta's binary, with the tag's `v` on --version as the workflow may
    // pass it, gets its key; the version must still match exactly.
    let beta = root.path().join("beta");
    let name = "coverly_0.3.0-beta.1_windows_arm.exe";
    write_pinned(&beta.join(name), name.as_bytes());
    write_pinned(&beta.join(format!("{name}.sig")), b"c2ln");
    let m = root.path().join("beta.json");
    let out = add_version(&beta, &m, "v0.3.0-beta.1");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&m).unwrap()).unwrap();
    assert!(v["platforms"]["cli-windows-aarch64"]["url"]
        .as_str()
        .unwrap()
        .ends_with(&format!("/{name}")));
    let m = root.path().join("beta-stable.json");
    assert_clean_failure(&add_version(&beta, &m, "0.3.0"), "beta as stable");
    assert!(!m.exists());
}

/// Runs release-channels.yml's script against a fake `gh` that serves
/// `<tag>.json` files from `releases` and logs what it is asked to do.
fn run_beta_pointer(current: Option<&str>) -> (std::process::Output, String) {
    use coverly_core::update::testing::TestKey;
    let script = step_script(
        &job(
            &read(".github/workflows/release-channels.yml"),
            "beta-pointer",
        ),
        "Copy latest.json to the channel-beta release",
    );
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    std::fs::create_dir_all(d.join("scripts/release")).unwrap();
    std::fs::copy(
        repo().join("scripts/release/release_tools.py"),
        d.join("scripts/release/release_tools.py"),
    )
    .unwrap();
    let releases = d.join("releases");
    std::fs::create_dir(&releases).unwrap();
    let key = TestKey::generate();
    let mut platforms = serde_json::Map::new();
    // Every key release-channels.yml requires (the same twelve as finalize).
    for k in [
        "darwin-aarch64",
        "darwin-x86_64",
        "windows-x86_64",
        "windows-aarch64",
        "linux-x86_64",
        "linux-aarch64",
        "cli-darwin-aarch64",
        "cli-darwin-x86_64",
        "cli-windows-x86_64",
        "cli-windows-aarch64",
        "cli-linux-x86_64",
        "cli-linux-aarch64",
    ] {
        platforms.insert(
            k.into(),
            serde_json::json!({ "url": format!("https://example.invalid/{k}"), "signature": key.sign(k.as_bytes(), k, Some("0.3.0")) }),
        );
    }
    let new = serde_json::json!({ "version": "0.3.0", "platforms": platforms });
    std::fs::write(releases.join("v0.3.0.json"), new.to_string()).unwrap();
    if let Some(body) = current {
        std::fs::write(releases.join("channel-beta.json"), body).unwrap();
    }
    let bin = d.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let gh = bin.join("gh");
    std::fs::write(
        &gh,
        r#"#!/usr/bin/env bash
echo "gh $*" >> "$FAKE_LOG"
case "$1 $2" in
  "release view") exit 0 ;;
  "release create") exit 0 ;;
  "release upload") exit 0 ;;
  "release download")
    tag="$3"; shift 3; dir=""
    while [ $# -gt 0 ]; do [ "$1" = --dir ] && dir="$2"; shift; done
    [ -f "$FAKE_RELEASES/$tag.json" ] || exit 1
    mkdir -p "$dir" && cp "$FAKE_RELEASES/$tag.json" "$dir/latest.json" ;;
  *) exit 3 ;;
esac
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let log = d.join("gh.log");
    std::fs::write(&log, "").unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new("bash")
        .args(["-e", "-c", &script])
        .current_dir(d)
        .env("PATH", path)
        .env("FAKE_LOG", &log)
        .env("FAKE_RELEASES", &releases)
        .env("TAG", "v0.3.0")
        .env("REPO", "MAECLY/coverly-roms")
        .env("BETA_TAG", coverly_core::update::BETA_TAG)
        .env("GITHUB_SHA", "0000000")
        .env("GITHUB_STEP_SUMMARY", d.join("summary.md"))
        .output()
        .unwrap();
    let log = std::fs::read_to_string(&log).unwrap();
    (out, log)
}

#[test]
fn the_beta_pointer_moves_forward_only_and_past_a_broken_manifest() {
    if !scripts_runnable() {
        return;
    }
    let uploaded = |log: &str| log.contains("gh release upload channel-beta new/latest.json");
    // Newer: moves. Older or equal: stays, with a notice.
    let (out, log) = run_beta_pointer(Some(r#"{"version": "0.2.0", "platforms": {}}"#));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(uploaded(&log), "{log}");
    let (out, log) = run_beta_pointer(Some(r#"{"version": "0.4.0", "platforms": {}}"#));
    assert!(out.status.success());
    assert!(!uploaded(&log), "{log}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("::notice::beta stays on 0.4.0"));
    // No current manifest yet: moves.
    let (out, log) = run_beta_pointer(None);
    assert!(out.status.success());
    assert!(uploaded(&log), "{log}");
    // A current manifest whose version is missing or not SemVer (or that is
    // not JSON at all) cannot be compared: the pointer moves, with a warning.
    for broken in [
        r#"{"platforms": {}}"#,
        r#"{"version": "latest", "platforms": {}}"#,
        r#"{"version": 3}"#,
        "not json",
    ] {
        let (out, log) = run_beta_pointer(Some(broken));
        assert!(
            out.status.success(),
            "{broken}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(uploaded(&log), "{broken}: {log}");
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("::warning::"),
            "{broken}"
        );
    }
}

fn snapshot(dir: &Path) -> Vec<String> {
    ["Cargo.toml", "package.json", "Cargo.lock"]
        .iter()
        .map(|f| std::fs::read_to_string(dir.join(f)).unwrap())
        .collect()
}

fn bump(dir: &Path, arg: &str) -> std::process::Output {
    Command::new("bash")
        .arg(repo().join("scripts/bump-version.sh"))
        .arg("--root")
        .arg(dir)
        .arg(arg)
        .output()
        .unwrap()
}

#[test]
fn bump_version_check_fails_on_a_missing_source_and_reads_only_workspace_package() {
    if !scripts_runnable() {
        return;
    }
    // [workspace.package] without a version; a later table has one. Neither
    // --check nor a bump may take that other version for the workspace's.
    let dir = scratch_checkout();
    let cargo = dir.path().join("Cargo.toml");
    let text = std::fs::read_to_string(&cargo).unwrap();
    let ws = workspace_version(&text);
    let stripped = text.replacen(&format!("version = \"{ws}\"\n"), "", 1);
    assert_ne!(stripped, text);
    std::fs::write(
        &cargo,
        format!("{stripped}\n[package.metadata.x]\nversion = \"{ws}\"\n"),
    )
    .unwrap();
    let check = bump(dir.path(), "--check");
    assert_eq!(check.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&check.stdout).contains("Cargo.toml <none>"));
    assert!(String::from_utf8_lossy(&check.stderr).contains("<none>"));
    let before = snapshot(dir.path());
    let out = bump(dir.path(), "1.2.3");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(snapshot(dir.path()), before, "nothing is written");

    // package.json without a version: the other four agreeing is not enough.
    let dir = scratch_checkout();
    let pkg = dir.path().join("package.json");
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&pkg).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("version");
    std::fs::write(&pkg, v.to_string()).unwrap();
    assert_eq!(bump(dir.path(), "--check").status.code(), Some(1));
}

#[test]
fn bump_version_writes_nothing_unless_every_source_matched() {
    if !scripts_runnable() {
        return;
    }
    let dir = scratch_checkout();
    let lock = dir.path().join("Cargo.lock");
    let text = std::fs::read_to_string(&lock).unwrap();
    std::fs::write(
        &lock,
        text.replace("name = \"coverly-cli\"", "name = \"coverly-cli-renamed\""),
    )
    .unwrap();
    let before = snapshot(dir.path());
    let out = bump(dir.path(), "1.2.3");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("coverly-cli"));
    assert_eq!(
        snapshot(dir.path()),
        before,
        "Cargo.toml and package.json are untouched when Cargo.lock does not match"
    );
}

/// A folder of stand-in commands (`pnpm`, `gh`) that record their arguments
/// in `<name>.calls`, one per line, and succeed.
fn fake_bin(names: &[&str]) -> tempfile::TempDir {
    let bin = tempfile::tempdir().unwrap();
    for name in names {
        let p = bin.path().join(name);
        std::fs::write(
            &p,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"{}\"\n",
                bin.path().join(format!("{name}.calls")).display()
            ),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    bin
}

fn with_fake_bin(bin: &Path) -> String {
    format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    )
}

/// The arguments `pnpm` receives from the app job's build step.
fn app_build_args(runner_os: &str, tag: &str, matrix_args: &str) -> Vec<String> {
    let platform = match runner_os {
        "Windows" => "windows-latest",
        "macOS" => "macos-latest",
        _ => "ubuntu-22.04",
    };
    app_build_args_on(runner_os, platform, "", tag, matrix_args, &[])
}

/// The build step's `pnpm` calls (one line per argument, every call in
/// order) on runner `platform` with step netfx's output `netfx_ok`; a call
/// whose arguments include each word of a `fail_when` entry fails.
fn app_build_args_on(
    runner_os: &str,
    platform: &str,
    netfx_ok: &str,
    tag: &str,
    matrix_args: &str,
    fail_when: &[&str],
) -> Vec<String> {
    let out = run_app_build(runner_os, platform, netfx_ok, tag, matrix_args, fail_when);
    assert!(
        out.0.status.success(),
        "{}",
        String::from_utf8_lossy(&out.0.stderr)
    );
    out.1
}

fn run_app_build(
    runner_os: &str,
    platform: &str,
    netfx_ok: &str,
    tag: &str,
    matrix_args: &str,
    fail_when: &[&str],
) -> (std::process::Output, Vec<String>) {
    let script = step_script(
        &job(&read(".github/workflows/release.yml"), "app"),
        "Build the bundles",
    );
    let bin = tempfile::tempdir().unwrap();
    let calls = bin.path().join("pnpm.calls");
    // Records its arguments, then fails when they match `fail_when`.
    let mut fake = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"{}\"\nprintf -- '--\\n' >> \"{}\"\n",
        calls.display(),
        calls.display()
    );
    if !fail_when.is_empty() {
        let test = fail_when
            .iter()
            .map(|w| format!("echo \" $* \" | grep -q -e ' {w} '"))
            .collect::<Vec<_>>()
            .join(" && ");
        fake.push_str(&format!("if {test}; then exit 1; fi\n"));
    }
    let p = bin.path().join("pnpm");
    std::fs::write(&p, fake).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = Command::new("bash")
        .arg("-c")
        .arg(&script)
        .current_dir(bin.path())
        .env("PATH", with_fake_bin(bin.path()))
        .env("RUNNER_OS", runner_os)
        .env("RUNNER_TEMP", "/runner/temp")
        .env("GITHUB_REF_NAME", tag)
        .env("ARGS", matrix_args)
        .env("PLATFORM", platform)
        .env("NETFX_OK", netfx_ok)
        .env("COVERLY_SS_DEVID", "made-up")
        .env("COVERLY_SS_DEVPASSWORD", "made-up")
        .output()
        .unwrap();
    let args = std::fs::read_to_string(&calls)
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect();
    (out, args)
}

#[test]
fn only_the_two_build_steps_see_the_screenscraper_credential_and_need_it() {
    let wf = read(".github/workflows/release.yml");
    let steps = [("app", "Build the bundles"), ("cli", "Build coverly")];
    for name in ["COVERLY_SS_DEVID", "COVERLY_SS_DEVPASSWORD"] {
        let secret = format!("secrets.{name} }}}}");
        assert_eq!(wf.matches(&secret).count(), steps.len(), "{name}");
        for (id, _) in steps {
            assert_eq!(job(&wf, id).matches(&secret).count(), 1, "{id} {name}");
        }
    }
    if !scripts_runnable() {
        return;
    }
    for (id, step) in steps {
        let script = step_script(&job(&wf, id), step);
        for (user, password) in [("", ""), ("made-up", ""), ("", "made-up")] {
            let bin = fake_bin(&["pnpm", "cargo"]);
            let out = Command::new("bash")
                .arg("-c")
                .arg(&script)
                .current_dir(bin.path())
                .env("PATH", with_fake_bin(bin.path()))
                .env("RUNNER_OS", "Linux")
                .env("RUNNER_TEMP", "/runner/temp")
                .env("GITHUB_REF_NAME", "v1.0.0")
                .env("ARGS", "")
                .env("PLATFORM", "ubuntu-22.04")
                .env("NETFX_OK", "")
                .env("TARGET", "x")
                .env("OS", "linux")
                .env("ARCH", "x64")
                .env("COVERLY_SS_DEVID", user)
                .env("COVERLY_SS_DEVPASSWORD", password)
                .output()
                .unwrap();
            assert!(!out.status.success(), "{id}: {user:?} {password:?}");
            assert!(String::from_utf8_lossy(&out.stdout).contains("::error::"));
            for tool in ["pnpm", "cargo"] {
                assert!(!bin.path().join(format!("{tool}.calls")).exists(), "{tool}");
            }
        }
    }
}

#[test]
fn windows_arm_builds_the_msi_only_with_dotnet_3_5() {
    if !scripts_runnable() {
        return;
    }
    let overlay = ["--config", "/runner/temp/updater-overlay.json"];
    let all = [&["tauri", "build"][..], &overlay[..], &["--"][..]].concat();
    let nsis = [
        &["tauri", "build", "--bundles", "nsis"][..],
        &overlay[..],
        &["--"][..],
    ]
    .concat();
    // netfx found or installed .NET 3.5: every bundle, the .msi included.
    assert_eq!(
        app_build_args_on("Windows", "windows-11-arm", "true", "v1.0.0", "", &[]),
        all
    );
    // netfx said no, timed out (no output) or was skipped: NSIS only.
    for ok in ["false", ""] {
        assert_eq!(
            app_build_args_on("Windows", "windows-11-arm", ok, "v1.0.0", "", &[]),
            nsis,
            "NETFX_OK={ok:?}"
        );
    }
    // .NET 3.5 claimed but WiX still fails: retried with NSIS only.
    let (out, calls) = run_app_build(
        "Windows",
        "windows-11-arm",
        "true",
        "v1.0.0",
        "",
        &["build --config"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(calls, [all.clone(), nsis.clone()].concat());
    assert!(String::from_utf8_lossy(&out.stdout).contains("::warning::"));
    // x64 never falls back: its .msi is required on a stable tag.
    let (out, calls) = run_app_build(
        "Windows",
        "windows-latest",
        "",
        "v1.0.0",
        "",
        &["build --config"],
    );
    assert!(!out.status.success());
    assert_eq!(calls, all);
    // Nor does ARM64 when it already built NSIS only.
    let (out, _) = run_app_build(
        "Windows",
        "windows-11-arm",
        "false",
        "v1.0.0",
        "",
        &["tauri"],
    );
    assert!(!out.status.success());
    // A prerelease builds NSIS only whatever netfx says (it is skipped).
    assert_eq!(
        app_build_args_on("Windows", "windows-11-arm", "", "v1.0.0-beta.1", "", &[]),
        nsis
    );
}

#[test]
fn a_prerelease_builds_windows_without_the_msi() {
    if !scripts_runnable() {
        return;
    }
    let overlay = ["--config", "/runner/temp/updater-overlay.json"];
    // WiX refuses a non-numeric prerelease (1.0.0-beta.1), so a beta tag
    // builds only the NSIS installer on Windows.
    let end = ["--"];
    assert_eq!(
        app_build_args("Windows", "v1.0.0-beta.1", ""),
        [
            &["tauri", "build", "--bundles", "nsis"][..],
            &overlay[..],
            &end[..]
        ]
        .concat()
    );
    // A stable tag builds every configured bundle, the .msi included.
    assert_eq!(
        app_build_args("Windows", "v1.0.0", ""),
        [&["tauri", "build"][..], &overlay[..], &end[..]].concat()
    );
    // Other platforms never get --bundles.
    assert_eq!(
        app_build_args("macOS", "v1.0.0-beta.1", "--target aarch64-apple-darwin"),
        [
            &["tauri", "build", "--target", "aarch64-apple-darwin"][..],
            &overlay[..],
            &end[..]
        ]
        .concat()
    );
    assert_eq!(
        app_build_args("Linux", "v1.0.0-beta.1", ""),
        [&["tauri", "build"][..], &overlay[..], &end[..]].concat()
    );
}

/// Runs finalize's SHA256SUMS step over `bundles` for `tag`.
fn finalize_checksums(tag: &str, bundles: &[&str]) -> std::process::Output {
    let script = step_script(
        &job(&read(".github/workflows/release.yml"), "finalize"),
        "SHA256SUMS and upload to the draft",
    );
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    std::fs::create_dir(d.join("bundles")).unwrap();
    std::fs::create_dir(d.join("cli")).unwrap();
    write_bundles(&d.join("bundles"), bundles);
    std::fs::write(d.join("cli").join("coverly_1.0.0_linux_x64"), "cli").unwrap();
    std::fs::write(d.join("latest.json"), "{}").unwrap();
    let bin = fake_bin(&["gh"]);
    Command::new("bash")
        .arg("-c")
        .arg(&script)
        .current_dir(d)
        .env("PATH", with_fake_bin(bin.path()))
        .env("GITHUB_REF_NAME", tag)
        .env("REPO", "MAECLY/coverly-roms")
        .env("GH_TOKEN", "x")
        .env("GITHUB_STEP_SUMMARY", d.join("summary.md"))
        .output()
        .unwrap()
}

#[test]
fn finalize_requires_the_msi_only_for_a_stable_release() {
    if !scripts_runnable() {
        return;
    }
    let no_msi = [
        "Coverly-ROMs_1.0.0_mac_arm.dmg",
        "Coverly-ROMs_1.0.0_mac_arm.app.tar.gz",
        "Coverly-ROMs_1.0.0_windows_x64-setup.exe",
        "Coverly-ROMs_1.0.0_linux_x64.AppImage",
        "Coverly-ROMs_1.0.0_linux_x64.deb",
    ];
    let beta = finalize_checksums("v1.0.0-beta.1", &no_msi);
    assert!(
        beta.status.success(),
        "{}",
        String::from_utf8_lossy(&beta.stderr)
    );
    let stable = finalize_checksums("v1.0.0", &no_msi);
    assert!(!stable.status.success());
    assert!(String::from_utf8_lossy(&stable.stdout).contains("msi"));
    // The ARM64 .msi alone does not stand in for the x64 one.
    let mut arm_msi = no_msi.to_vec();
    arm_msi.push("Coverly-ROMs_1.0.0_windows_arm.msi");
    let stable = finalize_checksums("v1.0.0", &arm_msi);
    assert!(!stable.status.success());
    assert!(String::from_utf8_lossy(&stable.stdout).contains("_windows_x64"));
    // The x64 .msi is enough: the ARM64 one depends on .NET 3.5 (step
    // netfx), and finalize says which way it went.
    let mut with_msi = no_msi.to_vec();
    with_msi.push("Coverly-ROMs_1.0.0_windows_x64.msi");
    let stable = finalize_checksums("v1.0.0", &with_msi);
    assert!(
        stable.status.success(),
        "{}",
        String::from_utf8_lossy(&stable.stderr)
    );
    let log = String::from_utf8_lossy(&stable.stdout);
    assert!(log.contains("Windows ARM64 .msi: no"), "{log}");
    with_msi.push("Coverly-ROMs_1.0.0_windows_arm.msi");
    let stable = finalize_checksums("v1.0.0", &with_msi);
    assert!(stable.status.success());
    let log = String::from_utf8_lossy(&stable.stdout);
    assert!(
        log.contains("::notice::7 app files; Windows ARM64 .msi: yes"),
        "{log}"
    );
}

#[test]
fn the_guard_checks_the_signing_key_without_reading_it() {
    let wf = read(".github/workflows/release.yml");
    let guard = job(&wf, "guard");
    assert!(guard.contains("${{ secrets.TAURI_SIGNING_PRIVATE_KEY != '' }}"));
    assert!(!guard.contains("secrets.TAURI_SIGNING_PRIVATE_KEY }}"));
    if !scripts_runnable() {
        return;
    }
    let script = step_script(&guard, "Signing key must be configured");
    for (set, ok) in [("true", true), ("false", false)] {
        let out = Command::new("bash")
            .arg("-c")
            .arg(&script)
            .env("SIGNING_KEY_SET", set)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), ok, "{set}");
    }
}

/// Fixture files get a fixed mtime so a run on the Windows CI leg and one on
/// macOS see the same tree.
fn write_pinned(path: &Path, body: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000))
        .unwrap();
}

/// (release suffix, os, arch): the six platforms of spec §4.
const PLATFORMS: [(&str, &str, &str); 6] = [
    ("mac_arm", "darwin", "aarch64"),
    ("mac_intel", "darwin", "x86_64"),
    ("windows_x64", "windows", "x86_64"),
    ("windows_arm", "windows", "aarch64"),
    ("linux_x64", "linux", "x86_64"),
    ("linux_arm", "linux", "aarch64"),
];

/// Lays out what `actions/download-artifact` writes (one folder per build
/// artifact, Tauri's and Cargo's names) for version `v`, with or without the
/// two Windows `.msi` files.
fn downloaded_builds(root: &Path, v: &str, msi: bool) {
    let mut files: Vec<(String, String)> = vec![
        (
            "app-darwin-aarch64".into(),
            format!("Coverly.ROMs_{v}_aarch64.app.tar.gz"),
        ),
        (
            "app-darwin-aarch64".into(),
            format!("Coverly.ROMs_{v}_aarch64.dmg"),
        ),
        (
            "app-darwin-x86_64".into(),
            format!("Coverly.ROMs_{v}_x64.app.tar.gz"),
        ),
        (
            "app-darwin-x86_64".into(),
            format!("Coverly.ROMs_{v}_x64.dmg"),
        ),
        (
            "app-windows-x86_64".into(),
            format!("Coverly.ROMs_{v}_x64-setup.exe"),
        ),
        (
            "app-windows-aarch64".into(),
            format!("Coverly.ROMs_{v}_arm64-setup.exe"),
        ),
        (
            "app-linux-x86_64".into(),
            format!("Coverly.ROMs_{v}_amd64.AppImage"),
        ),
        (
            "app-linux-x86_64".into(),
            format!("Coverly.ROMs_{v}_amd64.deb"),
        ),
        (
            "app-linux-aarch64".into(),
            format!("Coverly.ROMs_{v}_aarch64.AppImage"),
        ),
        (
            "app-linux-aarch64".into(),
            format!("Coverly.ROMs_{v}_arm64.deb"),
        ),
    ];
    if msi {
        files.push((
            "app-windows-x86_64".into(),
            format!("Coverly.ROMs_{v}_x64_en-US.msi"),
        ));
        files.push((
            "app-windows-aarch64".into(),
            format!("Coverly.ROMs_{v}_arm64_en-US.msi"),
        ));
    }
    for (_suffix, os, arch) in PLATFORMS {
        let ext = if os == "windows" { ".exe" } else { "" };
        files.push((
            format!("cli-{os}-{arch}"),
            format!("coverly-{v}-{os}-{arch}{ext}"),
        ));
    }
    for (artifact, name) in files {
        write_pinned(&root.join(&artifact).join(&name), name.as_bytes());
    }
}

/// Spec §4: the release names `stage-builds` must produce, sorted, as
/// (bundles, cli).
fn release_files(v: &str, msi: bool) -> (Vec<String>, Vec<String>) {
    let mut bundles = Vec::new();
    let mut cli = Vec::new();
    for (suffix, os, _arch) in PLATFORMS {
        let kinds: &[&str] = match os {
            "darwin" => &[".app.tar.gz", ".dmg"],
            "windows" if msi => &["-setup.exe", ".msi"],
            "windows" => &["-setup.exe"],
            _ => &[".AppImage", ".deb"],
        };
        for kind in kinds {
            bundles.push(format!("Coverly-ROMs_{v}_{suffix}{kind}"));
        }
        let ext = if os == "windows" { ".exe" } else { "" };
        cli.push(format!("coverly_{v}_{suffix}{ext}"));
    }
    bundles.sort();
    cli.sort();
    (bundles, cli)
}

fn stage_builds(root: &Path, version: &str) -> std::process::Output {
    tool(&[
        "stage-builds",
        "--from",
        root.join("downloads").to_str().unwrap(),
        "--bundles",
        root.join("bundles").to_str().unwrap(),
        "--cli",
        root.join("cli").to_str().unwrap(),
        "--version",
        version,
    ])
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|it| {
            it.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn stage_builds_renames_every_platform() {
    if python().is_none() {
        return;
    }
    for (v, msi, n_bundles) in [("1.0.0", true, 12), ("1.0.0-beta.1", false, 10)] {
        let dir = tempfile::tempdir().unwrap();
        downloaded_builds(&dir.path().join("downloads"), v, msi);
        let out = stage_builds(dir.path(), v);
        assert!(
            out.status.success(),
            "{v}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let (bundles, cli) = release_files(v, msi);
        assert_eq!(bundles.len(), n_bundles, "{v}");
        assert_eq!(listing(&dir.path().join("bundles")), bundles, "{v}");
        assert_eq!(listing(&dir.path().join("cli")), cli, "{v}");
        // Content is copied byte for byte from the file it was renamed from.
        let staged = std::fs::read(
            dir.path()
                .join("bundles")
                .join(format!("Coverly-ROMs_{v}_windows_arm-setup.exe")),
        )
        .unwrap();
        assert_eq!(
            staged,
            format!("Coverly.ROMs_{v}_arm64-setup.exe").as_bytes()
        );
        let staged = std::fs::read(
            dir.path()
                .join("cli")
                .join(format!("coverly_{v}_mac_intel")),
        )
        .unwrap();
        assert_eq!(staged, format!("coverly-{v}-darwin-x86_64").as_bytes());
    }
}

#[test]
fn release_tools_stage_each_build_only_from_its_own_artifact() {
    if python().is_none() {
        return;
    }
    // A stable release: every artifact holds exactly its platform's files.
    let dir = tempfile::tempdir().unwrap();
    downloaded_builds(&dir.path().join("downloads"), "1.0.0", true);
    let out = stage_builds(dir.path(), "1.0.0");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        listing(&dir.path().join("bundles")),
        release_files("1.0.0", true).0
    );
    assert_eq!(
        listing(&dir.path().join("cli")),
        release_files("1.0.0", true).1
    );

    // A stable release whose ARM64 runner had no .NET Framework 3.5: the
    // ARM64 build hands over its -setup.exe alone, and 11 app files stage.
    let dir = tempfile::tempdir().unwrap();
    let downloads = dir.path().join("downloads");
    downloaded_builds(&downloads, "1.0.0", true);
    std::fs::remove_file(downloads.join("app-windows-aarch64/Coverly.ROMs_1.0.0_arm64_en-US.msi"))
        .unwrap();
    let out = stage_builds(dir.path(), "1.0.0");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut expected = release_files("1.0.0", true).0;
    expected.retain(|n| n != "Coverly-ROMs_1.0.0_windows_arm.msi");
    assert_eq!(expected.len(), 11);
    assert_eq!(listing(&dir.path().join("bundles")), expected);

    // A beta has no .msi (WiX), and stages fine without it.
    let dir = tempfile::tempdir().unwrap();
    downloaded_builds(&dir.path().join("downloads"), "1.0.0-beta.1", false);
    let out = stage_builds(dir.path(), "1.0.0-beta.1");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        listing(&dir.path().join("bundles")),
        release_files("1.0.0-beta.1", false).0
    );

    // Each tampering fails and stages nothing.
    type Tamper = fn(&Path);
    let cases: [(&str, Tamper, &str); 13] = [
        (
            "a stable release without the x64 .msi",
            |d| {
                std::fs::remove_file(d.join("app-windows-x86_64/Coverly.ROMs_1.0.0_x64_en-US.msi"))
                    .unwrap()
            },
            "app-windows-x86_64: no .msi file",
        ),
        (
            "two ARM64 .msi locales (optional is zero or one)",
            |d| {
                write_pinned(
                    &d.join("app-windows-aarch64/Coverly.ROMs_1.0.0_arm64_es-ES.msi"),
                    b"x",
                )
            },
            "app-windows-aarch64: more than one .msi",
        ),
        (
            "an x64 .msi in the ARM64 artifact",
            |d| {
                std::fs::rename(
                    d.join("app-windows-aarch64/Coverly.ROMs_1.0.0_arm64_en-US.msi"),
                    d.join("app-windows-aarch64/Coverly.ROMs_1.0.0_x64_en-US.msi"),
                )
                .unwrap()
            },
            "app-windows-aarch64: unexpected file Coverly.ROMs_1.0.0_x64_en-US.msi",
        ),
        (
            "an extra artifact",
            |d| write_pinned(&d.join("app-zzz/Coverly.ROMs_1.0.0_universal.dmg"), b"evil"),
            "app-zzz",
        ),
        (
            "another platform's file in an artifact",
            |d| {
                write_pinned(
                    &d.join("app-darwin-aarch64/Coverly.ROMs_1.0.0_x64.dmg"),
                    b"evil",
                )
            },
            "app-darwin-aarch64",
        ),
        (
            "a missing artifact",
            |d| std::fs::remove_dir_all(d.join("app-windows-aarch64")).unwrap(),
            "app-windows-aarch64",
        ),
        (
            "a missing file",
            |d| {
                std::fs::remove_file(d.join("app-linux-aarch64/Coverly.ROMs_1.0.0_arm64.deb"))
                    .unwrap()
            },
            "app-linux-aarch64",
        ),
        (
            "a second file of one kind",
            |d| {
                std::fs::write(
                    d.join("app-linux-x86_64/Coverly.ROMs_1.0.0_amd64.x.deb"),
                    "x",
                )
                .unwrap()
            },
            "app-linux-x86_64",
        ),
        (
            "a signature handed over",
            |d| {
                write_pinned(
                    &d.join("app-windows-aarch64/Coverly.ROMs_1.0.0_arm64-setup.exe.sig"),
                    b"x",
                )
            },
            "app-windows-aarch64",
        ),
        (
            "a CLI of another version",
            |d| {
                std::fs::rename(
                    d.join("cli-linux-x86_64/coverly-1.0.0-linux-x86_64"),
                    d.join("cli-linux-x86_64/coverly-0.9.0-linux-x86_64"),
                )
                .unwrap()
            },
            "cli-linux-x86_64",
        ),
        (
            "the old universal artifact",
            |d| {
                write_pinned(
                    &d.join("app-macos-universal/Coverly.ROMs_1.0.0_universal.dmg"),
                    b"old",
                )
            },
            "app-macos-universal",
        ),
        (
            "two .msi locales",
            |d| {
                write_pinned(
                    &d.join("app-windows-x86_64/Coverly.ROMs_1.0.0_x64_es-ES.msi"),
                    b"x",
                )
            },
            "more than one .msi",
        ),
        (
            "a symlink under a valid name",
            |d| {
                // The real AppImage is swapped for a link with the same
                // name, so only the symlink check can refuse it.
                let real = d.join("app-linux-x86_64/Coverly.ROMs_1.0.0_amd64.AppImage");
                // Outside the downloads folder, so the artifact list is
                // unchanged and the link points at a regular file.
                let outside = d.parent().unwrap().join("outside.AppImage");
                std::fs::rename(&real, &outside).unwrap();
                #[cfg(unix)]
                std::os::unix::fs::symlink(&outside, &real).unwrap();
                // Windows needs a privilege to create a symlink; a folder
                // under the valid name is refused by the same branch.
                #[cfg(not(unix))]
                std::fs::create_dir(&real).unwrap();
            },
            "app-linux-x86_64: unexpected file Coverly.ROMs_1.0.0_amd64.AppImage",
        ),
    ];
    for (what, tamper, names) in cases {
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("downloads");
        downloaded_builds(&downloads, "1.0.0", true);
        tamper(&downloads);
        let out = stage_builds(dir.path(), "1.0.0");
        assert!(!out.status.success(), "{what}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("::error::") && err.contains(names),
            "{what}: {err}"
        );
        assert!(!err.contains("Traceback"), "{what}");
        assert!(listing(&dir.path().join("bundles")).is_empty(), "{what}");
        assert!(listing(&dir.path().join("cli")).is_empty(), "{what}");
    }

    // A version GitHub would rewrite in an asset name (`+` becomes `.`)
    // stages nothing: the url in latest.json would not match the asset.
    let dir = tempfile::tempdir().unwrap();
    downloaded_builds(&dir.path().join("downloads"), "1.0.0+build.1", true);
    let out = stage_builds(dir.path(), "1.0.0+build.1");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("GitHub would rewrite"), "{err}");
    assert!(!err.contains("Traceback"), "{err}");
    assert!(listing(&dir.path().join("bundles")).is_empty());
    assert!(listing(&dir.path().join("cli")).is_empty());

    // A stable release must ship its .msi.
    let dir = tempfile::tempdir().unwrap();
    downloaded_builds(&dir.path().join("downloads"), "1.0.0", false);
    let out = stage_builds(dir.path(), "1.0.0");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains(".msi"));
}

#[test]
fn stage_builds_only_writes_into_empty_folders() {
    if python().is_none() {
        return;
    }
    // finalize uploads `bundles/*` and `cli/*` whole: a file already there
    // (a stray one, or a link under a release name pointing elsewhere) would
    // be uploaded, or written through, so stage-builds refuses to start.
    let dir = tempfile::tempdir().unwrap();
    downloaded_builds(&dir.path().join("downloads"), "1.0.0", true);
    let bundles = dir.path().join("bundles");
    write_pinned(&bundles.join("stray.txt"), b"stray");
    let out = stage_builds(dir.path(), "1.0.0");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("is not empty"), "{err}");
    assert_eq!(listing(&bundles), ["stray.txt"]);
    assert!(listing(&dir.path().join("cli")).is_empty());

    #[cfg(unix)]
    {
        let dir = tempfile::tempdir().unwrap();
        downloaded_builds(&dir.path().join("downloads"), "1.0.0", true);
        let cli = dir.path().join("cli");
        std::fs::create_dir_all(&cli).unwrap();
        let outside = dir.path().join("outside");
        std::os::unix::fs::symlink(&outside, cli.join("coverly_1.0.0_linux_x64")).unwrap();
        let out = stage_builds(dir.path(), "1.0.0");
        assert!(!out.status.success());
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("is not empty"), "{err}");
        assert!(!outside.exists(), "a dangling link was written through");
        assert!(listing(&dir.path().join("bundles")).is_empty());
    }
}

#[test]
fn finalize_downloads_every_build_separately_and_stages_them_by_name() {
    let finalize = job(&read(".github/workflows/release.yml"), "finalize");
    assert!(
        !finalize.contains("merge-multiple"),
        "one artifact must not overwrite another's files"
    );
    assert!(finalize.contains("stage-builds --from downloads"));
}

/// The landing (MAECLY/coverly-roms-landing) fills its download links from
/// the latest release, so publishing one here asks Vercel to rebuild it.
#[test]
fn landing_redeploys_when_a_release_is_published() {
    let wf = read(".github/workflows/landing-redeploy.yml");
    let on = wf
        .split_once("\non:\n")
        .unwrap()
        .1
        .split_once("\npermissions:")
        .unwrap()
        .0;
    assert!(on.contains("  release:\n    types: [published]\n"), "{on}");
    assert!(on.contains("  workflow_dispatch:"), "{on}");
    // Least privilege: the hook URL is the only credential.
    assert!(wf.contains("\npermissions: {}\n"));
    assert!(wf.contains("HOOK: ${{ secrets.VERCEL_DEPLOY_HOOK_URL }}"));
    assert!(wf.contains("if [ -z \"${HOOK:-}\" ]; then"));
    assert!(wf.contains("curl -fsS -X POST \"$HOOK\""));
    assert!(!wf.contains("uses:"), "no third-party action");
    assert!(!wf.contains("continue-on-error") && !wf.contains("|| true"));
}

/// A complete stable manifest for `v`, built the way finalize builds it:
/// stage-builds, real signatures from a test key, updater-manifest, add-cli,
/// with every file announced under `base`.
fn full_manifest(
    root: &Path,
    v: &str,
    key: &coverly_core::update::testing::TestKey,
    base: &str,
) -> PathBuf {
    downloaded_builds(&root.join("downloads"), v, true);
    let out = stage_builds(root, v);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let sign_dir = |d: &Path| {
        for name in listing(d) {
            if name.ends_with(".dmg") {
                continue;
            }
            let body = std::fs::read(d.join(&name)).unwrap();
            write_pinned(
                &d.join(format!("{name}.sig")),
                key.sign(&body, &name, Some(v)).as_bytes(),
            );
        }
    };
    sign_dir(&root.join("bundles"));
    sign_dir(&root.join("cli"));
    let latest = root.join("latest.json");
    let out = tool(&[
        "updater-manifest",
        "--dir",
        root.join("bundles").to_str().unwrap(),
        "--version",
        v,
        "--base-url",
        base,
        "--output",
        latest.to_str().unwrap(),
        "--pub-date",
        "2026-11-01T00:00:00Z",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = tool(&[
        "add-cli",
        "--manifest",
        latest.to_str().unwrap(),
        "--dir",
        root.join("cli").to_str().unwrap(),
        "--version",
        v,
        "--base-url",
        base,
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    latest
}

/// Every key of the `latest.json` that v0.2.0 published, with its file, as
/// `gh release view v0.2.0` lists them. Installed 0.1.0/0.2.0 copies were
/// served from these keys, so the new manifest must keep all of them.
const V0_2_0_KEYS: [(&str, &str); 18] = [
    ("cli-darwin-aarch64", "coverly-0.2.0-darwin-aarch64"),
    ("cli-darwin-x86_64", "coverly-0.2.0-darwin-x86_64"),
    ("cli-linux-aarch64", "coverly-0.2.0-linux-aarch64"),
    ("cli-linux-x86_64", "coverly-0.2.0-linux-x86_64"),
    ("cli-windows-x86_64", "coverly-0.2.0-windows-x86_64.exe"),
    ("darwin-aarch64", "Coverly.ROMs_0.2.0_universal.app.tar.gz"),
    (
        "darwin-aarch64-app",
        "Coverly.ROMs_0.2.0_universal.app.tar.gz",
    ),
    ("darwin-x86_64", "Coverly.ROMs_0.2.0_universal.app.tar.gz"),
    (
        "darwin-x86_64-app",
        "Coverly.ROMs_0.2.0_universal.app.tar.gz",
    ),
    ("linux-aarch64", "Coverly.ROMs_0.2.0_aarch64.AppImage"),
    (
        "linux-aarch64-appimage",
        "Coverly.ROMs_0.2.0_aarch64.AppImage",
    ),
    ("linux-aarch64-deb", "Coverly.ROMs_0.2.0_arm64.deb"),
    ("linux-x86_64", "Coverly.ROMs_0.2.0_amd64.AppImage"),
    ("linux-x86_64-appimage", "Coverly.ROMs_0.2.0_amd64.AppImage"),
    ("linux-x86_64-deb", "Coverly.ROMs_0.2.0_amd64.deb"),
    ("windows-x86_64", "Coverly.ROMs_0.2.0_x64-setup.exe"),
    ("windows-x86_64-msi", "Coverly.ROMs_0.2.0_x64_en-US.msi"),
    ("windows-x86_64-nsis", "Coverly.ROMs_0.2.0_x64-setup.exe"),
];

/// What an updater does with a file: the bundle kind for the app, an
/// executable or a bare binary for the CLI.
fn update_kind(name: &str) -> &'static str {
    [
        ".app.tar.gz",
        "-setup.exe",
        ".msi",
        ".AppImage",
        ".deb",
        ".exe",
    ]
    .into_iter()
    .find(|k| name.ends_with(k))
    .unwrap_or("binary")
}

/// Every key an installed copy asks for, with the file it must receive.
/// The app: tauri-plugin-updater ~2.14 (the version 0.1.0 and 0.2.0 ship)
/// looks up `{os}-{arch}-{installer}` first, then `{os}-{arch}`, arch being
/// the running binary's (a universal 0.2.0 build reports the chip it runs
/// on). The CLI: coverly_core::update::cli_platform_key(). The first 18 are
/// exactly the keys v0.2.0 published (`V0_2_0_KEYS`);
/// `the_shipped_updater_finds_and_verifies_every_app_update` drives the
/// plugin itself through the app ones.
const INSTALLED_KEYS: [(&str, &str); 22] = [
    ("darwin-aarch64", "Coverly-ROMs_{v}_mac_arm.app.tar.gz"),
    ("darwin-aarch64-app", "Coverly-ROMs_{v}_mac_arm.app.tar.gz"),
    ("darwin-x86_64", "Coverly-ROMs_{v}_mac_intel.app.tar.gz"),
    ("darwin-x86_64-app", "Coverly-ROMs_{v}_mac_intel.app.tar.gz"),
    ("windows-x86_64", "Coverly-ROMs_{v}_windows_x64-setup.exe"),
    (
        "windows-x86_64-nsis",
        "Coverly-ROMs_{v}_windows_x64-setup.exe",
    ),
    ("windows-x86_64-msi", "Coverly-ROMs_{v}_windows_x64.msi"),
    ("linux-x86_64", "Coverly-ROMs_{v}_linux_x64.AppImage"),
    (
        "linux-x86_64-appimage",
        "Coverly-ROMs_{v}_linux_x64.AppImage",
    ),
    ("linux-x86_64-deb", "Coverly-ROMs_{v}_linux_x64.deb"),
    ("linux-aarch64", "Coverly-ROMs_{v}_linux_arm.AppImage"),
    (
        "linux-aarch64-appimage",
        "Coverly-ROMs_{v}_linux_arm.AppImage",
    ),
    ("linux-aarch64-deb", "Coverly-ROMs_{v}_linux_arm.deb"),
    ("cli-darwin-aarch64", "coverly_{v}_mac_arm"),
    ("cli-darwin-x86_64", "coverly_{v}_mac_intel"),
    ("cli-windows-x86_64", "coverly_{v}_windows_x64.exe"),
    ("cli-linux-x86_64", "coverly_{v}_linux_x64"),
    ("cli-linux-aarch64", "coverly_{v}_linux_arm"),
    // New in this release (no installed copy asks yet; the next ones will).
    ("windows-aarch64", "Coverly-ROMs_{v}_windows_arm-setup.exe"),
    (
        "windows-aarch64-nsis",
        "Coverly-ROMs_{v}_windows_arm-setup.exe",
    ),
    ("windows-aarch64-msi", "Coverly-ROMs_{v}_windows_arm.msi"),
    ("cli-windows-aarch64", "coverly_{v}_windows_arm.exe"),
];

#[test]
fn installed_versions_find_their_update() {
    if python().is_none() {
        return;
    }
    use coverly_core::update::testing::TestKey;
    let key = TestKey::generate();
    let dir = tempfile::tempdir().unwrap();
    let v = "0.3.0";
    let base = format!("https://github.com/MAECLY/coverly-roms/releases/download/v{v}");
    let latest = full_manifest(dir.path(), v, &key, &base);
    let bytes = std::fs::read(&latest).unwrap();
    let m = coverly_core::update::parse_manifest(&bytes).expect("the CLI's parser reads it");
    assert_eq!(m.version, v);
    assert!(coverly_core::update::is_newer("0.2.0", &m.version));
    assert!(coverly_core::update::is_newer("0.1.0", &m.version));
    for (k, want) in INSTALLED_KEYS {
        let entry = m
            .platforms
            .get(k)
            .unwrap_or_else(|| panic!("no {k}: an installed copy would stop updating"));
        let name = entry.url.rsplit('/').next().unwrap();
        assert_eq!(name, want.replace("{v}", v), "{k}");
        // The signature is the real one of that very file, bound to v.
        let body = std::fs::read(
            dir.path()
                .join(if k.starts_with("cli-") {
                    "cli"
                } else {
                    "bundles"
                })
                .join(name),
        )
        .unwrap();
        coverly_core::update::verify::verify_signed(&body, &entry.signature, &key.public_b64(), v)
            .unwrap_or_else(|e| panic!("{k}: {e}"));
    }
    // Every key v0.2.0 served is still there, with a file of the same kind.
    for (k, was) in V0_2_0_KEYS {
        assert!(
            INSTALLED_KEYS.iter().any(|(i, _)| *i == k),
            "{k} not listed"
        );
        let now = m.platforms[k].url.rsplit('/').next().unwrap();
        assert_eq!(update_kind(now), update_kind(was), "{k}: {was} -> {now}");
    }
    // The CLI's own lookup, for every (os, arch) it can run on.
    for (os, arch) in [
        ("macos", "aarch64"),
        ("macos", "x86_64"),
        ("windows", "x86_64"),
        ("windows", "aarch64"),
        ("linux", "x86_64"),
        ("linux", "aarch64"),
    ] {
        let k = coverly_core::update::cli_platform_key_for(os, arch).unwrap();
        assert!(m.platforms.contains_key(&k), "{os}/{arch} -> {k}");
    }
    assert_eq!(
        m.platforms.len(),
        16 + 6,
        "16 app keys + 6 CLI keys, nothing else"
    );
}

#[test]
fn recovery_tools_still_read_a_v0_2_0_manifest() {
    if python().is_none() {
        return;
    }
    // The manifest v0.2.0 published (old names), as list-artifacts and
    // resign-manifest must keep reading it.
    let old = V0_2_0_KEYS;
    let dir = tempfile::tempdir().unwrap();
    let base = "https://github.com/MAECLY/coverly-roms/releases/download/v0.2.0";
    let platforms: serde_json::Map<String, serde_json::Value> = old
        .iter()
        .map(|(k, n)| {
            (
                (*k).to_string(),
                serde_json::json!({"url": format!("{base}/{n}"), "signature": "b2xk"}),
            )
        })
        .collect();
    let manifest = dir.path().join("latest.json");
    std::fs::write(
        &manifest,
        serde_json::json!({"version": "0.2.0", "platforms": platforms}).to_string(),
    )
    .unwrap();
    let out = tool(&["list-artifacts", "--manifest", manifest.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let listed: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(String::from)
        .collect();
    let mut want: Vec<String> = old.iter().map(|(_, n)| (*n).to_string()).collect();
    want.sort();
    want.dedup();
    assert_eq!(want.len(), 12, "7 app files + 5 CLI binaries");
    let mut got = listed.clone();
    got.sort();
    assert_eq!(got, want, "each file once");
    let sigs = dir.path().join("sigs");
    for name in &listed {
        write_pinned(&sigs.join(format!("{name}.sig")), b"bmV3");
    }
    let out = tool(&[
        "resign-manifest",
        "--manifest",
        manifest.to_str().unwrap(),
        "--sigdir",
        sigs.to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let m: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    for (k, _) in old {
        assert_eq!(m["platforms"][k]["signature"], "bmV3", "{k}");
    }
}

/// Serves `latest.json` and every staged file of `root` over loopback HTTP,
/// the way GitHub serves a release to an installed copy. Returns the base URL.
fn serve_release(root: PathBuf) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let root = root.clone();
            std::thread::spawn(move || answer_release_request(stream, &root));
        }
    });
    base
}

fn answer_release_request(mut stream: std::net::TcpStream, root: &Path) {
    use std::io::{BufRead, Write};
    let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
    let mut request = String::new();
    if reader.read_line(&mut request).is_err() {
        return;
    }
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) <= 2 {
            break;
        }
    }
    let name = request
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .trim_start_matches('/');
    let file = (!name.is_empty() && !name.contains(['/', '\\']) && !name.contains(".."))
        .then(|| {
            [root.to_path_buf(), root.join("bundles"), root.join("cli")]
                .into_iter()
                .map(|d| d.join(name))
                .find(|p| p.is_file())
        })
        .flatten();
    let (status, body) = match file {
        Some(p) => ("200 OK", std::fs::read(p).unwrap()),
        None => ("404 Not Found", Vec::new()),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
}

/// A mock app that reports `installed` as its version, with the real
/// `tauri-plugin-updater` (the ~2.14 that 0.1.0 and 0.2.0 ship).
fn installed_app(installed: &str) -> tauri::App<tauri::test::MockRuntime> {
    let mut ctx = tauri::test::mock_context(tauri::test::noop_assets());
    ctx.package_info_mut().version = installed.parse().unwrap();
    ctx.config_mut().plugins.0.insert(
        "updater".into(),
        serde_json::json!({ "pubkey": "unused", "endpoints": [] }),
    );
    tauri::test::mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(ctx)
        .expect("mock app")
}

/// The plugin itself (not a list of its keys) reads the new manifest, finds
/// each app key, downloads the file and checks its signature, as an
/// installed 0.1.0 or 0.2.0 copy does.
#[test]
fn the_shipped_updater_finds_and_verifies_every_app_update() {
    if python().is_none() {
        return;
    }
    use coverly_core::update::testing::TestKey;
    use tauri_plugin_updater::UpdaterExt;
    let key = TestKey::generate();
    let dir = tempfile::tempdir().unwrap();
    let v = "0.3.0";
    let base = serve_release(dir.path().to_path_buf());
    full_manifest(dir.path(), v, &key, &base);
    let endpoint = tauri::Url::parse(&format!("{base}/latest.json")).unwrap();
    let app_keys: Vec<(&str, String)> = INSTALLED_KEYS
        .iter()
        .filter(|(k, _)| !k.starts_with("cli-"))
        .map(|(k, want)| (*k, want.replace("{v}", v)))
        .collect();
    assert_eq!(app_keys.len(), 16);
    for installed in ["0.1.0", "0.2.0"] {
        let app = installed_app(installed);
        let check = |target: Option<&str>| {
            let mut builder = app
                .updater_builder()
                .pubkey(key.public_b64())
                .endpoints(vec![endpoint.clone()])
                .unwrap();
            if let Some(t) = target {
                builder = builder.target(t);
            }
            tauri::async_runtime::block_on(builder.build().unwrap().check())
                .unwrap_or_else(|e| panic!("{installed} on {target:?}: {e}"))
        };
        for (k, want) in &app_keys {
            let update =
                check(Some(k)).unwrap_or_else(|| panic!("{installed} on {k}: no update offered"));
            assert_eq!(update.version, v);
            let name = update
                .download_url
                .path_segments()
                .unwrap()
                .next_back()
                .unwrap();
            assert_eq!(name, want, "{installed} on {k}");
            // `download` refuses any byte whose signature does not verify.
            let bytes = tauri::async_runtime::block_on(update.download(|_, _| {}, || {}))
                .unwrap_or_else(|e| panic!("{installed} on {k}: {e}"));
            assert_eq!(
                bytes,
                std::fs::read(dir.path().join("bundles").join(want)).unwrap()
            );
        }
        // No target: the plugin's own `{os}-{arch}[-{installer}]` lookup here.
        let os = match std::env::consts::OS {
            "macos" => "darwin",
            other => other,
        };
        let host = format!("{os}-{}", std::env::consts::ARCH);
        if app_keys.iter().any(|(k, _)| *k == host) {
            let update = check(None).expect("the host's own key");
            let name = update
                .download_url
                .path_segments()
                .unwrap()
                .next_back()
                .unwrap();
            assert!(
                app_keys.iter().any(
                    |(k, want)| (*k == host || k.starts_with(&format!("{host}-"))) && want == name
                ),
                "{installed} on {host}: {name}"
            );
        }
    }
}
