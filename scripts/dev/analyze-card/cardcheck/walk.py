"""List one mounted volume: names, sizes and counts, never contents.

Only `lstat` data is used, links are not followed and the volume is not left.
Folders of saves and BIOS are counted; personal and unknown ones are not even
listed. The three small files of the dossier (4.6) are the only ones opened.
No name of a game, save or unknown folder is in the result, except the system
folders, which report.py holds back until the user has seen them.
"""

import os
import stat
import statistics

from . import rules

SMALL_FILE = 64 * 1024
MAX_DEPTH = 40
MAX_ENTRIES = 3_000_000
FOUR_GB = 4 * 1024**3 - 1


class Art:
    def __init__(self):
        self.stems, self.sizes, self.formats = [], [], {}

    def add(self, name, size):
        kind = rules.extension(name)
        self.stems.append(name[: -len(kind) - 1])
        self.sizes.append(size)
        self.formats[kind] = self.formats.get(kind, 0) + 1

    def facts(self, folder, games, game_folders=frozenset()):
        def matches(stem):
            tries = (stem, stem.rsplit(".", 1)[0], rules.ART_SUFFIX.sub("", stem))
            return next((k for k in map(rules.match_key, tries) if k in games or k in game_folders), None)
        hits = [matches(stem) for stem in self.stems]
        good = [hit for hit in hits if hit is not None]
        return {
            "folder": folder,
            "files": len(self.stems),
            "formats": self.formats,
            "typical_bytes": int(statistics.median(self.sizes)),
            "match_percent": round(100 * len(good) / len(hits)),
            "games_with_art_percent": round(100 * len(games.intersection(good)) / len(games)) if games else 0,
        }


class System:
    def __init__(self, name):
        self.name = name
        self.games = 0
        self.extensions = {}
        self.stems = set()
        self.folder_names = set()
        self.art = {}
        self.other = 0
        self.gamelist = None
        self.m3u = self.folder_per_game = self.loose = 0
        self.incomplete = False

    def facts(self):
        return {
            "name": self.name,
            "games": self.games,
            "extensions": dict(sorted(self.extensions.items())),
            "other_files": self.other,
            "art": [art.facts(folder, self.stems, self.folder_names) for folder, art in sorted(self.art.items())],
            "gamelist_bytes": self.gamelist,
            "discs": {"m3u": self.m3u, "folder_per_game": self.folder_per_game, "loose": self.loose},
            "incomplete": self.incomplete,
        }


class Reader:
    def __init__(self, root, tick):
        self.root = root
        self.tick = tick
        self.device = os.lstat(root).st_dev
        self.systems = {}
        self.shared_art = {}
        self.saves = {}
        self.files = self.folders = self.links = self.errors = 0
        self.largest = self.over_4gb = self.entries = 0
        self.skipped = {"keys": 0, "settings": 0, "saves": 0}
        self.mac = {}
        self.capped = False
        self.other = 0

    # -- the only two ways this program touches the card -----------------

    def list(self, path):
        """[(name, lstat)] of a folder; what cannot be read is counted."""
        found = []
        try:
            with os.scandir(path) as entries:
                for entry in entries:
                    self.entries += 1
                    if self.entries > MAX_ENTRIES:
                        self.capped = True
                        return found, False
                    if self.entries % 500 == 0:
                        self.tick()
                    try:
                        found.append((entry.name, entry.stat(follow_symlinks=False)))
                    except OSError:
                        self.errors += 1
        except OSError:
            self.errors += 1
            return found, False
        self.tick()
        return found, True

    def small_file(self, path):
        """The text of a file of the short list, or None."""
        try:
            handle = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        except OSError:
            return None
        try:
            info = os.fstat(handle)
            if not stat.S_ISREG(info.st_mode) or info.st_size >= SMALL_FILE or info.st_dev != self.device:
                return None
            return os.read(handle, SMALL_FILE).decode("utf-8", "replace")
        except OSError:
            self.errors += 1
            return None
        finally:
            os.close(handle)

    # -- sorting what a folder holds -------------------------------------

    def split(self, path):
        """Count the entries of a folder and return (folders, files, whole)."""
        entries, whole = self.list(path)
        self.largest = max(self.largest, len(entries))
        folders, files = [], []
        for name, info in entries:
            if stat.S_ISLNK(info.st_mode):
                self.links += 1
            elif info.st_dev != self.device:
                self.links += 1
            elif stat.S_ISDIR(info.st_mode):
                self.folders += 1
                folders.append(name)
            else:
                self.files += 1
                self.over_4gb += info.st_size > FOUR_GB
                files.append((name, info.st_size))
        return sorted(folders), sorted(files), whole

    def count(self, path):
        """Files below a folder whose names must not be kept."""
        total, pending = 0, [(path, 0)]
        while pending:
            here, depth = pending.pop()
            folders, files, _ = self.split(here)
            for name, _ in files:
                if rules.file_kind(name) == "mac":
                    self.private(name, "mac")
                else:
                    total += 1
            if depth < MAX_DEPTH:
                pending += [(os.path.join(here, name), depth + 1) for name in folders]
            elif folders:
                self.errors += 1
        return total

    def private(self, name, kind):
        if kind == "mac":
            self.mac["._ files"] = self.mac.get("._ files", 0) + name.startswith("._")
        elif kind in ("save", "key", "settings"):
            self.skipped[{"save": "saves", "key": "keys", "settings": "settings"}[kind]] += 1
        else:
            return False
        return True

    def add_saves(self, label, path, inside=None):
        key = (label, inside)
        self.saves[key] = self.saves.get(key, 0) + self.count(path)

    def private_folder(self, path, name, inside):
        """Handle the folders no name may leave from. True when it was one."""
        low = name.lower()
        if low in rules.MAC_FOLDERS:
            self.mac[low] = self.mac.get(low, 0) + 1
        elif low in rules.SAVE_FOLDERS:
            self.add_saves(name, os.path.join(path, name), inside)
        elif low in rules.BIOS_FOLDERS:
            self.bios = (self.bios or 0) + self.count(os.path.join(path, name))
        elif low == ".ssh" or low == "system-connections" or low.startswith("wifi"):
            self.skipped["keys"] += 1
        else:
            return False
        return True

    # -- the places it knows ----------------------------------------------

    def read_art(self, path, art):
        pending = [(path, 0)]
        while pending:
            here, depth = pending.pop()
            folders, files, _ = self.split(here)
            for name, size in files:
                kind = rules.file_kind(name)
                if not self.private(name, kind) and rules.extension(name) in rules.IMAGES:
                    art.add(name, size)
            if depth < MAX_DEPTH:
                pending += [(os.path.join(here, name), depth + 1) for name in folders]

    def read_system(self, path, name):
        system = self.systems.setdefault(name, System(name))
        before = self.errors
        pending = [(path, 0)]
        while pending:
            here, depth = pending.pop()
            folders, files, _ = self.split(here)
            kinds = [(file, size, rules.file_kind(file)) for file, size in files]
            has_cue = any(rules.extension(file) in ("cue", "gdi", "ccd", "toc") for file, _, _ in kinds)
            discs = 0
            for file, size, kind in kinds:
                if self.private(file, kind):
                    continue
                suffix = rules.extension(file)
                stem = file[: -len(suffix) - 1] if suffix else file
                if kind == "image":
                    system.art.setdefault("(junto a los juegos)", Art()).add(file, size)
                elif kind == "game":
                    system.stems.add(rules.match_key(stem))
                    if suffix == "m3u":
                        system.m3u += 1
                        continue
                    if suffix in ("bin", "img") and has_cue:
                        continue
                    system.games += 1
                    system.extensions[suffix] = system.extensions.get(suffix, 0) + 1
                    discs += suffix in rules.DISC
                elif file.lower() == "gamelist.xml" and depth == 0:
                    system.gamelist = size
                else:
                    system.other += 1
            if discs and depth == 0:
                system.loose += discs
            elif discs:
                system.folder_per_game += 1
            for folder in folders:
                if self.private_folder(here, folder, "games"):
                    continue
                below = os.path.join(here, folder)
                if folder.lower() in rules.ART_FOLDERS:
                    self.read_art(below, system.art.setdefault(folder, Art()))
                elif depth < MAX_DEPTH:
                    system.folder_names.add(rules.match_key(folder))
                    pending.append((below, depth + 1))
                else:
                    self.errors += 1
        system.art = {folder: art for folder, art in system.art.items() if art.stems}
        system.incomplete = system.incomplete or self.errors > before

    def read_games_folder(self, path):
        folders, files, _ = self.split(path)
        loose = 0
        for name, _ in files:
            if not self.private(name, rules.file_kind(name)):
                loose += rules.file_kind(name) == "game"
        self.other += sum(name.lower() in rules.PERSONAL_FOLDERS for name in folders)
        systems = [name for name in folders if name.lower() not in rules.PERSONAL_FOLDERS and
                   not self.private_folder(path, name, "games")]
        for name in systems:
            self.read_system(os.path.join(path, name), name)
        self.loose_games = loose
        small = {}
        if any(name == "systems.txt" for name, _ in files):
            text = self.small_file(os.path.join(path, "systems.txt"))
            if text is not None:
                listed = [line.split(":")[0].strip() for line in text.splitlines() if ":" in line]
                known = sorted({name for name in listed if name.lower() in rules.SYSTEMS})
                small["systems.txt"] = {"known": known, "unknown": len(set(listed)) - len(known)}
        infos = []
        for name in systems[:3]:
            text = self.small_file(os.path.join(path, name, "systeminfo.txt"))
            if text is None:
                continue
            lines = [line.strip() for line in text.splitlines()]
            at = next((i for i, line in enumerate(lines) if line.lower().startswith("system name")), None)
            said = lines[at + 1] if at is not None and at + 1 < len(lines) else ""
            infos.append(said if said.lower() in rules.SYSTEMS else "?")
        if infos:
            small["systeminfo.txt"] = infos
        self.small.update(small)

    def art_by_type(self, path, where):
        """<path>/<system>/<type>/...: added up by type, without system names."""
        for system in self.split(path)[0]:
            for kind in self.split(os.path.join(path, system))[0]:
                if kind.lower() in rules.ART_FOLDERS:
                    self.read_art(os.path.join(path, system, kind),
                                  self.shared_art.setdefault((where, kind.lower()), Art()))

    def read_es_de(self, path):
        folders = {name.lower(): name for name in self.split(path)[0]}
        facts = {"downloaded_media": "downloaded_media" in folders, "gamelists": None}
        if "gamelists" in folders:
            lists = os.path.join(path, folders["gamelists"])
            facts["gamelists"] = sum(
                any(name.lower() == "gamelist.xml" for name, _ in self.split(os.path.join(lists, system))[1])
                for system in self.split(lists)[0])
        if "downloaded_media" in folders:
            self.art_by_type(os.path.join(path, folders["downloaded_media"]), "ES-DE/downloaded_media")
        return facts

    def read_known_program(self, path, label):
        """MUOS and RetroArch: saves and BIOS counted, art where it has some."""
        for name in self.split(path)[0]:
            low = name.lower()
            below = os.path.join(path, name)
            if low in rules.SAVE_FOLDERS:
                self.add_saves(label + "/" + name, below)
            elif low in rules.BIOS_FOLDERS:
                self.bios = (self.bios or 0) + self.count(below)
            elif low == "info" and label == "MUOS":
                for child in self.split(below)[0]:
                    if child.lower() == "catalogue":
                        self.art_by_type(os.path.join(below, child), "MUOS/info/catalogue")
            elif low == "thumbnails" and label == "RetroArch":
                self.art_by_type(below, "RetroArch/thumbnails")

    # -- the volume ---------------------------------------------------------

    def read(self):
        self.bios = None
        self.small = {}
        self.loose_games = 0
        games_folder = android = es_de = board = None
        folders, files, root_read = self.split(self.root)
        signs = {name.lower() for name, _ in files if name.lower() == "bootlogo.bmp"}
        signs |= {name.lower() for name in folders if name.lower() in
                  ("muos", "android", "roms", "anbernic", "es-de", "retroarch", "boot")}
        has_board = any(name.lower() in ("knulli-boot.conf", "knulli.board") for name, _ in files)
        for name, _ in files:
            self.private(name, rules.file_kind(name))
        has_games = any(name.lower() in rules.GAMES_FOLDERS for name in folders)
        for name in folders:
            low, path = name.lower(), os.path.join(self.root, name)
            if low in rules.PERSONAL_FOLDERS:
                self.other += 1
                continue
            if self.private_folder(self.root, name, None):
                continue
            if low in rules.GAMES_FOLDERS:
                games_folder = name
                self.read_games_folder(path)
            elif low == "android":
                inside = {child.lower() for child in self.split(path)[0]}
                android = {"data": "data" in inside, "obb": "obb" in inside}
            elif low == "es-de":
                es_de = self.read_es_de(path)
            elif low in ("muos", "retroarch"):
                self.read_known_program(path, "MUOS" if low == "muos" else "RetroArch")
            elif low == "boot":
                inside = {child.lower() for child, _ in self.split(path)[1]}
                has_board = has_board or bool(inside & {"knulli.board", "knulli-boot.conf"})
                text = self.small_file(os.path.join(path, "knulli.board")) if "knulli.board" in inside else None
                word = (text or "").strip()
                if word and len(word) <= 40 and word.isascii() and word.replace("-", "").replace("_", "").isalnum():
                    board = word
            elif low == "anbernic":
                pass
            elif not has_games and low in rules.SYSTEMS:
                games_folder = "/"
                self.read_system(path, name)
            else:
                self.other += 1
        if board:
            self.small["knulli.board"] = board
        every_game = set().union(*(system.stems for system in self.systems.values())) if self.systems else set()
        shared = []
        for (where, kind), art in sorted(self.shared_art.items()):
            if art.stems:
                shared.append(dict(art.facts(kind, every_game), where=where))
        return {
            "root_read": root_read,
            "complete": self.errors == 0 and not self.capped,
            "errors": self.errors,
            "too_many": self.capped,
            "signs": sorted(signs),
            "has_board": has_board,
            "games_folder": games_folder,
            "loose_games": self.loose_games,
            "systems": [system.facts() for system in self.systems.values()],
            "shared_art": shared,
            "saves": [dict({"folder": label, "files": files}, **({"inside": inside} if inside else {}))
                      for (label, inside), files in sorted(self.saves.items(), key=lambda s: (s[0][1] or "", s[0][0]))],
            "bios_files": self.bios,
            "android": android,
            "es_de": es_de,
            "retroarch": "retroarch" in signs,
            "small_files": self.small,
            "other_folders": self.other,
            "not_named": self.skipped,
            "mac_leftovers": {name: count for name, count in self.mac.items() if count},
            "links": self.links,
            "files": self.files,
            "folders": self.folders,
            "largest_folder": self.largest,
            "over_4gb": self.over_4gb,
        }


def read_volume(root, tick=lambda: None):
    return Reader(root, tick).read()
