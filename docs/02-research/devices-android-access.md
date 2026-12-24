# Reaching an Android handheld from macOS, Windows and Linux

Research for block 4 of `TODO.md` («Sincronizar con dispositivos»). All sources were read on 2026-12-22 unless a line says otherwise. **No device was connected or probed for this document.** Every hardware result quoted here is somebody else's, with its source.

How claims are marked:

- **[code]**: read in the source code of the project named.
- **[maintainer]**: a hardware result reported by the `mtp-rs` project.
- **[probe]**: run for this document against `mtp-rs`'s virtual device, with no hardware.
- **[inference]**: a conclusion of ours. Check it before relying on it.
- **[unconfirmed]**: found in a weak source, or not found.

> **Updated the same day.** Miguel chose the cable with the console in debug mode. [devices-adb](devices-adb.md) studies that route and replaces points 2 and 4 below, «ADB» in section 9 and the order in section 11. What this dossier says of MTP still holds for the later route without debug mode. The file on the card (section 8, point 5) is designed in [devices-card-index](devices-card-index.md).

## 1. Short answer

1. **Treat the SD card in a reader as the first-class route.** It is an ordinary volume, so it uses the disk, identity, undo and resume code Coverly already has. It is also the only route here that needs no new dependency.
2. **Use MTP through `mtp-rs` as the cable route**, on all three systems, behind a device-access layer of our own. It is pure Rust, `MIT OR Apache-2.0`, and actively maintained. It uses raw USB on macOS and Linux, and Windows' own MTP driver on Windows.
3. **Do not bundle libmtp.** The licence allows it, but it adds obligations and a C toolchain, and the `mtp-rs` README says it does not run on Windows.
4. **Do not build ADB now.** Keep it as a possible later "advanced" route. It needs developer options and USB debugging on the user's device.
5. **Do not build an SMB or WebDAV client now.** If the user has already mounted a network share, treat it as a folder.
6. **MTP is not a file system.** It has no safe overwrite, no stable file handles and no hashes, and dates are unreliable. The sync engine must be designed for that (section 4).

Three findings change the plan written in `TODO.md`:

- **MTP storage ids cannot identify an SD card.** Android numbers them 1, 2, 3… in the order they are added, and sends an empty volume identifier (section 8).
- **`Android/data` should be reachable over MTP on stock Android**, despite scoped storage. The restriction is aimed at other apps, not at the MTP service (section 5).
- **Android File Transfer is no longer the main obstacle on macOS.** The main one is `ptpcamerad`, a macOS service (section 6).

## 2. `mtp-rs`

### State of the project

| | |
|---|---|
| Latest version | 0.43.1, 2026-12-08 ([crates.io](https://crates.io/crates/mtp-rs)). `TODO.md` cites 0.32.0. |
| Licence | `MIT OR Apache-2.0`; compatible with our AGPL-3.0-only (`docs/09-legal/license.md`) |
| Minimum Rust | 1.90. Coverly declares 1.93, so it fits. |
| First release | 2026-02-20: less than a year old |
| Activity | Last push 2026-12-21; 2 open issues; 55 stars ([GitHub API](https://api.github.com/repos/vdavid/mtp-rs)) |
| Maintainer | In effect one person: 434 commits, against 5 for each of the next human contributors. `SECURITY.md` says "I'm one person". |
| Stability | Pre-1.0: a minor version may break the API. The last breaking release was 0.38.0 (2026-11-06). Only the latest release gets fixes ([stability.md](https://github.com/vdavid/mtp-rs/blob/main/docs/stability.md)). |
| Used by | Cmdr, Android Bridge, EyeCanSee and mtp-mount, per its [README](https://github.com/vdavid/mtp-rs/blob/main/crates/mtp-rs/README.md) |
| Origin | The author says it was written largely with an AI model, and backs it with integration tests |

**Risk:** one maintainer and a fast release pace (0.39.0 to 0.43.1 between 2 and 8 December). Several of those releases fix hangs or failed transfers. Pin the exact version, read the changelog on each bump, and keep the crate behind our own trait so it can be replaced.

### Dependencies

`cargo tree` was run on a scratch project **[probe]**:

- USB goes through [`nusb`](https://crates.io/crates/nusb) (0.2.10, `Apache-2.0 OR MIT`), also pure Rust.
- The rest is mostly the `futures` family, `bytes`, `async-trait`, `num_enum` and `thiserror`. macOS adds IOKit bindings. No C library is involved.
- Windows adds `windows` 0.101.0, pinned exactly. Coverly's lockfile already has `windows` 0.62.2, so there would be **two copies**. Measure the build time and size.
- Every licence seen offers an option on our `about.toml` allowlist. The `virtual-device` feature adds `notify` (CC0-1.0), which is also on it; use that feature for tests only.
- The API is async but needs no particular runtime. It ran under plain `futures::executor::block_on` without tokio **[probe]**, so `coverly-core` can stay synchronous.

### What works on each system

| | macOS | Linux | Windows |
|---|---|---|---|
| Path to the device | Raw USB (`nusb`) | Raw USB (`nusb`) | Windows Portable Devices (WPD) |
| Driver to install | None | None, but permission is needed (section 7) | None |
| Main obstacle | Another process holds the device | Permissions; the desktop holds the device | Calls can stall for minutes |
| List, download, upload, rename, move, delete, create folder | Yes | Yes | Yes |
| Windowed uploads (phone stays usable) | On Android that supports it | Same | No: one piece |
| Partial file left by a stopped upload | Possible | Possible | None seen on a Pixel |

Sources: the README and [WPD notes](https://github.com/vdavid/mtp-rs/blob/main/crates/mtp-rs/src/mtp/backend/wpd/DETAILS.md).

**Tested devices are phones, tablets, e-readers, watches and cameras. No retro handheld is on the list.**

## 3. Operations in detail

**Partial reads.** Supported, including offsets past 4 GB when the device offers the 64-bit operation. The maintainer tested an 8 GB file on a Pixel 9 Pro XL. This lets Coverly read a header or serial without copying the game. On Windows, some devices fall back to a forward-only stream, where a read deep in a file re-reads everything before it (16.6 s at 50% of a file on one phone, against 0.15 s for a true partial read) **[maintainer]**.

**Files over 4 GB.**
- MTP's basic size field stops at 4 GB. `mtp-rs` gets the real size from another property where the device supports it.
- Android sets a 4,294,967,295-byte limit when the card is `vfat` (FAT32), and rejects larger files announced up front ([VolumeInfo.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/core/java/android/os/storage/VolumeInfo.java), [MtpServer.cpp](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/mtp/MtpServer.cpp)) **[code]**.
- `mtp-rs` reports that rejection as "storage full" **[code]**, which would mislead the user.
- A windowed upload announces size 0, so Android cannot refuse it up front. On FAT32 it would probably fail part-way **[inference]**.
- MTP does not reveal the file system: Android always answers "hierarchical" **[code]**. Coverly can only warn: "if this card is FAT32, files over 4 GB will not fit".
- We found no published test of a single *upload* over 4 GB **[unconfirmed]**.

**Overwrite.** There is none. Android refuses to create a file whose name already exists in the folder, and refuses to rename onto an existing name ([MtpStorageManager.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/media/java/android/mtp/MtpStorageManager.java)) **[code]**. MTP copy is worse: copying onto an existing name can answer "OK" and leave a corrupt mix of both files (reproduced by the maintainer, [quirks](https://github.com/vdavid/mtp-rs/blob/main/docs/device-quirks.md)). `mtp-rs` guards its own copy call.

**The virtual device does not reproduce this.** It accepted a second upload with the same name and a rename onto an existing file **[probe]**. Tests that pass there prove nothing about overwriting on Android. Coverly must check for the name itself, ignoring case, and its own fake device must refuse as Android does.

**Rename and move.** Supported. Good enough for "upload under a temporary name, then rename".

**Delete.** Permanent: MTP offers no trash. The README says deleting a non-empty folder fails, but the virtual device allowed it **[probe]**. Coverly should delete file by file and never send a delete for a folder it has not just listed as empty.

**Dates.** Do not use them to decide whether a file changed.
- A held-open upload keeps the date on a Pixel. A Galaxy S23 Ultra always replaces it with "now" **[maintainer]**.
- A windowed upload loses it on most phones, and Android offers no way to set it afterwards.
- Dates usually arrive without a time zone.
- On Windows, the date is off by the difference if the PC and device are in different time zones.

**Handles.** Android can renumber objects after a media scan. Store paths, never handles. On a stale handle, list the parent again and retry once.

**Speed** (Pixel 9 Pro XL, USB 3.2 Gen 1, 1 GB file, `mtp-rs` 0.38.1, from the README):

| | Download | Upload |
|---|---|---|
| Mac (M1 Max) | 168 MB/s | 238 MB/s |
| Windows 11 laptop | 153 MB/s | 210 MB/s |
| libmtp on the same Mac | 125 MB/s | 133 MB/s |

That is a high-end phone. A handheld with a USB 2.0 port cannot exceed USB 2.0's 60 MB/s signalling rate, and its card may be slower. OpenMTP, another MTP app, claims 20–30 MB/s on low and mid-range devices ([README](https://github.com/ganeshrvel/openmtp)). Coverly should show measured speed, not promise one.

**Listing.** 3,248 files in one folder took 0.4 s on a Galaxy S23 Ultra. A recursive walk is slow: about 9 minutes for roughly 20,000 files in 2,000 folders, per the README's limitations section. That figure may predate the faster listing. Scan only the ROM, art and save folders of the device profile, and cache the result.

## 4. What the sync engine must assume

1. **One connection at a time.** Run all work on a device through one queue.
2. **A time limit around every call.** A Pixel can hang with no error. On Windows a call may stall 5–6 minutes and then recover, so "slow" and "failed" need different messages. Abandoned Windows calls can still complete later, including a delete.
3. **Never drop a transfer half-way in code.** Abandoning an operation can wedge the device until the cable is replugged. Pause and cancel must end the current window cleanly.
4. **Safe replacement:** upload to a temporary name, check the size, move the old file aside by renaming, rename the new one, then delete the old one. Journal every step so it can be resumed or undone.
5. **Undo needs a copy first.** With no trash, copy anything Coverly will replace or delete to the computer, or keep it under a temporary name on the device.
6. **Verify by reading back.** MTP gives no hash. The size check is cheap; a full hash means downloading the file again. Suggested default: size for games, full read-back for saves.
7. **Leave enough free space for both copies** during a replacement.
8. **No resumed uploads by default.** Restart the file. A windowed upload may leave a partial file under its temporary name, which Coverly must recognise and offer to delete.
9. **Only some progress survives a lock.** One maintainer observation: a locked phone went silent mid-run and answered again once unlocked. Ask the user to keep the screen unlocked.

**Console keys and licence files** (`prod.keys`, `title.keys`, `.rap`, zRIF, `.tik`, `keys.txt`) are recognised by file name only. On a device they are listed as "keys, not copied". They are never uploaded, downloaded, opened or hashed automatically, and never included in "copy everything". This matches the rule already approved in section 10 of `TODO.md`.

## 5. Android 11+, scoped storage and `Android/data`

**The restriction.** From Android 11, apps cannot read other apps' folders in `Android/data`, and the system file picker no longer grants access to `Android/data` or `Android/obb` ([Android Developers](https://developer.android.com/about/versions/11/privacy/storage)). That page says nothing about MTP.

**MTP is treated differently.**
- Android's storage service gives the process hosting the MTP server write access there. The code comment reads: "Platform processes hosting the MTP server should be able to write in Android/" ([StorageManagerService.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/StorageManagerService.java)) **[code]**. It requires the MTP app to be signed with the platform key.
- Mishaal Rahman writes that users "can access all content under /Android through the preinstalled Files app on most phones or from a PC using MTP or ADB" ([Esper](https://esper.io/blog/android-dessert-bites-28-file-manager-loophole-closed-73891524), dated 2026-07-17 on the page).
- Some forum posts report an empty folder instead ([example](https://r1.community.samsung.com/t5/galaxy-s/s10-sd-card-data-folder-files-missing/m-p/11903073/highlight/true)) **[unconfirmed]**. Manufacturers can change this code.

**Rule for Coverly:** probe by listing `Android/data`, never by Android version. If it is empty or refused, say so and offer alternatives: an app setting that keeps saves in a normal folder, or copying by hand with the device's Files app. An empty listing must never be read as "the saves were deleted".

**Not reachable by any route here without root:** an app's internal storage (`/data/data`).

**Before listing anything**, the user must unlock the device and choose "File transfer". Android's MTP service adds its storages only when data access is unlocked ([MtpService.java](https://android.googlesource.com/platform/packages/services/Mtp/+/refs/heads/main/src/com/android/mtp/MtpService.java)) **[code]**. "No storages" should show that instruction, not an error.

## 6. macOS: who holds the device

Only one program can claim a USB interface at a time ([nusb](https://docs.rs/nusb)). Known holders:

| Holder | What it is |
|---|---|
| `ptpcamerad` | macOS camera service. The `mtp-rs` README says it claims MTP/PTP devices as soon as they connect. |
| Photos, Image Capture, Preview | Apple staff explained that Preview opens the session indirectly, through ImageCaptureCore ([forum thread](https://developer.apple.com/forums/thread/823965)) |
| Android File Transfer | Its helper also grabs devices. Google's old download page now redirects to Quick Share. |
| A running `adb` server | The maintainer reports that it makes a healthy device time out |
| Another MTP app | Any app of the same kind |

The symptom varies: sometimes "already in use", sometimes only a timeout. `mtp-rs` offers `is_exclusive_access()` for the first case and suggests reading `UsbExclusiveOwner` in the I/O Registry to name the process.

**Ways out:**

| Option | Assessment |
|---|---|
| Explain, name the holder, ask the user to quit it, retry | Safe. May not be enough, because `ptpcamerad` starts by itself. |
| Ask ImageCaptureCore to release the device | Suggested in the Apple thread. The cleanest idea, but we found no proof that it works with this library. **Worth a prototype.** |
| Stop `ptpcamerad` while the device is in use, then restore it | Works in a shipping app: Cmdr disables the service for the user, kills it, and re-enables it on disconnect and at its next start ([source](https://github.com/getcmdr/cmdr)). It changes a system setting, and a crash can leave Photos unable to import. |
| Disable it permanently | No. May break photo import. |

**Recommendation:** start with explain-and-retry and prototype the ImageCaptureCore release. If stopping `ptpcamerad` proves necessary, do it only after explicit consent, only while a device is connected, and always restore it, including at the next launch after a crash. Cmdr is source-available rather than open source: learn from its approach, but do not copy its code.

`mtp-rs` also warns that recent macOS can deny USB access to processes started from background agents. That affects `coverly-cli` more than the app.

## 7. Windows and Linux

### Windows

- **WPD is Windows' API for portable devices**, and Microsoft ships an MTP driver for it ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/wpd_sdk/wpd-application-programming-interface)). No drive letter appears, so normal file functions do not work. `mtp-rs` handles this.
- **WinUSB is not the way in.** It requires replacing the device's driver, usually with a third-party tool. That would also remove the device from File Explorer **[inference]**. Never ask users to do it.
- WPD also lists USB drives and SD cards. `mtp-rs` has filtered them since 0.41.1. Require at least that version, or the wrong device could be opened.
- The 5–6 minute stalls also happen in File Explorer with no `mtp-rs` running, and did not happen on Linux with the same phone **[maintainer]**.

### Linux

**Permission.** The user needs write access to the USB node.
- systemd grants it to the logged-in user when the device is tagged `ID_MEDIA_PLAYER`. libmtp's udev rules set that tag, so access depends on those rules being installed ([mtp-hotplug.c](https://github.com/libmtp/libmtp/blob/master/util/mtp-hotplug.c)) **[code]**.
- systemd v263 (2026-12-17) adds a general rule for PTP/MTP devices; v262 does not have it ([rules](https://github.com/systemd/systemd/blob/main/rules.d/70-uaccess.rules.in)) **[code]**. Most installed systems will not have it for years **[inference]**.
- The `.deb` can install a small udev rule. An AppImage cannot, so it must show instructions. The `MODE="0666"` rule for every USB device in the `mtp-rs` README is too broad: ship one limited to MTP interfaces, using `uaccess`.

**The desktop holds the device.** GNOME's gvfs and KDE mount phones automatically. libmtp's [README](https://github.com/libmtp/libmtp/blob/master/README) advises stopping `gvfs-mtp-volume-monitor` and `gvfs-gphoto2-volume-monitor`; a [GNOME-side report](https://bugs.launchpad.net/bugs/1828748) shows the resulting claim failure. Killing them is unreliable because they restart. Ask the user to eject the device in the file manager, then retry. Whether that always suffices is **[unconfirmed]**.

Reading the device through gvfs's own mount is not a good substitute: the mtp-mount author describes it as unable to write normally.

## 8. Recognising a device again, and privacy

| Property | Stable? | Unique? | Privacy |
|---|---|---|---|
| **MTP serial** (`DeviceInfo`) | Yes, until the MTP app's data is cleared, e.g. a factory reset **[inference]** | On stock Android, a random 128-bit number created on the device ([MtpServer.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/media/java/android/mtp/MtpServer.java)) **[code]** | Best: random and resettable |
| **USB serial** | Yes | Not guaranteed. A placeholder `0123456789ABCDEF` appears on some devices ([thread](https://groups.google.com/g/android-kernel/c/tTKskpSfLgA)) | Hardware identifier |
| Vendor and product id | Product id changes with the USB mode | No: same for a whole model | Low |
| USB port position | Only on the same port | No | Low |
| **MTP storage id** | **No.** Numbered in the order storages are added **[code]** | No | None |
| **MTP volume identifier** | **Always empty on stock Android** **[code]** | No | None |
| Storage name and capacity | Mostly | No | May contain a name the user chose |
| SD card UUID, in a reader | Yes, until formatted | Practically | Identifies the card |

The two serials differ, which the maintainer confirmed on a Galaxy S23 Ultra. On Windows, `mtp-rs` reads yet another field, and its code notes that it differs from the USB serial. We expect it to be the MTP serial, but this is **[unconfirmed]**. If it is wrong, a device added on Windows would not be recognised on a Mac.

**Why it is private.** Android 10 stopped ordinary apps from reading the hardware serial, and Google advises against using hardware identifiers ([guidance](https://developer.android.com/training/articles/user-data-ids)). A computer still sees it over USB.

**Proposal:**

1. Identify a device by its **MTP serial**. Use the USB serial only as a second hint, and ignore known placeholders.
2. Store a **salted hash** with a random salt per installation, not the serial itself. If section 10 (several computers) is built, the salt must travel with the library.
3. Never put serials in logs, error reports, exports, screenshots or the CLI's normal output.
4. If two devices match, or nothing matches with certainty, **ask the user**. Never sync to a guess.
5. **To identify a card**, offer a small marker file with a random id, e.g. `.coverly/device.json`, written only when the user adds the device. This also solves a real case: the same card seen once by cable and once in a reader would otherwise look like two devices.
6. Read the friendly name only as a suggestion. `mtp-rs` does not expose it in its high-level API **[code]**; the model name is enough. Never write it: the seudónimo stays in Coverly.

## 9. The alternatives

### libmtp

- Version 1.1.23 (2026-02-15), still maintained, `LGPL-2.1-or-later` in its source files. It needs libusb, also LGPL.
- **Compatible with our licence**: the FSF's matrix treats AGPLv3 like GPLv3, and our own policy lists LGPL as acceptable.
- **What bundling means** ([FSF FAQ](https://www.gnu.org/licenses/gpl-faq.html#LGPLStaticVsDynamic)): if we ship the library, we must also provide its source, whether linked statically or dynamically. Static linking also requires letting users relink; our published source should cover that **[inference, not legal advice]**. We would also build, sign and notarise two C libraries per platform.
- The `libmtp-rs` binding has had no release since October 2020.
- Its advantage is a large list of quirks for old devices, which Android handhelds should not need.

**Verdict:** no. Reconsider only if `mtp-rs` is abandoned.

### ADB

- **Better than MTP technically**: real paths, hashes computed on the device, and no `ptpcamerad`. adbd's shell belongs to the group for external app data ([adbd source](https://android.googlesource.com/platform/packages/modules/adb/+/refs/heads/main/daemon/main.cpp)) **[code]**, though one user reported "permission denied" on Samsung with Android 14 **[unconfirmed]**.
- **The licence depends on where the binary comes from.** The source is Apache-2.0 ([NOTICE](https://android.googlesource.com/platform/packages/modules/adb/+/refs/heads/main/NOTICE)). Google's ready-made download is covered by the SDK terms, which forbid redistribution (3.4) and limit use to developing Android apps (3.1), but leave open-source components to their own licences (3.5) ([terms](https://developer.android.com/studio/terms)). Do not bundle Google's download. The clean options are building from source, or a Rust client. `adb_client` 4.0.1 was named here as pure Rust without evaluating it; it is not, and it was rejected ([devices-adb](devices-adb.md), section 4).
- **The cost falls on the user**: tap "Build number" seven times, enable USB debugging, and accept the computer's key ([steps](https://developer.android.com/studio/debug/dev-options)). That gives the computer a shell on the device, far more than file access. On Windows it may need a manufacturer's driver ([Google](https://developer.android.com/studio/run/win-usb)).
- Wireless debugging (Android 11+) works without a cable after pairing.
- An `adb` server can also block MTP, so both routes must never run together.

**Verdict:** not in the first version. If added later: off by default, a plain explanation of what debugging allows, and a reminder to turn it off.

### SMB

- Android has no built-in SMB server that we know of, so the user needs a third-party app **[unconfirmed]**.
- Without root, an Android app cannot use the standard port 445, and one server app uses 4450 instead ([F-Droid listing](https://f-droid.org/en/packages/de.buttercookie.simbadroid), read through search results; the page did not load). Windows supports other ports only from Windows 11 24H2 ([Microsoft](https://learn.microsoft.com/en-us/windows-server/storage/file-server/smb-ports)).
- Such an app is an ordinary app, so `Android/data` would be closed to it on Android 11+ **[inference]**.
- Pure-Rust clients exist (`smb`, `smb2`).

### WebDAV

- Also needs a third-party server app, with the same `Android/data` limit **[inference]**.
- Windows' WebDAV client has been deprecated since November 2023 and does not start by default ([Microsoft](https://learn.microsoft.com/en-us/windows/whats-new/deprecated-features)). Coverly would need its own client.

**For both:** Wi-Fi is usually slower than a cable, the address can change, and macOS 15+ asks the user for local network permission ([Apple TN3179](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy)).

**Verdict:** no client of our own. If the share is already mounted, "Add device → Folder" can accept it, with identity from the marker file.

### Taking out the SD card

- **For:** normal file operations, real file system identity, no daemon conflicts, no wedged device, and it works for handhelds that do not run Android.
- **Against:**
  - It does not reach internal storage. Games or saves kept there stay invisible.
  - A card formatted as **internal storage** ("adopted") is encrypted and works only in that device ([AOSP](https://source.android.com/docs/core/storage/adoptable)). Coverly must say "this card is tied to your device" and never offer to format it.
  - FAT32 still limits files to 4 GB, but here Coverly can detect it beforehand.
  - Some devices have no slot, and the user must eject the card safely.
- `volumes/mod.rs` on `fix/storage-safety` already identifies volumes by UUID on macOS and Linux, and by volume GUID on Windows. The Windows GUID is assigned by that PC, so the same card gets a different identity elsewhere **[inference]**. The marker file covers this too.

## 10. Comparison

| | SD card | MTP (`mtp-rs`) | libmtp | ADB | SMB / WebDAV |
|---|---|---|---|---|---|
| macOS | Yes | Yes, once the device is free | Same limit | Yes | Yes, with permission |
| Windows | Yes | Yes, may stall | No | May need a driver | Limited |
| Linux | Yes | Yes, with udev access | Same limit | Needs udev access | Yes |
| User setup | Remove the card | Unlock, choose "File transfer" | Same | Developer options + trust | Install and run an app |
| Internal storage | No | Yes | Yes | Yes | Partly |
| `Android/data` | If on the card | Expected; probe | Expected; probe | Expected; probe | Not expected |
| Overwrite | Yes | No: replace in steps | No | Yes | Yes |
| Dates kept | Yes | Unreliable | Not checked | Not checked | Depends on the app |
| Verify without downloading again | No, but local reads | No | No | Yes | No |
| New dependency | None | One crate and its tree | Two C libraries | One crate or a built binary | One crate |
| Bundling licence | — | MIT/Apache | LGPL duties | Apache, or MIT crate | MIT/Apache |

## 11. Recommendation

**Build one interface with two routes.** Define a small trait in `coverly-core` with list, read range, upload new, rename, delete, create folder and free space, plus a set of capabilities: can replace safely, keeps dates, has a stable volume id, maximum file size known. The sync plan is computed once and the route only executes it.

**Order of work:**

1. **Folder and SD card route.** It delivers comparison, selection, sync and undo with no USB risk.
2. **Hardware trial by Miguel** with the published `mtp-rs` command-line tool, before any app code (section 12).
3. **MTP, read-only:** recognise the device, compare, and bring files to the computer.
4. **MTP, writing:** new files first, then replacement and deletion with a journal.
5. ADB only if the trial shows MTP is not good enough on the target devices.

**Go / no-go for step 3:** the target handheld lists its ROM folders, transfers 20 files of mixed sizes with matching hashes, survives one cancel and one unplugged cable without corrupting anything, and is recognised after replugging.

## 12. What cannot be verified without hardware

For Miguel to run, ideally on each Android handheld and each operating system:

| # | Question | Why it matters |
|---|---|---|
| 1 | Does the handheld offer "File transfer", and does `mtp-rs` open it? | None is on the tested list |
| 2 | On macOS, who holds the device, and does quitting that app free it? | Decides whether `ptpcamerad` must be stopped |
| 3 | Is `Android/data` listed, readable and writable? | Saves (5.4) depend on it |
| 4 | Are the MTP and USB serials unique, stable after a restart, and the same on every OS? | Device identity |
| 5 | Does Android refuse a second upload with the same name? | Confirms the replacement design |
| 6 | Does an upload over 4 GB work on exFAT, and what error appears on FAT32? | Large discs |
| 7 | Are dates kept? | Expected answer: treat as no |
| 8 | Real speed with the usual cable and card | Time estimates |
| 9 | What happens on cancel, on unplugging and when the screen locks? | Recovery messages |
| 10 | On Windows, do the multi-minute stalls appear? | Time limits |
| 11 | On Linux, does ejecting in the file manager free the device? | Instructions |
| 12 | Does the ImageCaptureCore release work before claiming the device? | Cleaner macOS solution |

Use a test folder with disposable files. Never test writing in a real ROM or save folder first.

## Not confirmed (research log)

- Whether any of Miguel's Android handhelds expose MTP and open with mtp-rs.
- Whether Android/data is listed, readable and writable over MTP on those devices; manufacturers can change AOSP behaviour and forum reports conflict.
- Whether the serial mtp-rs returns on Windows equals the MTP serial seen on macOS/Linux.
- Whether the handhelds report unique USB serials or a placeholder such as 0123456789ABCDEF.
- Whether asking ImageCaptureCore to release the device lets nusb/mtp-rs claim it on macOS.
- Whether ejecting the device in the Linux file manager is always enough to free it from gvfs or KDE.
- Whether a single upload over 4 GB works; no published test was found. The error shown on a FAT32 card during a windowed upload is also unknown.
- Real transfer speed on a handheld with its usual cable and card; published figures come from a Pixel 9 Pro XL on USB 3.
- Whether ADB can write to Android/data on recent Samsung or Android 14+ devices; one user reported permission denied.
- The F-Droid page for the SMB server app did not load; its port limits were read only through search results.
- adb_client, smb and smb2 were checked only for version and licence, not evaluated.
- Build time and binary size added by mtp-rs, especially the second windows crate.
