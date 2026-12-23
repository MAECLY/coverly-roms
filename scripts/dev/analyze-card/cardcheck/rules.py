"""What may be read, named and concluded about a card.

The rules come from docs/02-research/devices-consoles.md, sections 4.2, 4.5
and 4.6. Nothing here touches a disk.
"""

import re
import unicodedata

SAVE_FOLDERS = {"saves", "save", "saves_ra", "states", "states_ra", "savestates", "savefiles",
                "memcards", "memcard", "memory cards", "pickles"}
BIOS_FOLDERS = {"bios"}
GAMES_FOLDERS = {"roms"}
# Never opened nor named, although some are also the name of a system.
PERSONAL_FOLDERS = {"dcim", "pictures", "movies", "music", "download", "downloads", "documents", "desktop", "videos",
                    "podcasts", "audiobooks", "recordings", "ringtones", "alarms", "notifications"}
MAC_FOLDERS = {".fseventsd", ".spotlight-v100", ".trashes", ".temporaryitems", ".ds_store"}

SAVE_FILE = re.compile(r"\.(srm|sav|state.*|mcr|mcd|mc|ps2|dsv|gci|eep|fla|sra)$", re.I)
KEY_FILE = re.compile(r"^(prod|title|dev)\.keys|\.(keys|rap|rif|tik|cert|pem|p12|key)$|^id_(rsa|ed25519)", re.I)
SETTINGS_FILE = re.compile(r"^(wpa_supplicant|wifi)|\.(cfg|conf|ini|nmconnection|opt|cnf)$|^es_.*\.xml$", re.I)

DISC = set("cue chd iso gdi ccd cso pbp img mdf cdi toc nrg rvz wbfs gcz wux wud ciso zso".split())
GAMES = DISC | set("""
zip 7z rar bin gb gbc gba dmg nes unf unif fds sfc smc fig swc bs st n64 z64 v64 ndd nds dsi srl 3ds cia cci cxi 3dsx
md gen smd 68k sms gg sg sc 32x pce sgx a26 a52 a78 lnx jag j64 ws wsc ngp ngc ngpc vb vec col int o2 min pak psv vpk
pkg nsp xci nsz xcz nro wad gcm dol m3u p8 tic wasm love scummvm svm d64 t64 tap tzx prg crt adf adz hdf ipf lha dsk
cas mx1 mx2 rom ri tfc sna z80 trd scl atr xex xfd car st stx msa d88 fdi hdi pdx neo sh pbp elf exe dosz conf32 lr
mgw supervision sv chf arduboy hex tgc bs sufami uze pc2 pokemini ps3 psn squashfs wua
""".split())
IMAGES = set("png jpg jpeg webp bmp qoi gif tga".split())

ART_FOLDERS = {"imgs", ".res", ".media", "images", "media", "box", "boxart", "covers", "downloaded_images", "screenshots",
               "snaps", "titles", "wheel", "marquee", "marquees", "thumbs", "thumbnails", "fanart", "mixart",
               "named_boxarts", "named_snaps", "named_titles", "3dboxes", "miximages", "titlescreens", "backcovers",
               "physicalmedia", "preview", "splash", "imgs_small", "imgs_med", "imgs_large"}
ART_SUFFIX = re.compile(r"-(image|thumb|marquee|fanart|boxback|box|wheel|titleshot|map|cartridge|bezel|screenshot)$", re.I)

SYSTEMS = set("""
3do 3ds n3ds adam ags amiga amiga500 amiga600 amiga1200 amigacd32 amigacdtv cd32 amstradcpc cpc amstrad android
androidapps androidgames apple2 apple2gs aquarius arcade arcadia arduboy arduboys astrocade atari atari2600 atari5200
atari7800 atari800 atarijaguar atarijaguarcd atarilynx atarist atarixe atomiswave auco32x bbcmicro bk c128 c16 c64
capcom cannonball cavestory cdi cdimono1 cdtv channelf chailove coco coleco colecovision commodore cplus4 cps cps1 cps2
cps3 crvision daphne desktop devilutionx doom dos dragon32 dreamcast dc easyrpg eduke32 electron emulators epic
fairchild famicom fba fbn fbneo fbalpha fc fds ffplay fiftytwohundred flash fmtowns fm7 gamate gameandwatch gamecom
gamecube gc gc-tdc gameboy gamegear gb gba gba2players gb2players gbc gbc2players genesis gg gmaster gw gx4000 hack
hbmame hbmame2 hikaru intellivision j2me jaguar jaguarcd laserdisc lcdgames lua love lowresnx lynx macintosh mame
mame-advmame mame-mame4all mame-libretro mame2003 mame2010 mastersystem ms md md32x mdcd mdmsu megacd megacdjp
megadrive megadrivejp megaduck mesen mess model2 model3 moonlight msx msx1 msx2 msxturbor msu msu1 msu-md mugen
multivision music mv n64 n64dd naomi naomi2 naomigd nds ndsi neocd neogeo neogeocd neogeocdjp nes nesh nex ngage ngp
ngpc nokia nintendo_3ds o2em odyssey odyssey2 openbor openlara oric palm pc pc88 pc98 pc-88 pc-98 pce pcecd pcengine
pcenginecd pcfx pdp1 pet pico pico8 pico-8 plugplay pokemini poke ports posix prboom ps ps1 ps2 ps3 ps4 psp pspminis
psvita psx pv1000 pygame quake quasi88 raze reminiscence samcoupe satellaview saturn sat saturnjp scummvm scv sdlpop
sega32x sega32xjp sega32xna segacd segasgone sfc sfcd sg-1000 sg1000 sgb sgbh sgfx shmups singe sms snes snesh snesna
snes-msu1 solarus spectravideo ss steam stv sufami supergrafx superufo supervision supracan switch symbian systemsp
systems tg-cd tg16 thirtytwox thomson ti99 tic tic80 to8 trs-80 tyrian vb vectrex vemulator vgm vic20 videopac
vircon32 virtualboy vita vmac vpinball vsmile wasm4 wii wiiu wine wonderswan wonderswancolor ws wsc wswan wswanc x1
x68000 xbox xbox360 xegs xrick xash3d_fwgs zmachine zx81 zxs zxspectrum varcade a2600 a5200 a7800 a800 col int lynx
mdcd nec pkm sgg sneshacks neshacks gbahacks gbchacks gbhacks mdhacks seventyeighthundred zinc onscripter bennugd
""".split())

VOLUME_NAMES = set("""
batocera share knulli rocknix storage muos roms rom games boot boot-resource boot_resource bootfs uboot special env rootfs
udisk primary spare anbernic userdata data recovery misc private overlay opt extend linux root system android_meta
android_expand resource kernel batocera1 sdcard volumn esp efi
""".split()) | {"", "no name", "untitled", "sd card", "basic data partition", "microsoft basic data", "linux filesystem",
               "linux", "efi system partition", "untitled 1", "untitled 2", "untitled 3", "untitled 4", "sin título",
               "generic", "new volume", "nuevo vol"}

FAT = {"msdos", "exfat"}

# A whole id, or the serial number of a FAT, exFAT (1A2B-3C4D) or NTFS volume.
# Android puts the last ones in the path of a card: /storage/1A2B-3C4D/ROMs.
SERIAL = re.compile(r"(?<![0-9A-Za-z])(?:[0-9A-F]{8}-(?:[0-9A-F]{4}-){3}[0-9A-F]{12}|[0-9A-F]{16}|"
                    r"[0-9A-F]{4}[-\u2010-\u2015]?[0-9A-F]{4})(?![0-9A-Za-z])", re.I)


def without_serials(text):
    return SERIAL.sub("(número oculto)", text)


def extension(name):
    dot = name.rfind(".")
    return name[dot + 1:].lower() if dot > 0 else ""


def file_kind(name):
    """mac, save, key, settings, game, image or other. Never the name itself."""
    if name.startswith("._") or name.lower() == ".ds_store":
        return "mac"
    if KEY_FILE.search(name):
        return "key"
    if SAVE_FILE.search(name):
        return "save"
    if SETTINGS_FILE.search(name):
        return "settings"
    if name.lower().endswith(".p8.png"):
        return "game"
    kind = extension(name)
    if kind in IMAGES:
        return "image"
    return "game" if kind in GAMES else "other"


def match_key(stem):
    return unicodedata.normalize("NFC", stem).casefold()


def is_known(name):
    low = unicodedata.normalize("NFC", name).lower().strip()
    return low in SYSTEMS or low in VOLUME_NAMES


def printable(name):
    """The name for a person: controls, direction marks and broken bytes shown."""
    out = []
    for char in name:
        if unicodedata.category(char)[0] in "CZ" and char != " ":
            out.append("<%04X>" % ord(char))
        else:
            out.append(char)
    return "".join(out)


SYSTEM_LABELS = {
    "knulli": "Knulli",
    "muos": "muOS",
    "rocknix": "ROCKNIX",
    "plorpos": "base618, Armbian o plorpOS",
    "anbernic": "Anbernic de fábrica, o de fábrica modificado (la tarjeta sola no los distingue)",
    "baseos": "BaseOS o la disposición «stock-mod»",
    "android-games": "Tarjeta de juegos de una consola Android",
    "games": "Tarjeta de juegos (no se sabe de qué consola)",
    "android-internal": "Quizá una tarjeta que Android usa como memoria interna (solo la lee esa consola)",
    "unsure": "No es seguro",
}


def recognise(partitions, roots):
    """The system by presence only: exactly one match, or "unsure"."""
    named = [p["name"].lower() for p in partitions]
    volumes = {(p.get("volume") or "").upper() for p in partitions}
    names = set(named)
    at_root = {number: signs["root"] for number, signs in roots.items()}
    anywhere = set().union(*at_root.values()) if at_root else set()
    single = len(partitions) == 1
    found = []

    if "BATOCERA" in volumes and any(signs["has_board"] for signs in roots.values()):
        found.append("knulli")
    if "muos" in anywhere or {"spare", "roms"} <= names:
        found.append("muos")
    if "ROCKNIX" in volumes or "rocknix" in names:
        found.append("rocknix")
    if {"uboot", "bootfs"} <= names and any(
            "linux" in str(p["type"]).lower() for p in partitions[named.index("bootfs") + 1:]):
        found.append("plorpos")
    logo = any(p["number"] in at_root and p["size"] <= 512_000_000 and "bootlogo.bmp" in at_root[p["number"]]
               for p in partitions)
    if logo and any({"roms", "anbernic"} <= names_here for names_here in at_root.values()):
        found.append("anbernic")
    if {"special", "udisk", "primary"} <= names and \
            named.index("special") < named.index("udisk") < named.index("primary"):
        found.append("baseos")
    if single and "android" in anywhere:
        found.append("android-games")
    if single and "roms" in anywhere and not anywhere & {"android", "muos"}:
        found.append("games")
    if partitions and len(partitions) <= 2 and not roots:
        largest = max(partitions, key=lambda p: p["size"])
        if not largest.get("filesystem") and largest["size"] * 2 > sum(p["size"] for p in partitions):
            found.append("android-internal")
    return (found[0] if len(found) == 1 else "unsure"), found
