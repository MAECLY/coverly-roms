# The three consoles, and how to read their cards without writing

> The design built on this dossier is in the [devices spec](../superpowers/specs/2026-12-22-devices-design.md). Where the two differ, the spec decides.

Research for block 4. All sources read on **2026-12-22**. No console, card or USB device was opened. The repo was not edited.

**Marks**: [maker] maker's page. [code] project source or release. [guide] independent guide or review. [test] tried here on disk images I made, on macOS 27.3.1. [inferred] my conclusion. [unconfirmed] not found, or one weak source.

## 1. Short answer

1. **The RG Rotate is an Android console** (Android 12). It is not a Linux Anbernic, and the `anbernic-stock` profile does not describe it. Its system is in internal memory, so as sold it has **no system card**.
2. **The RG SP is the Linux one** (Allwinner H700, two card slots). It is the only one of the three sold with a system card.
3. **The Ayaneo Pocket DS is Android 13**, with its system inside and one microSD slot.
4. So Miguel will probably have a system card and perhaps a game card for the RG SP, and **one game card at most** for each of the other two. A second card for the Rotate or the Ayaneo that carries a system would mean somebody installed Linux on it.
5. The Linux-card tandas (Anbernic, muOS, Knulli) can be tested on **one** of his consoles. ES-DE and RetroArch on Android can be tested on **two**. The planned order still holds, but the cable matters more than it seemed.
6. **Do not simply plug the cards in.** A normal mount on macOS writes to the card within seconds and silently clears the "not closed properly" mark [test]. Section 4 avoids both.

## 2. The consoles

| | RG Rotate | RG SP | Ayaneo Pocket DS |
|---|---|---|---|
| Processor | Unisoc Tiger T618 [maker][1] | Allwinner H700, 4x Cortex-A53 at 1.5 GHz [maker][2] | Snapdragon G3x Gen 2 [maker][3] |
| Memory | 3 GB [maker][1] | 1 GB [guide][4] | 8, 12 or 16 GB [guide][5] |
| System as sold | **Android 12** [maker][1] | **Linux 64-bit** [maker][2] | **Android 13** [guide][6][7]; the maker only says "Android" [3] |
| Where the system lives | 32 GB internal eMMC [maker][1] | On the card in slot 1; no internal storage [guide][4] | Internal, 128 GB to 1 TB [guide][5] |
| Slots | "TF card expansion, up to 2 TB" [maker][1]. One slot [inferred] | **Two**, up to 512 GB. A 16 GB card is included [maker][2] | One microSD slot [maker][3] |
| What each card holds | Games only | Slot 1: system plus a games partition. Slot 2: extra games | Games only |
| USB port | USB-C, also audio [maker][1] | USB-C; the maker lists only a charging cable [2] | "Full-function USB-C" [maker][3]. USB 3.2 Gen 2: one spec site, seen only in a search extract [unconfirmed] |
| Data by cable | Expected with MTP and ADB, because it is Android [inferred]. No source shows it on a stock unit | **Not documented for the stock system** [unconfirmed]. Use the card | Expected with MTP and ADB [inferred]. No source shows it on this model |

Some RG SP and Rotate units are sold with an extra card with games on it, so a second card may come from the shop.

### 2.1 RG Rotate

**Systems it can run**

| System | Base | Where it lives |
|---|---|---|
| Stock | Android 12 | Internal |
| GammaOS Next / Nano 1.4.1 (2026-08-13) | Android 14, LineageOS 21 [code][8] | Internal; installing it erases the console |
| Unofficial ROCKNIX for T618 (beta, 2026-08-18) | Linux [code][9] | Card. The ROCKNIX team does not support it |
| plorpOS 2.0.2 (2026-12-19), on base618 and Armbian | Linux [code][10][11] | Card |

- The Linux options need the console's internal boot loader changed first. With the card out, Android starts as before [code][10][11]. **A stock Rotate cannot start from a card by accident.**
- Someone who has not changed the boot loader is on Android. If Miguel does not remember doing it, assume Android.
- No Knulli or muOS version for the Rotate was found.
- "Linux for Anbernic" news is about the **RG DS**, another model.

**Card**
- For Anbernic's Android consoles, a guide says to format the card as **exFAT** and use it as "portable storage" [guide][12]. It is a general guide, not specific to the Rotate.
- The stock RG Launcher has **no fixed folder names**: each system is pointed at a folder by hand. The guide uses `ROMs/<any name>` [guide][12]. So the profile must read the folders that exist and ask when in doubt.
- Which folders come on a card sold by Anbernic: [unconfirmed].

**Consequence for the profiles.** The name "Anbernic" does not decide the profile. When the user says "Anbernic", Coverly must look at the card or ask for the model.

### 2.2 RG SP

It is a 2026 model (on sale from 2026-08-05 [guide][13]), **not** the older RG35XX SP or RG34XX SP. Those two have their own muOS and Knulli downloads.

**Systems it can run**

| System | RG SP support | Evidence |
|---|---|---|
| Stock (image `RGSP-V1.0.1-EN16GB-260624`) | Yes | [code][14] |
| Modified stock | Yes, RGSP in its model list | [code][15] |
| muOS 2606.0 | Yes, own RG SP download | [code][16] |
| ROCKNIX (H700 image, 2026-12-02) | Yes, own device file added 2026-08-04 | [code][17] |
| BaseOS with NextUI or plorpOS | Yes | [guide][4], [code][10] |
| Knulli | **Doubtful.** A guide lists it [4], but the latest stable (2026-05-11) came out before the console and has no RG SP image. The main branch has no RG SP folder either | [code][18] |

Do not promise Knulli on the RG SP. If the card carries Knulli, note its exact version.

**Card layouts to expect**

| System | Partitions | What a Mac can read |
|---|---|---|
| Stock, large card | GPT. Games first (FAT32), `boot-resource` 32 MB (FAT), `env` 16 MB raw, `boot` 64 MB raw, system 7-8 GB (ext4), more ext4 after it [guide][19], [code][20] | Games and `boot-resource` |
| BaseOS, and the arrangement it calls "stock-mod" | `special`, `boot-resource`, `env`, `boot`, `rootfs`, `UDISK`, `primary`. **Games are partition 7** [code][21] | The same two |
| muOS | `spare`, `boot-resource`, `env`, `boot`, `rootfs`, `roms` (partition 6) [code][22] | `roms` if FAT32 or exFAT; `boot-resource` |
| Knulli | Two small Linux ones, `BATOCERA` 4 GB FAT32, `SHARE` exFAT (ext4 in old installs) [docs][23] | `BATOCERA`, and `SHARE` if exFAT |
| ROCKNIX | `ROCKNIX` boot partition and `STORAGE` [code][17]. The format of `STORAGE` was not checked | At least the first |

The stock tables come from sister models with the same chip (RG35XX SP, RG34XX SP). For the RG SP they are [inferred].

- **Do not find the games partition by number.** Stock can use 1, others 6 or 7. Use its contents.
- **The disk identifier is not an identity.** A stock RG35XX SP card [19] and muOS's RG SP and RG34XX SP layouts [22] carry the *same* GPT disk id (`AB6F3888-…-80941DCB40BC`). It is copied with the image. This backs V7, and is one more reason for Coverly's own file on the card.
- **A stock Anbernic may format the games partition if it cannot mount it**, for example when it was left dirty [code analysis of a sister model][20]. Coverly must always eject properly, wait for it, and say so.
- That same analysis says stock runs `update/update.sh` from either card as administrator [20]. Coverly must never create `update/`, `dmenu.bin` or `appfs.img` on a card.

**Second slot.** One stock report from a sister model shows an exFAT card in slot 2 [code][24], and the other analysis lists FAT, exFAT and NTFS there [20]. On stock, slot 1 is mounted at `/mnt/mmc` and slot 2 at `/mnt/sdcard` [code][25].

**Cable.** muOS has a USB setting with the choices none, ADB and MTP [code][26]. For stock, nothing was found. This route is not needed: the card comes out.

### 2.3 Ayaneo Pocket DS

- It opens like a Nintendo DS, with two screens. Systems: Android 13 as sold. ROCKNIX also starts from a card and leaves Android inside; the Pocket DS is on that guide's list, after installing its boot loader [guide][27], and there is a device file for it [code][28].
- No source says where **this owner's** ES-DE folder is. By default ES-DE puts its `ES-DE` folder in internal memory and the games folder where the user chooses (`devices-storage-layouts.md` §5.5). **The card alone may therefore not answer the question.** If the card has no `ES-DE` folder, look on the console: ES-DE's own menu, or the Files app.
- He may use another program instead of ES-DE. A guide recommends Cocoon for this console [guide][5], and it ships with AYASpace.
- The setup guide's author keeps his games on an external USB disk [5]. If Miguel does the same, the USB-C port is busy and the disk is what must be read.

### 2.4 Android cards that a Mac cannot read

If a card was set up as **internal** storage, Android formats and encrypts it, and only that console can read it [docs][29]. Coverly must say "this card belongs to the console and cannot be read here", and never offer to initialise it. "Portable" cards read normally.

## 3. What a Mac does to a card

Tried on FAT32 and exFAT images made for this purpose [test].

| Situation | Result |
|---|---|
| Normal mount, nothing copied | `.fseventsd` appears within seconds. **The card changed** |
| Normal mount of a card with the "not closed properly" mark | macOS clears the mark without asking. **The card changed** |
| A folder and file created from the Mac | It also left `._Roms`, the kind of file ES-DE shows as a duplicate |
| `diskutil mount readOnly`, FAT32 | Every byte identical before and after, even after reading files. Trying to write fails |
| `diskutil mount readOnly`, exFAT, device that can be written | **It writes.** While mounted, nothing. When it is unmounted, macOS rewrites the 6144 bytes of the boot region, and changes the "percent in use" byte if it was different. Found on 2026-12-22 while writing the script |
| The same on a write-protected device | 0 bytes written |
| The same, on a card with the mark | **Refuses to mount.** The card does not change |
| The same card on a write-protected device | Mounts, and nothing changes |
| A small program that refuses automatic mounts | Worked: normal mount refused, read-only mount allowed when asked |
| Bytes-written counter in `ioreg` | 0 after a read-only mount of FAT32; 6144 after unmounting a read-only exFAT; 24,576 after a normal one. No password needed. Read it **after** unmounting |

Limits: these were disk images, not a card in a reader. The first real card must confirm it, and the procedure stops if it does not.

Two locks are used together:

1. **The switch on the SD adapter**, set to LOCK, *before* it goes into the computer. It is the only one that also works on dirty cards. It does not protect inside the card: the reader has to obey it, and users report readers that misread it [guide][30]. So it is always checked. A direct microSD reader has no switch.
2. **The program that refuses automatic mounts** (`DARegisterDiskMountApprovalCallback`, part of macOS). It needs no installation or password, and must be running *before* the card goes in. `/etc/fstab` cannot replace it for a new card: it needs the volume's name or id beforehand, and an administrator password.

## 4. Procedure for the analysis script

Written as [`scripts/dev/analyze-card.sh`](../../scripts/dev/analyze-card/README.md), and tried on disk images only. No real card has been read with it yet. It is stricter than the steps below in one point (step 11).

The first card is a trial with nothing important on it. It counts only if it was locked, was mounted, read and unmounted, and 0 bytes were written; the script then says "PRUEBA SUPERADA". A card that was never mounted proves nothing about the reader.

### 4.1 Fixed rules

- It only works on **the disk that appeared after starting**. It never touches one that was already there. "Disco Backup" must be unplugged or, if connected, is excluded by being in the starting list. If its name appears later, stop.
- It never runs: `eraseDisk`, `partitionDisk`, `repairVolume`, `repairDisk`, `fsck`, `newfs_*`, `rename`, `enableJournal`, `dot_clean`, `mdutil`, `chflags`, `touch`, `rm`, `mv`, or `cp` towards the card. It never uses `force`.
- It never opens the Finder on the card. Mount points are folders of its own, outside `/Volumes`.
- It does not use `sudo`. If something needs it, that data is reported as "not read".
- It does not connect or query any console over USB.
- The result is stored on the computer, outside the repo, and Miguel reads it before sharing it.

### 4.2 What it never opens

It may **count** these or say they exist. It never opens them, and their names never enter the result.

| Never opened | Why |
|---|---|
| `saves`, `save`, `saves_RA`, `states`, `states_RA`, `MUOS/save`, `MUOS/pickles`, `Saves`, memory cards, `.srm .sav .state* .mcr .mcd .ps2` | Saves |
| `retroarch.cfg`, `es_settings.xml`, `batocera.conf`, `knulli.conf`, `system.cfg`, any `*.cfg *.conf *.ini` not on the list in 4.6 | They can hold account names, passwords and Wi-Fi keys |
| `wpa_supplicant*`, `system-connections`, `*.nmconnection`, `wifi*` | Wi-Fi |
| `prod.keys*`, `title.keys*`, `*.keys`, `*.rap`, `*.rif`, `*.tik`, `*.cert`, `*.pem`, `.ssh` | Keys and licences |
| `bios`, `Bios`, `BIOS`, `MUOS/bios` | Only "exists" and number of files |
| `Android/data`, `Android/obb` | Only "exists" |
| `DCIM`, `Pictures`, `Movies`, `Music`, `Download`, `Documents` and any unknown folder | Personal. Reported as "N other folders", without names |
| The games themselves | Not needed. Only size and extension |

### 4.3 Steps

**A. Before inserting**
1. Turn the console off completely, not asleep. Take out one card. Write on paper: console, slot 1 or 2.
2. Card in the adapter, switch on LOCK.
3. The script stores the list of connected disks (`diskutil list -plist external physical`).
4. It starts the mount blocker, for new external disks only, and waits for "ready". If it does not start, it ends here.
5. It asks: "Insert the card now". Warn: *if macOS says it cannot read the disk, press **Ignore**. Never Initialise.*

**B. Recognise the disk without mounting it**
6. Exactly one new disk must appear. Zero or two: stop.
7. `diskutil info -plist` for the disk and each partition. Keep: total size, removable or not, scheme (GPT or MBR), and for each partition its number, name, type, size, file system and volume name.
8. Show the size and ask: "Is this the card you just inserted?"
9. Check that nothing of that disk is mounted. If something is, the blocker failed: eject and stop.
10. The starting `Bytes (Write)` counter of that disk (`IOBlockStorageDriver` in the I/O registry) is stored **as soon as the disk appears**, before the question of step 8, which can stay open for minutes. If it has changed by now, stop. If it was not 0, record it, warn, and never say that nothing was written without that doubt. Here and again before closing, also when nothing was mounted: the blocker is alive and no other disk has appeared.
11. Check `WritableMedia`. `false`: the switch works. `true`: **do not mount anything.** Keep the partition list, say so, and ask for another adapter or reader. A read-only mount is not enough: on exFAT, unmounting writes (section 3).

**C. Mount read-only**
12. Only partitions with FAT or exFAT. The rest are noted and left alone.
13. One at a time: `diskutil mount readOnly nobrowse -mountPoint <own folder> <partition>`, with the blocker allowing only that partition and only at that moment.
14. **Before listing anything**, check two things: `mount` says `read-only`, and `WritableVolume` is `false`. If either fails, unmount and stop.
15. If it refuses to mount: note "it was not closed properly". **Do not repair it.** Put the card back in the console, turn it on, turn it off from its menu, and try again.

**D. List**
16. Walk the folders with `lstat` only, without following links or leaving the volume. Skip the folders in 4.2 after counting them.
17. Collect the facts in section 5. Compare art names with game names in memory; only percentages leave.
18. Any read error is counted and reported. A reading with errors is "incomplete", never "empty".
19. Time the listing: seconds, files and folders. This feeds the read/write strategy.

**E. Close and prove it**
20. Unmount, then read the counter again. If it cannot be unmounted, the bytes are "not checked", never 0. **It must be the same as in step 10.** If it changed, say so first, in capitals, with the number of bytes.
21. `diskutil eject`. Wait for the confirmation before saying "you can take it out".
22. Stop the blocker, by the process the script started. It must also stop if the script fails or is cancelled.
23. Next card, from step 1.

**The result is valid only if** steps 9, 14 and 20 passed, the blocker lived until the card was let go, and macOS confirmed the ejection.

### 4.4 Linux partitions

macOS has no reader for ext4: none is among this Mac's file systems [test].

- **For the profiles they are not needed.** Names, sizes and order are read without opening them, and are enough to tell the systems apart.
- The one real loss is on **old Knulli installs**, whose games partition is ext4, and possibly ROCKNIX. There, the answer is: use the second card, or read it on Linux. Coverly must say "the Mac cannot read this card's games partition", not "empty card".
- If one day they must be read, `debugfs` opens read-only unless told otherwise, and `-c` forces it [docs][31]. It needs an installation and an administrator password, and would expose Wi-Fi and accounts. **Do not include it.**
- Do not install programs that mount ext4 for this: they can write.

### 4.5 Which system is it

Presence only, in this order. Two matches or none: "not sure".

| Sign | System |
|---|---|
| Volume `BATOCERA` and `boot/knulli.board` or `knulli-boot.conf` | Knulli |
| `MUOS` folder at the root, or partitions named `spare` and `roms` | muOS |
| Volume `ROCKNIX` | ROCKNIX. On the Rotate it is the unofficial version |
| Partitions `uboot` and `bootfs`, then ext4 | base618, Armbian or plorpOS, on the Rotate |
| Small FAT with `bootlogo.bmp`, a FAT32 with `Roms` and `anbernic` | Anbernic stock or modified stock. **The card alone may not tell them apart** |
| Partitions `special … UDISK, primary` | BaseOS or the "stock-mod" arrangement |
| One volume, with `Android` at the root | Game card used in an Android console |
| One volume, `ROMs` or `Roms` only | Game card; the console is not known |
| A large partition with no readable format, and no system partitions | Perhaps an Android card used as internal storage [inferred] |

### 4.6 Small files it may open

Only if smaller than 64 KB, and only these: `boot/knulli.board`, `systems.txt` in the ES-DE games folder, and `<system>/systeminfo.txt` for the first three systems. Everything else is only named.

## 5. Facts to bring back

**For each card**
1. Console and slot (Miguel says it), brand and nominal size.
2. Real size, free space, GPT or MBR, removable or not.
3. Partition table: number, name, type, size, format, volume name.
4. Does each volume have its own id? Do two of his cards share a volume id or a disk id? Answer yes or no, not the ids.
5. Was it dirty? On a locked card this is "not known": it mounts the same, and reading the mark needs a password. Did the switch work? Bytes written (must be 0).

**For the profile**
6. System detected, and by which signs.
7. Exact name and capitals of the games folder (`Roms`, `ROMS`, `ROMs`, `roms`).
8. System folder names exactly as they are, with the number of games and extensions of each. Unknown names are shown to Miguel before they leave.
9. Art: folder, format, typical size in pixels, and the percentage that matches a game's name.
10. `gamelist.xml`: exists or not, where, and its size. Not opened.
11. Is there an `ES-DE` folder? Does it have `downloaded_media` and `gamelists`? Is there `RetroArch`?
12. Several discs: `.m3u`, one folder per game, or loose.
13. Saves: which folder exists, and how many files. Nothing more.
14. Leftovers from a Mac: number of `._*`, `.fseventsd`, `.Spotlight-V100`, `.Trashes`.

**For the reading strategy**
15. Files, folders, largest folder, and files above 4 GB.
16. Seconds to list everything, first and second time.

**Asked of Miguel, not read from the card**
17. The system version shown on the "About" screen, in a photo **with Wi-Fi, account and serial number covered**.
18. Did he change the system of any console?
19. RG SP: one card or two? With two, where are the games?
20. Ayaneo and Rotate: which program opens his games, and where it says its folder is. Remove the serial number of the card from the path (`/storage/XXXX-XXXX`).
21. Ayaneo: does he keep games inside, on the card, or on an external disk?

**Order of the cards**: first the RG SP game card if there is one, then the RG SP system card, the Rotate and the Ayaneo. A spare card with nothing important should go first of all, to confirm section 3 on his reader.

## 6. What changes in the documents

- §16.2, question 1 is half answered: the RG SP is sold with Linux. What remains is whether it was changed.
- §16.2, question 6 is answered in part: the Ayaneo has a removable card. The `ES-DE` folder remains open.
- `anbernic-stock` must be described as "Anbernic with Linux". Anbernic with Android needs its own entry that reads existing folders.
- V7 gains evidence: the disk id is shared between images.
- Reading a card in the app has the same problem as the script: **by the time Coverly notices the card, macOS has already mounted it normally and written to it**. "Connecting only notifies and reads" is true of Coverly, not of the Mac. Say so in the spec and do not promise that the card stays untouched.
- C1 must eject cleanly, because a stock Anbernic may format a games partition it cannot mount.

## 7. Notes on this research

- Anbernic's shop pages did not answer (too many requests). The maker data comes from its other site, `win.anbernic.com`.
- The checks on macOS used disk images made for this research. No real card was mounted.

## Sources (read 2026-12-22)

[1]: https://win.anbernic.com/product/699.html
[2]: https://win.anbernic.com/product/749.html
[3]: https://ayaneo.com/article/892
[4]: https://retrohandhelds.gg/anbernic-rg-sp-setup-guide/
[5]: https://retrohandhelds.gg/ayaneo-pocket-ds-setup-guide/
[6]: https://retrododo.com/ayaneo-pocket-ds-review/
[7]: https://retrocatalog.com/retro-handhelds/pocket-ds
[8]: https://github.com/TheGammaSqueeze/GammaOSNext/releases/tag/v1.4.1-ANBERNICRGROTATE
[9]: https://github.com/beebono/distribution/releases/tag/beta-20260818
[10]: https://github.com/thwonp/plorpOS
[11]: https://github.com/thwonp/base618/blob/main/docs/boot-chain.md
[12]: https://joeysretrohandhelds.com/guides/anbernics-rglauncher-setup-guide/
[13]: https://www.notebookcheck.net/Anbernic-RG-SP-pricing-and-availability-details-revealed-for-new-clamshell-handheld.1358929.0.html
[14]: https://github.com/Handtop/handtop/blob/main/ports/evidence/stock-firmware.md
[15]: https://github.com/cbepx-me/Anbernic-H700-RG-xx-StockOS-Modification
[16]: https://github.com/MustardOS/mustardos.github.io/blob/main/_data/devices/rgsp.yml
[17]: https://github.com/ROCKNIX/distribution
[18]: https://github.com/knulli-cfw/knulli-linux/releases
[19]: https://macromorgan.blogspot.com/2024/05/anbernic35xxspinfoextract.html
[20]: https://github.com/wilcox101-maker/Anbernic_RG34XXSP_Redux/blob/main/docs/stock-userspace.md
[21]: https://github.com/pvaibhav/BaseOS/blob/main/docs/00-boot-chain-and-partitions.md
[22]: https://github.com/MustardOS/roux/blob/main/device/rgsp/base/layout.json
[23]: https://knulli.org/guides/partitioning/
[24]: https://github.com/LPF970915/PegasusG-by-ROC/blob/main/docs/RG34XXSP_H700_SYSTEM_HARDWARE_BASELINE.md
[25]: https://github.com/game-de-it/rg35xx/releases
[26]: https://github.com/MustardOS/internal/blob/main/script/system/usb_gadget.sh
[27]: https://retrogamecorps.com/2025/03/03/linux-on-the-odin-2-rocknix-guide/
[28]: https://github.com/ROCKNIX/distribution/blob/main/projects/ROCKNIX/devices/SM8550/linux/dts/qcom/qcs8550-ayaneo-pocketds.dts
[29]: https://source.android.com/docs/core/storage/adoptable?hl=en
[30]: https://discussions.apple.com/thread/2166984
[31]: https://manpages.debian.org/unstable/e2fsprogs/debugfs.8.en.html

1. RG Rotate, maker: https://win.anbernic.com/product/699.html
2. RG SP, maker: https://win.anbernic.com/product/749.html
3. Pocket DS, maker: https://ayaneo.com/article/892
4. RG SP setup guide: https://retrohandhelds.gg/anbernic-rg-sp-setup-guide/
5. Pocket DS setup guide: https://retrohandhelds.gg/ayaneo-pocket-ds-setup-guide/
6. Pocket DS review: https://retrododo.com/ayaneo-pocket-ds-review/
7. Pocket DS data sheet: https://retrocatalog.com/retro-handhelds/pocket-ds
8. GammaOS for the Rotate: https://github.com/TheGammaSqueeze/GammaOSNext/releases/tag/v1.4.1-ANBERNICRGROTATE (text read on https://newreleases.io/project/github/TheGammaSqueeze/GammaOSNext/release/v1.4.1-ANBERNICRGROTATE)
9. Unofficial ROCKNIX T618: https://github.com/beebono/distribution/releases/tag/beta-20260818
10. plorpOS: https://github.com/thwonp/plorpOS
11. base618 boot chain: https://github.com/thwonp/base618/blob/main/docs/boot-chain.md
12. RGLauncher guide: https://joeysretrohandhelds.com/guides/anbernics-rglauncher-setup-guide/
13. RG SP release: https://www.notebookcheck.net/Anbernic-RG-SP-pricing-and-availability-details-revealed-for-new-clamshell-handheld.1358929.0.html
14. Stock images analysed: https://github.com/Handtop/handtop/blob/main/ports/evidence/stock-firmware.md
15. Modified stock: https://github.com/cbepx-me/Anbernic-H700-RG-xx-StockOS-Modification
16. muOS, RG SP: https://github.com/MustardOS/mustardos.github.io/blob/main/_data/devices/rgsp.yml
17. ROCKNIX: https://github.com/ROCKNIX/distribution
18. Knulli releases: https://github.com/knulli-cfw/knulli-linux/releases
19. Partition table of a stock RG35XX SP: https://macromorgan.blogspot.com/2024/05/anbernic35xxspinfoextract.html
20. Stock RG34XX SP analysis: https://github.com/wilcox101-maker/Anbernic_RG34XXSP_Redux/blob/main/docs/stock-userspace.md
21. BaseOS partitions: https://github.com/pvaibhav/BaseOS/blob/main/docs/00-boot-chain-and-partitions.md
22. muOS card layout, RG SP: https://github.com/MustardOS/roux/blob/main/device/rgsp/base/layout.json
23. Knulli partitioning: https://knulli.org/guides/partitioning/
24. RG34XX SP measured on the console: https://github.com/LPF970915/PegasusG-by-ROC/blob/main/docs/RG34XXSP_H700_SYSTEM_HARDWARE_BASELINE.md
25. Mount points on H700: https://github.com/game-de-it/rg35xx/releases
26. muOS USB modes: https://github.com/MustardOS/internal/blob/main/script/system/usb_gadget.sh
27. ROCKNIX guide listing the Pocket DS: https://retrogamecorps.com/2025/03/03/linux-on-the-odin-2-rocknix-guide/
28. ROCKNIX Pocket DS device file: https://github.com/ROCKNIX/distribution/blob/main/projects/ROCKNIX/devices/SM8550/linux/dts/qcom/qcs8550-ayaneo-pocketds.dts
29. Android adoptable storage: https://source.android.com/docs/core/storage/adoptable?hl=en
30. Lock switch reports, seen in a search extract: https://discussions.apple.com/thread/2166984
31. debugfs manual: https://manpages.debian.org/unstable/e2fsprogs/debugfs.8.en.html

GitHub files were read through its API on each project's default branch. The `main` in some links is assumed, so check those links before publishing them. Several of these projects distribute systems or list emulators: they are evidence for this document and must not be linked from the app or the website.

## Open points

- Whether any of Miguel's consoles has had its system changed.
- Whether the RG Rotate and the Pocket DS offer file transfer (MTP) and ADB as sold: expected because they are Android, but no source shows it on those models.
- Whether the stock RG SP offers any data over the cable: nothing found.
- Where Miguel's ES-DE folder is on the Ayaneo; it may be in internal memory, so the card may not answer it. It is also unknown whether he uses ES-DE at all.
- The exact partition table of a stock RG SP card: the tables found are from sister models with the same chip.
- Which folders come on a card sold by Anbernic with the RG Rotate, and whether it is exFAT.
- Whether Knulli has a test version for the RG SP: one guide lists it, the project's stable release and main branch do not show it.
- Whether the mount blocker, the lock switch and the write counter behave the same with a real card reader: only disk images were tested.
- USB speed of the Pocket DS: USB 3.2 Gen 2 appears on one spec site that could not be opened directly.
- The number of slots on the RG Rotate is inferred as one from the maker's wording.
- The format of ROCKNIX's STORAGE partition was not checked.
