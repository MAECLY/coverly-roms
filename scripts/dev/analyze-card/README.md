# Analyse a handheld's card without writing on it

```sh
scripts/dev/analyze-card.sh
```

One command, no options. It asks everything in Spanish, one step at a time, and says when the card can come out. It needs macOS and Apple's developer tools (`swiftc` and `python3`); without them it stops. It never uses `sudo` and installs nothing.

The specification is [devices-consoles.md](../../../docs/02-research/devices-consoles.md), sections 3 to 5.

## What happens

1. It asks which card it is, and asks for an SD adapter with its tab on LOCK.
2. It stores the list of connected disks. Those are never touched.
3. It compiles `mount_blocker.swift` in a private temporary folder and starts it. macOS then cannot mount a new disk by itself.
4. It waits for the card. Exactly one new disk must appear, and the user confirms its size.
5. It checks that nothing was mounted, reads the counter of bytes written, and checks that the card is locked.
6. It mounts each FAT or exFAT partition with `diskutil mount readOnly`, in its own folder, checks that it is read-only, lists it twice and unmounts it.
7. It reads the counter again (it must be the same), ejects the card, waits for macOS to confirm it and for the user to take it out, and only then stops the blocker.

When it fails, is cancelled with Ctrl-C or loses its terminal, it does step 7 all the same, without waiting for him to take it out. A disk he did not confirm is left alone, not ejected. If the card cannot be unmounted it is never forced: the program says not to take it out, and what to do.

**An unlocked card is not opened.** Only its partition list is kept. Tested on macOS 27.3.1: a `readOnly` mount of an exFAT volume on a device that can be written rewrites 6144 bytes, its boot region, when it is *unmounted*. The dossier's first version allowed this case.

## The result

A new folder for each card in `~/Coverly-analisis-de-tarjetas/`, readable only by the user: `informe.md` for him and `datos.json` for the profiles. It is outside the repository, the Desktop and Documents, which iCloud may upload.

- No game, save or personal folder name, no volume or disk id, no serial number. Personal and unknown folders at the root are counted, not listed.
- System folders, volumes and partitions with a name that is not in the usual list are shown to the user, who decides whether they are kept.
- The only files opened are the three of section 4.6. So the size of the art in pixels (section 5, point 9) is not measured: that needs opening the images. The result gives their size in bytes.
- If any of the checks fails the result says it is not valid, and why.
- Whether two cards share an id is only known for cards analysed in the same run, because no id is stored.

## Files

| File | What it does |
|---|---|
| `../analyze-card.sh` | Checks the computer and starts the program |
| `run.py` | The program with physical disks only |
| `mount_blocker.swift` | Refuses mounts; reads a disk's identity and its counter of written bytes |
| `cardcheck/session.py` | The steps, in order, and the closing |
| `cardcheck/disks.py` | The only macOS commands it runs |
| `cardcheck/walk.py` | The listing: the only code that reads a card |
| `cardcheck/rules.py` | What is private, what is known, which system it is |
| `cardcheck/report.py` | What leaves, as JSON and Markdown |
| `cardcheck/ui.py` | Questions and Ctrl-C |

## Tests

```sh
scripts/dev/analyze-card/tests/run.sh          # rules and listing, seconds
scripts/dev/analyze-card/tests/run.sh --images # everything, on disk images; about 7 minutes
```

The image tests make their own disk images in one folder (`COVERLY_CARD_LAB`, or a temporary one), mount them only inside it, and touch a device only after the I/O registry says that its image file is in that folder. Each image is hashed whole before and after.

The user's program cannot be switched to images: it has no option or variable for it, and the code that accepts an image is only compiled into the blocker of the tests (`-D IMAGE_LAB`). The test version refuses physical disks.

### What the tests do not prove

A disk image is not a card in a reader. These are for the first real card, one that does not matter:

- That the reader obeys the LOCK tab and macOS then reports the card as not writable.
- That the blocker stops the automatic mount of a physical card. On images, macOS asked it and obeyed.
- That the counter of written bytes counts what reaches the card, in this reader and in a Mac's own SD slot.
- What a failing card does. A read that never returns cannot be interrupted. Damage that reads as zeros does not even give an error: macOS shows fewer files and the listing looks complete.
- What macOS does when the card is pulled out while it is open. On images the disk leaves by a forced detach, which unmounts first.
- Whether macOS mounts by itself a disk that is still connected when the blocker ends. That is why the program asks for it to be taken out.
- What macOS asks the first time Terminal reads a removable volume.
