# How long CI takes, and why it is built this way

> **TL;DR.** A pull request waited 50 to 65 minutes, almost all of it for Windows. Three things were behind it: each of the 340 test programs ran alone, one after another, on a machine with four processors; on Windows the tests wrote on the slow disk; and a cache of 3 GB for each system held mostly what every commit has to build again. Now the tests run at the same time, Windows shares them between two machines, and each run checks what its change needs. Every test still runs on Linux in each pull request that touches code, and on the three systems on `main` and `release/**`.
>
> What each job does is in [ci-cd.md](./ci-cd.md). Written on 2027-01-02.

## Measured

Before: four complete green runs of 2027-01-02 (53236112687, 53239854771, 53245991205 and 53247994330), with a cache. The detail is of 53245991205.

| | Before | 30 jobs, no cache | 30 jobs, cache | 17 jobs, cache |
|---|---|---|---|---|
| Run | the four above | 53258661476 | 53264818949 | 53266842131 |
| The whole run | 57–65 min | 31 min | 18 min | 27 min, 5 of them waiting for a macOS machine |
| Windows, until its last test | 57–65 min | 18 min | 16 min | 22 min |
| macOS, backend | 47–56 min | 31 min | 18 min | 22 min, and 5 waiting |
| Linux, backend | 22–38 min | 20 min | 10 min | 10 min |
| Frontend | 7–11 min | failed | 5 min | 11 min |
| The full set, on `C:` | the same as any other | to be measured | to be measured | to be measured |

**What we have is the last column.** The run without cache ended red: three Windows tests and the frontend ones, by mistakes of this change that are fixed. The other two passed whole.

The machines vary a lot. Nothing changed for the macOS backend between the last two columns, and its tests took 591 s in one and 677 s in the other; the same quarter of the Windows tests took 260 s in one run and 498 s in another. So read these as "around 20 minutes, and some more if there is a queue", not as exact numbers.

The caches of the repository were 10.6 GB, over the limit of 10 GB. The new ones are 2.4 GB for the three systems.

With the cache, no crate of others is compiled again in the backend jobs, of any system. In the last run one job did compile 31 of them, in less than a minute: the macOS one of `hfs+,apfs,apfs-cs`, which builds without the app, and Cargo then asks those crates for other features. Building the app there too would take as long.

A pull request with only documents has not been measured. It waits for the frontend tests: about 11 minutes.

Where the time went, in minutes:

| | Windows | macOS | Linux |
|---|---|---|---|
| clippy | 2.3 | 2.1 | 1.1 |
| Building the tests | 8.2 | 7.1 | 3.5 |
| Running the tests | 51.8 | 23.5 | 16.1 |
| Tests on disk images | other jobs | 16.5 in the same job | other jobs |

The slowest programs, in seconds:

| Program | Windows | Linux | Goes with |
|---|---|---|---|
| `devices_change` | 618 | 87 | the disk |
| `devices_put_back` | 285 | 36 | the disk |
| `library_move_scale` | 155 | 68 | the disk and SQLite |
| `devices_scale` | 128 | 53 | SQLite |
| `archive_garbled` | 110 | 90 | the processor |
| `devices_remove` | 98 | 18 | the disk |
| `library_schema_v11` | 26 | 0.6 | the disk |

What only computes takes about the same on Windows and on Linux. What writes and flushes takes from 3 to 40 times more on Windows. So the problem there was the disk more than the tests.

## What was already right

- The whole workspace on the three systems, with `fail-fast: false`.
- Actions pinned by their full SHA, `contents: read`, no secrets, no credentials left in the checkout. It is what GitHub asks for ([secure use](https://docs.github.com/en/actions/reference/security/secure-use)).
- A new commit cancels the old run of its pull request, and never one of `main` ([concurrency](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)).
- No debug information in the tests.

## What was wrong

- **One program at a time.** `cargo test` runs the test programs one after another, and only the tests inside each one at the same time. With 340 programs, most of the time one processor works and three wait.
- **The temporary folder on Windows.** It is on `C:`, and the runner has a faster `D:`. uv and pip measured the same ([uv's script](https://github.com/astral-sh/uv/blob/main/.github/workflows/setup-dev-drive.ps1), [pip, up to 30 % less](https://ichard26.github.io/blog/2025/03/faster-pip-ci-on-windows-d-drive)).
- **The cache.** It kept all of `target/`, with our own crates and test programs, which the next commit builds again. It was saved under a key that only changes with `Cargo.lock`, so it was also old. Three of 3 GB, and three more for each pull request, went over the 10 GB of the repository, and GitHub then deletes the ones not used for longest ([limits and eviction](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching)). What a pull request saves only serves that pull request.
- **Old Rust versions in the cache.** The key did not say which one had built it.
- **The same work for any change.** A document was tested for an hour on three systems.
- **No time limit** for most of the jobs: one that hangs held its machine for up to 6 hours.

## What was done

| Change | Why, and source |
|---|---|
| [cargo-nextest](https://nexte.st/) runs the tests | It runs the tests of every program at the same time, each one in a process ([how it works](https://nexte.st/docs/design/how-it-works/)) |
| Windows: built once, run on two machines | [Archives](https://nexte.st/docs/ci-features/archiving/) and [`--partition slice:n/2`](https://nexte.st/docs/ci-features/partitioning/), which deals out the tests one by one |
| Windows: temporary folder on `D:` in a pull request, only if it is NTFS | See below |
| Windows: the tests are linked with the LLD that comes with Rust | 340 programs to link. Rust does it by itself on Linux [since 1.90](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/). Releases keep Microsoft's linker |
| The crates of others, optimized for the tests | [`profile.test.package."*"`](https://doc.rust-lang.org/cargo/reference/profiles.html#overrides): SQLite, the decoders and the checksums. They are built when `Cargo.lock` or Rust change |
| The cache: only the crates of others, by Rust version, saved only by `main` | What [Swatinem/rust-cache](https://github.com/Swatinem/rust-cache#cache-details) does, in [a script of ours](../../scripts/ci/trim-target.sh) and with no new action |
| `CARGO_INCREMENTAL=0` | It only helps who builds again in the same folder; rust-cache sets it too |
| macOS: the disk images out of the backend | In the two macOS jobs of `disks` |
| clippy of Windows in a job of its own | The tests do not wait for it |
| Each run checks what its change needs | The `plan` job, as [uv](https://github.com/astral-sh/uv/blob/main/.github/workflows/plan.yml) does. Not `paths:` in the workflow: a check that never starts [stays pending](https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/collaborating-on-repositories-with-code-quality-features/troubleshooting-required-status-checks) if it is required one day |
| A time limit for every job | Twice what it should take, or more |

### Is a process for each test safe here?

Yes, and for some of them it is better. Several files have a lock because a log of the app is one for the whole process, and with a process each they no longer share it. The servers of the tests ask the system for a free port, and the folders are temporary ones with names of their own. `cargo test` already ran the tests of a file at the same time, so the machine is not busier than it was inside one file.

What does change is for those that measure time or memory (`devices_scale`, `library_scale`, `library_move_scale` and `archive_fuzz_property`): they used to have the machine for themselves. They still do, with `threads-required` in [`.config/nextest.toml`](../../.config/nextest.toml). No limit was raised and no test is tried twice. `library_move_scale` compares two measures, and failed once on a slow macOS machine (run 53269681917: 10.7 times as long for four times the games, and the limit is 10). Now, only when it goes over, it measures again with new data, up to three rounds, and the fastest time of each step counts. Growth that is really quadratic is about 16 times in every round, and still fails.

nextest does not run the examples of the documentation (doctests). There are none today; whoever writes the first one has to add `cargo test --doc`.

### Few jobs

GitHub Free runs [twenty jobs at a time, five of them of macOS](https://docs.github.com/en/actions/reference/limits), for all the pull requests together. The first version of this had thirty: one run alone did not fit, and with two branches open the last ones waited. Now they are seventeen, three of macOS:

- Each job of `disks` builds its tests and runs its formats one after another. Linux needs one minute for each format, so one job does the eight. On Windows each takes from five to ten, so they stay apart. [`disk-formats.sh`](../../scripts/ci/disk-formats.sh) goes on after one that fails, and writes how each one ended on the page of the run.
- The Windows tests use two machines. With four, three of them ended in three minutes, and each one spends one more to get ready. With two they take 12 and 14.
- The frontend tests use one: 11 minutes, and 4 and 5 [with two](https://vitest.dev/guide/improving-performance#sharding). The Rust ones take longer, so nobody waits for them but a pull request with only documents.

One run alone is slower this way: 27 minutes against 18, though 5 of them were a queue. It is still the choice, because the limit is for all the pull requests: with thirty jobs two branches need sixty places, and there are twenty. If some day there is only one branch at a time, more Windows machines is the first thing to try.

### When macOS could not make a disk

In runs 53269682438 and 53269681917 a macOS job failed with `hdiutil: create failed - Resource busy` while it made an empty image, before Coverly did anything. Run 53261913396 failed at the same step, when our script still hid the message. To write the partitions `hdiutil create` attaches the image itself, and lets it go at once. We take it that the system was still looking at the new disk then. Our script does not cause it: it makes one disk at a time, and the one before is gone when its detach ends (looked at on a Mac).

So [`card-file-dmg.sh`](../../scripts/dev/card-file-dmg.sh) makes the image again, up to five times and only for that message. Each time is a notice on the page of the run. Nothing that comes after the disk is made is tried again, and no test is.

### The archive of the Windows tests

It was 1518 MB, and [the Free plan has 500 MB](https://docs.github.com/en/billing/concepts/product-billing/github-actions) for artifacts. It is counted by the hour over the month, so what matters is how long it stays. We have not found it said clearly whether a public repository is exempt. There was no debug information in it to take out. [`shrink-archive.sh`](../../scripts/ci/shrink-archive.sh) leaves it at 700 MB: it takes out what only the linker needs, and compresses with a window that sees how much the programs look like each other. Deleting an artifact needs `actions: write`, and replacing it does not, so the last job replaces it with an empty file. If a Windows machine fails it stays, to run that one again, and goes by itself in a day.

### The disk of Windows

Measured on four machines, in seconds of tests for each:

| Temporary folder | Run | Each machine |
|---|---|---|
| `C:` | 53261913396 | 580, 665, 667, 1037 |
| `D:` | 53258661476 | 147, 185, 207, 260 |
| `D:` | 53264818949 | 123, 137, 171, 498 |

The 498 is the same tests as the 260, on a slower machine: it happens. On two machines, with `D:`, they took 650 and 786.

A pull request uses `D:`. The full set keeps `C:`, where the temporary folder of our users is, because the app does not treat the disk of the system like the others: three tests failed on `D:` because it names the disk `D:`, as it should, and they expected the folder's name. They now know both cases, and each one still asks for one exact name.

Our users have NTFS. During some weeks of 2026 the `D:` of the runners was ReFS, and GitHub undid it because it broke things ([runner-images#15315](https://github.com/actions/runner-images/issues/15315)). A test on ReFS does not say what happens on NTFS, so [`windows-temp.ps1`](../../scripts/ci/windows-temp.ps1) uses `D:` only if it is NTFS, and says so with a warning if not. Then the run is slower, and right. The script also keeps in `TEMP` a short name with `~`, as the one of the system: a path that is not the one Windows gives back is a case worth testing.

### Which tests only run on Linux in a pull request

Six programs, chosen by what they do and not by their name. They took 8 of the 52 minutes of Windows. The list and its rules are in [`.config/nextest.toml`](../../.config/nextest.toml).

Other pure logic stays on the three systems, on purpose: 23 files never touch a disk, but together they took 35 seconds of the 52 minutes. Taking them out saves nothing and would make the list longer. `library_schema_*`, `dedupe_*`, `library_move_*` and the rest of `devices_*` stay because they are about paths, files and the state of the app. In January 2027 a change passed everything on macOS and broke eight tests only on Windows, in programs that compare locations.

## What was left out

| Idea | Why not now |
|---|---|
| **One test program instead of 340** | [matklad](https://matklad.github.io/2021/02/27/delete-cargo-integration-tests.html) explains why it builds faster, and it is what would cut the build the most. But it moves every test file, with two big branches open, and some need to be apart (one replaces the allocator, others change variables of the process). It is the next step to study |
| [sccache](https://github.com/mozilla/sccache/blob/main/docs/Rust.md) | It does not keep what goes through the linker, and that includes every test program: what takes time here. For the crates of others the cache is enough |
| mold | Linux already uses LLD, and Linux is not the slow one |
| A Dev Drive | It is ReFS: see above. uv saw no gain over `D:` on these machines |
| Turning the antivirus off | It may save time on Windows, but it is a protection, and our tests also find what happens with it on |
| A disk in memory on macOS or Linux | Faster, but it is not the disk of our users |
| [Merge queue](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue) | It is free for a public repository of an organization, but it tests each change once more. It makes sense with many people merging |
| Not running on `main` what the pull request has just run | The run of `main` is now the complete one, it saves the cache, and nobody waits for it |
| More macOS machines for the tests | Five at a time for everything; runs have been cancelled for lack of one |
| Bigger runners | They are paid |
| Optimizing our own crates for the tests | It would make each build slower. To be measured |

## If it gets slow again

1. Open the run and look for the slowest job. In `backend` and `windows-tests`, nextest ends with the tests that took over a minute.
2. Look at the caches: `gh cache list --limit 100`. They should be far under 10 GB, all of them of `main` but the one of pnpm.
3. Is there a warning about `D:` in `windows-tests`?
