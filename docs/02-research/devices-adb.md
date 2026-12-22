# ADB as the cable route

> The design built on this dossier is in the [devices spec](../superpowers/specs/2026-12-22-devices-design.md). Where the two differ, the spec decides.

Research for block 4. Every source was read on **2026-12-22**. No console, phone or USB device was opened, and no adb server was started.

Marks used here:

- **[code]**: read in the source code of the project.
- **[probe]**: run for this report on localhost, against a small fake device written for the test.
- **[inference]**: our conclusion; check it on hardware.
- **[unconfirmed]**: weak source, or not found.

## 1. Short answer

1. **Yes to ADB, as the main cable route for people who accept debug mode.** It gives real paths, 64-bit sizes, checksums computed on the console, rename over an existing file, free space, and the card's own identifier. MTP gives none of the last four reliably.
2. **Google's program is not needed.** ADB is a protocol. Coverly can speak it over USB with a Rust library, so nothing from Google is shipped.
3. **First candidate: `libadb` 0.9.0** (MIT), pinned to the exact version, used from one file, and only after a hardware trial. It is technically right but young: four months old, one maintainer, few users.
4. **Do not use `adb_client` 4.0.1 as it is.** It is better known, but over USB it can report a failed copy as good, wraps sizes over 4 GB, and brings a C library under LGPL.
5. **Keep MTP (`mtp-rs`) as the route without debug mode.** It should come second, and read-only first. The SD card in the computer stays the simplest route.
6. **Of Miguel's three consoles, the cable appears to serve two.** Published specifications say the Ayaneo Pocket DS and the RG Rotate run Android. They say the RG SP runs Linux, so its route is the card.

This replaces V41 of the spec («No … ADB client»). The reason given there, that ADB needs Google's program, is not correct.

## 2. What each piece is, in plain words

Text for Miguel:

> **ADB** es el «idioma» que Android usa para hablar con un ordenador cuando está en modo de depuración. Google tiene un programa que lo habla, pero no nos deja repartirlo dentro de Coverly. No hace falta: el idioma es público.
>
> **`libadb`** es una pieza gratuita que ya sabe hablar ese idioma. Va dentro de Coverly y tú no instalas nada. La mantiene una sola persona y es nueva.
>
> **`mtp-rs`** es la pieza por la que preguntabas. Habla otro idioma, MTP, el de «Transferencia de archivos», que funciona sin modo de depuración. También es gratuita y la mantiene una sola persona. Es más limitada: no puede comprobar una copia sin volver a leerla entera por el cable.
>
> **`nusb`** es la pieza de debajo: abre el puerto USB. Las dos la usan.

| Piece | What it does | Licence |
|---|---|---|
| ADB | Protocol between a computer and `adbd`, the service inside Android | Source is Apache-2.0 ([NOTICE](https://android.googlesource.com/platform/packages/modules/adb/+/refs/heads/main/NOTICE)) |
| Platform-Tools | Google's ready-made `adb` program | SDK terms, no redistribution |
| `libadb`, `adb_client` | Rust libraries that speak ADB | MIT |
| `mtp-rs` | Rust library that speaks MTP | MIT or Apache-2.0 |
| `nusb` | Pure Rust access to USB | Apache-2.0 or MIT |
| `rusb` and libusb | Rust wrapper over a C library for USB | MIT wrapper, LGPL-2.1 C library |

## 3. Miguel's consoles

| Console | System, per published specifications | Cable with ADB |
|---|---|---|
| Ayaneo Pocket DS | Android 13, USB-C 3.2 Gen 2, microSD slot ([YugaTech](https://www.yugatech.com/spec/ayaneo-pocket-ds/)) | Candidate |
| Anbernic RG Rotate | Android 12 ([Android Authority](https://www.androidauthority.com/rg-rotate-specs-price-release-date-3662476/)) | Candidate |
| Anbernic RG SP | Linux ([Retro Handhelds](https://retrohandhelds.gg/anbernic-rg-sp-review/)) | No: use the card |

These are press pages, not a reading of his units. The cards he will bring settle it. An earlier assumption that both Anbernics follow the Linux card layouts should be dropped until then.

## 4. Ways to speak ADB without shipping Google's program

### 4.1 The options

| Option | Verdict |
|---|---|
| **A. Rust library speaking directly over USB** | **Recommended.** Nothing to install and no background server |
| B. Use an `adb` the user already has | Not as the base. It needs a separate install, and starting it leaves a server running. Useful later when one is already running (section 8) |
| C. Build `adb` from its Apache-2.0 source and ship it | Legally possible; heavy |
| D. Ship Google's download | **No** |
| E. Write our own small client | Reserve plan (section 4.5) |

**On D.** The SDK terms allow use "solely to develop applications" for Android (3.1) and forbid redistribution (3.4). Open source parts keep their own licence (3.5) ([terms](https://developer.android.com/studio/terms)). That is why C is possible and D is not. This is a reading of the text, not legal advice.

**On C.** Google's build lives inside the Android tree. The unofficial [android-tools](https://github.com/nmeum/android-tools) project (Apache-2.0, 37.0.1 of 2026-12-07) builds it with CMake. It needs a C++ compiler, libusb, protobuf, brotli, zstd, lz4 and more, and its README speaks of Linux distributions. Coverly would have to build, sign and update a C++ program on three systems. **[inference]**

### 4.2 The Rust libraries compared

Data from [crates.io](https://crates.io/crates/libadb), the GitHub API and the published source.

| | **`libadb` 0.9.0** | **`adb_client` 4.0.1** |
|---|---|---|
| Date and licence | 2026-11-09, MIT | 2026-12-02, MIT |
| Age | First release 2026-08-11, 9 releases | First release 2022-01-05, 62 releases |
| People | One author, all 395 commits | One main author (180), several contributors |
| Use | About 3,000 downloads, 2 stars | About 175,000 downloads, 414 stars |
| Minimum Rust | 1.87 | 1.90 |
| USB layer | `nusb` 0.1 (pure Rust), or `rusb` | `rusb` only, with **libusb in C** built in **[code]** |
| Needs an adb server | No | No for USB; also has a mode that uses one |
| Choose the console by serial number | Yes **[code]** | Not directly: by vendor and product, or by handing it a USB device **[code]** |
| List and stat | v1 and **v2 (64-bit sizes)** | **v1 only (32-bit)**; the source has a TODO for it |
| Push and pull | v1 and v2, streamed | v1, streamed |
| Date of a pushed file | The caller sets it | Always "now" **[code]** |
| Exit code of a command | Yes | **None over USB** **[code]** |
| Error text of a failed push | Returned | **Can be lost** (4.3) |
| Key handling | Own folder, private file, never overwrites a key it cannot read | Generates a key but **does not save it**, so the console would ask every time **[code]** |
| Ask "do you know me?" without a dialog | Yes, `offer_public_key` | No |
| Dependencies on macOS (`cargo tree`) | 62 crates, most already in Coverly's lockfile | 73 crates |
| Extra size in a release build, macOS **[probe]** | About 1.0 MB, tokio included | About 2.7 MB |

`libadb` was tested by its author on a real device over USB 2.0: 32 MiB pushed at 18.7 MiB/s and pulled at 40.5 MiB/s ([PR 68](https://github.com/tarigo/libadb/pull/68)). Its automatic tests run on Ubuntu only **[code]**. We found no published result on macOS or Windows.

Others found on crates.io:

- `mozdevice` (Mozilla, MPL-2.0) is a client for the adb program, not for direct USB.
- `smix-adb` launches the adb program.

### 4.3 What the probe showed

Both libraries were built in a scratch project and pointed at a fake device on localhost. The fake device announced a 5 GB file, failed a command, and answered a push with "No space left on device" after acknowledging it.

| Case | `adb_client` | `libadb` |
|---|---|---|
| Size of a 5,368,709,243-byte file | **1,073,741,947** | 5,368,709,243 |
| Command that fails with code 1 | `Ok(None)`, text mixed with normal output | Code 1, separate error text |
| Push that the console rejects at the end | **`Ok(())`** | The error, with its text |

The third row is why `adb_client` is rejected. Its code accepts any data message as the final answer, without reading whether it says OKAY or FAIL. On a real console this depends on timing: if the failure arrives earlier, it does return an error.

The probe also shows the general rule: **never trust "the copy finished"; always check the checksum afterwards.**

### 4.4 Risks of `libadb`

- **One maintainer and no 1.0.** Its README says the API may break.
- **`rsa` 0.9.** This version falls under [RUSTSEC-2023-0071](https://rustsec.org/advisories/RUSTSEC-2023-0071.html) (medium: a key could be recovered by timing), fixed in `rsa` 0.10. `libadb` randomises each signature **[code]**. Over a local cable the exposure looks small **[inference]**. Coverly has no `cargo audit` in CI yet; if it is added, this needs a written exception.
- **Two copies of `nusb`** if `mtp-rs` is also used: 0.1 and 0.2.
- **Cancelling.** Stopping a USB read half-way loses the connection. Cancel must finish the current piece, or close and reconnect.
- **It is async.** Coverly's core is synchronous, so the adapter needs its own small runtime or thread.

### 4.5 If it fails the trial

Coverly needs few parts of the protocol: connect, sign, one file session and a handful of commands. A client of our own over `nusb` 0.2 is feasible, and would share the USB layer with `mtp-rs`. The MIT licence also allows forking `libadb`. The `DeviceFs` trait of V37 makes either change local to one file.

## 5. What the user does on the console

Words taken from Android's own Spanish texts ([SettingsLib](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/packages/SettingsLib/res/values-es/strings.xml), [SystemUI](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/packages/SystemUI/res/values-es/strings.xml), [Settings](https://android.googlesource.com/platform/packages/apps/Settings/+/refs/heads/main/res/values-es/strings.xml)). A manufacturer can move or rename them.

**Turn it on**

1. Ajustes → Información del teléfono (o de la tableta) → toca **«Número de compilación» siete veces**, hasta leer «¡Ya eres desarrollador!».
2. Ajustes → Sistema → **«Opciones para desarrolladores»** → activa **«Depuración por USB»** y acepta.
3. Conecta la consola con un cable de datos y desbloquéala.
4. En «¿Permitir depuración por USB?», compara la huella con la que muestra Coverly y toca **«Permitir»**. Marca «Permitir siempre desde este ordenador» solo si el ordenador es tuyo.

The seven taps and the menu route are in Google's [guide](https://developer.android.com/studio/debug/dev-options). The dialog exists since Android 4.2.2 ([Google](https://developer.android.com/studio/run/device)).

**Undo it**

1. Opciones para desarrolladores → **«Revocar autorizaciones de depuración por USB»**. This removes every computer, not only this one.
2. Turn off «Depuración por USB».
3. Optional: turn off «Opciones para desarrolladores».
4. In Coverly: «Olvidar esta consola», which deletes its key.

**It expires by itself.** Android forgets an "always allowed" computer after 7 days without connecting ([Settings.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/core/java/android/provider/Settings.java), `604800000` ms) **[code]**. Seeing the dialog again after a holiday is normal, and Coverly should say so. Coverly should not suggest disabling that limit.

## 6. What trust it gives, and how Coverly limits itself

**Say this before the user accepts:**

> Con la depuración activada, este ordenador puede hacer mucho más que copiar juegos: instalar aplicaciones, leer datos y cambiar ajustes. Coverly solo mira y copia en las carpetas que elijas. Apágala cuando termines.

Android's own warning says it can copy data, install apps without notification and read log data. The `shell` user behind ADB also holds permissions to read SMS and contacts, inject touches and change secure settings ([Shell manifest](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/packages/Shell/AndroidManifest.xml)) **[code]**.

**The limit is Coverly's own; Android does not enforce it.** It must therefore be small and testable:

| Rule | Detail |
|---|---|
| Only two services | `sync:` for files and `shell,v2,raw:` for the commands below |
| Fixed list of commands | `sha256sum`, `head -c`, `mv -n -T`, `mv -f -T`, `rm -f`, `rmdir`, `mkdir -p`, `stat`, `stat -f`, `sync`, and `getprop` for model and Android version |
| No free text | Each command is a function with typed arguments. There is no "run this" function |
| Paths | Only inside the chosen folders, single-quoted, refusing NUL and line breaks. Links are resolved and checked again. (The spec refuses links instead: no command of this list resolves one) |
| Never | Install or remove apps, `pm`, `am`, `settings`, `input`, `screencap`, `logcat`, `root`, `remount`, `reboot`, `tcpip`, port forwarding, wireless debugging |
| Test | One test records every service opened and fails on any other |

**The key**

- Coverly makes **its own key, one for each console**. The USB serial number is visible before authenticating, so the right key can be chosen. Forgetting one console then does not affect the rest.
- It never reads, copies or changes `~/.android/adbkey`, which belongs to other programs.
- It lives in Coverly's private data folder, readable only by the user. `libadb` writes it that way on macOS and Linux (0600). On Windows it relies on the folder's permissions **[code]**. The system keychain is an optional improvement.
- It is never exported, synced, logged or put in the card's identification file.
- «Olvidar esta consola» deletes it. Without the key, what the console remembers is useless. Coverly still shows how to revoke it there.
- On connecting, Coverly first asks silently whether the console knows it. The dialog appears only after the user presses a button. This keeps "connecting only notifies and reads".

## 7. File operations

Checked in Android's own service, [file_sync_service.cpp](https://android.googlesource.com/platform/packages/modules/adb/+/refs/heads/main/daemon/file_sync_service.cpp).

**A push deletes the old file first.** Before writing, `adbd` removes a regular file already at that path. If the push fails, it removes the new one too **[code]**. Pushing straight over a game and losing the cable would lose both. So:

1. Check the name is free, and that there is room for both copies.
2. Push to a temporary name **in the same folder**.
3. Run `sha256sum` on the console and compare with the library.
4. New file: `mv -n -T` to the final name, then **look again**. With `-n`, toybox skips an existing file without an error ([cp.c](https://android.googlesource.com/platform/external/toybox/+/refs/heads/main/toys/posix/cp.c)) **[code]**.
5. Replacement: move the old one aside, rename the new one, and delete the old one last, with each step in the journal.
6. Run `sync` before calling the job finished.

| Need | ADB | Note |
|---|---|---|
| List with sizes over 4 GB | Yes, with `ls_v2` | If the console does not offer it, use `stat` for sizes; never trust v1 |
| Files over 4 GB | Yes: data travels in 64 KiB pieces with no total size | A FAT32 card still refuses them |
| Read only the start of a file | `head -c 131072` | `RECV` always sends the whole file |
| Checksum | `sha256sum` on the console | In the Android 12 and 13 toybox lists **[code]**. The game does not cross the cable |
| Rename | `rename()` in the same folder | Atomic for other programs, but not a promise against a power cut on FAT or exFAT **[inference]** |
| Free space | `stat -f` with `%a` and `%S` | Exact on the card, through Android's layer **[inference]** |
| Dates | Pushed with the file, in whole seconds | The service ignores an error when setting it **[code]**. Dates stay a hint, never proof |
| Create folders | `mkdir -p`, separately | Do not leave it to push, whose folder step failed on one Samsung (section 9) |
| Resume a cut copy | No | Delete the temporary and send it again |

**Consequence for the identification file.** Miguel's concern is reading many games many times. ADB helps twice: a listing costs one request per folder, and a checksum of the few doubtful files runs inside the console. The console's reading speed is the limit and is unknown. The normal order stays: identification file, then listing, then checksum only for what changed.

**Speed.** The only USB figure for `libadb` is the one in 4.2. Show measured speed and promise none.

## 8. Living with other programs

**A running adb server.** Only one program can hold a USB interface ([nusb](https://docs.rs/nusb)). If Android Studio or a screen-mirroring tool has started an adb server, it holds the console. The server listens on local port 5037 ([Google](https://developer.android.com/tools/adb)).

- Coverly tries USB first. If the interface is busy, it tests whether something answers on 127.0.0.1:5037.
- It says: «Otro programa de Android (por ejemplo, Android Studio) está usando la consola. Ciérralo y vuelve a intentarlo.»
- It never stops that server and never starts one.
- Later improvement: ask the running server to carry the same two services. The console would then trust the server's key instead of Coverly's.

**MTP.** Android offers both at once as separate interfaces ([init.usb.configfs.rc](https://android.googlesource.com/platform/system/core/+/refs/heads/main/rootdir/init.usb.configfs.rc)) **[code]**. The `mtp-rs` maintainer reports that an adb server can make MTP time out (see the existing dossier). Coverly uses **one route per connection**, never both. `ptpcamerad`, the macOS service that blocks MTP, should not affect ADB because it takes the other interface **[inference]**. That would be a real advantage on Miguel's Mac.

`adb_client` notes that some devices need file transfer mode before debugging appears **[code]**. Keep it as a troubleshooting step.

## 9. Computers and Android versions

### Computers

| System | What is needed |
|---|---|
| **macOS** | Nothing ([Google](https://developer.android.com/studio/run/device)) |
| **Windows** | The interface must use the WinUSB driver ([nusb](https://docs.rs/nusb)). Android's service announces itself as WinUSB-compatible in Android 12, 13, 14 and main ([usb_ffs.cpp](https://android.googlesource.com/platform/packages/modules/adb/+/refs/heads/main/daemon/usb_ffs.cpp)) **[code]**, so Windows may set it up alone **[inference]**. Google still tells Windows users to install a maker's driver ([page](https://developer.android.com/studio/run/oem-usb)). Its table does not list Ayaneo or Anbernic |
| **Linux** | Permission on the USB node. systemd 258 and later give it automatically ([NEWS](https://github.com/systemd/systemd/blob/v258/NEWS)). Older systems need a rule |

For older Linux, the `.deb` can ship one narrow rule for the ADB interface (`ff4201`), with `uaccess`, not one for all USB. An AppImage shows the steps. On Windows without a driver, Coverly explains and offers the card or MTP. It does not install drivers or suggest driver-replacement tools.

### Folders

| Place | Expected | Evidence |
|---|---|---|
| Internal shared storage, `/storage/emulated/0` | Read and write | Android's security rules allow ADB to create folders and files there ([adbd.te](https://android.googlesource.com/platform/system/sepolicy/+/refs/heads/main/private/adbd.te)) **[code]** |
| SD card, `/storage/XXXX-XXXX` | Read and write expected; reading shown | Same rules. A user's Android 11 log lists a card this way ([log](https://learning-python.com/cgi/showcode.py?name=mergeall-android11-updates-media/MORE--logs-and-code/Permissions-wireless-adb.txt)). No published write test found **[unconfirmed]** |
| `/mnt/media_rw/…` | Do not use | Raw mount, not meant for this user |
| `Android/data` and `Android/obb` | Varies: test it | See below |
| `/data/data` (an app's private data) | No | Not without root. Coverly never tries |

**`Android/data` by version**

| Android | What we know |
|---|---|
| 10 and earlier | Not studied: none of these consoles uses it |
| 11 | `adbd` belongs to the group for external app data in current code; the 11 branch was not read |
| 12, 13, 14 | `adbd` is in that group, and the storage layer lets system users such as `shell` through ([main.cpp](https://android.googlesource.com/platform/packages/modules/adb/+/refs/heads/android13-release/daemon/main.cpp), [FuseDaemon.cpp](https://android.googlesource.com/platform/packages/providers/MediaProvider/+/refs/heads/android13-release/jni/FuseDaemon.cpp)) **[code]** |
| 14 on a Samsung A53 | A push failed with "secure_mkdirs() failed: Operation not permitted" ([Unity forum](https://discussions.unity.com/t/android-patch-permission-denied/1535778), 2024-10). A maker can close it |
| 16 | One blog reports it closed, without naming the device ([post](https://dev.to/devrayat000/i-bought-my-phone-but-android-16-owns-my-data-the-death-of-non-root-access-4bf1)) **[unconfirmed]** |

So stock Android 12 and 13, the versions listed for the RG Rotate and the Pocket DS, should allow it. The rule is still to test by listing, never by version. "Refused" must never be read as "empty". Coverly does not create an app's folder there: a moderator in the same Unity thread warns that files pushed there may not be readable by the app. Games and ES-DE media usually live in ordinary folders, so this mostly affects later work.

## 10. Recognising the console and the card

- **Console:** the USB serial number, stored only as a salted hash, as V37 says. Known placeholders are ignored. The MTP serial is a different number, so the same console seen by both routes must be asked about once (V9).
- **Card:** Android mounts a public card under its file system identifier ([PublicVolume.cpp](https://android.googlesource.com/platform/system/vold/+/refs/heads/main/model/PublicVolume.cpp)) **[code]**. So ADB shows `6C2A-1618`, which MTP does not. It changes on formatting and can be cloned, and a computer may show it in another form **[inference]**.
- **Coverly's file on the card** joins them all: the same random id, read by cable or in a reader. ADB can write it safely with the steps of section 7.

## 11. ADB, MTP and the card

| | SD card | **ADB** | MTP (`mtp-rs`) |
|---|---|---|---|
| Setup | Take it out | Debug mode and accept the key | Unlock and choose «Transferencia de archivos» |
| Trust given | The card only | **Very broad** | Files only |
| Internal storage | No | Yes | Yes |
| Checksum without crossing the cable | Not needed | **Yes** | No |
| Replace a file safely | Yes | Yes, with temporary and rename | In more steps, no rename over a name |
| Sizes over 4 GB | Yes | Yes | Depends on the console |
| Free space | Yes | Yes | Yes |
| Card identifier | Yes | **Yes** | No |
| macOS | Direct | Direct, expected | `ptpcamerad` in the way |
| Windows | Direct | Driver may be needed | Built-in driver, with possible long waits |
| Library | None | `libadb`: 4 months old | `mtp-rs`: 10 months old, more used and tested |

**Should MTP stay? Yes, for people who do not want debug mode.** Asking everyone to enable it only to copy games is too much. But it no longer has to be first or complete. Reading and comparing is enough at the start, and writing over MTP waits until the ADB route works.

## 12. Proposed changes to the spec

1. **V41:** ADB is in, with Miguel's answer and the date. SMB and WebDAV stay out.
2. **V37:** `DeviceFs` gets two implementations and says what each can do: checksum on the device, replace by rename, card identifier, true free space.
3. **`kind`** gains `'adb'` beside `'path'` and `'mtp'`.
4. **Tanda E:** ADB, reading. **Tanda F:** ADB, writing. **MTP** becomes a later tanda, reading first.
5. **`verified`:** ADB copies can be 1, because the checksum is of the bytes on the console.
6. **Question 10** becomes: accept `libadb` now, and `mtp-rs` later?

## 13. Trial before any app code

Miguel runs it, in a test folder with throwaway files, first on the Pocket DS and then on the RG Rotate. It should be delivered as a script, not as loose commands.

1. Does the debug option exist, and does the dialog appear with the same fingerprint?
2. Does it open on the Mac without closing anything? And on Windows without a driver?
3. Which protocol features does it announce (`ls_v2`, `stat_v2`, `shell_v2`)?
4. Does it list internal storage and the card? What identifier does the card show?
5. Does it write to the card? 20 mixed files, checksums compared.
6. A file over 4 GB on exFAT, and the exact error on FAT32.
7. Speed of pushing, pulling and `sha256sum`, in MB per second.
8. Unplug in the middle of a replacement: is the old game intact?
9. Cancel, lock the screen, let it sleep.
10. Is `Android/data` listed, readable and writable?
11. Is the USB serial unique and the same after a restart?
12. With an adb server running, is the message the right one?

**Go:** 1 to 5, 7 and 8 pass on the Pocket DS. **No go:** try our own client or a fork over `nusb` 0.2 if the library is at fault. Use MTP if the console is.

## Open points

- Whether the Ayaneo Pocket DS and RG Rotate expose USB debugging normally and open with libadb; nothing was tried on hardware.
- Which system Miguel's own units run; the versions come from press pages, not from his consoles.
- Whether libadb works over USB on macOS and Windows: its automatic tests run on Ubuntu only and no published result was found.
- Whether Windows sets up the driver by itself for these consoles.
- Whether writing to a removable SD card through ADB works on Android 12 and 13; the security rules allow it, but no published write test was found.
- Whether Android/data is readable and writable on these two consoles; makers can close it, and reports for Android 14 and 16 conflict.
- Real speed of copying and of sha256sum on these consoles.
- Whether the console offers ls_v2, stat_v2 and shell_v2, which 64-bit sizes and exit codes depend on.
- Whether the free space reported through Android's storage layer is exact for the card.
- Whether ptpcamerad on macOS leaves the ADB interface free, as expected.
- Whether the USB serial numbers are unique or a placeholder.
- How the exact error of a file over 4 GB on a FAT32 card looks through ADB.
