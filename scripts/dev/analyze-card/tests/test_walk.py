"""The listing, on ordinary folders: never opens, follows or leaves."""

import builtins
import errno
import os
import tempfile
import time
import unittest
from unittest import mock

from cardcheck import walk


class Walk(unittest.TestCase):
    def setUp(self):
        self.box = tempfile.TemporaryDirectory()
        self.root = os.path.join(self.box.name, "card")
        os.mkdir(self.root)

    def tearDown(self):
        self.box.cleanup()

    def put(self, path, size=1):
        full = os.path.join(self.root, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "wb") as file:
            file.truncate(size)

    def read(self, **more):
        return walk.read_volume(self.root, **more)

    def system(self, facts, name):
        return next(s for s in facts["systems"] if s["name"] == name)

    def test_games_art_and_matches(self):
        for name in ("One.gba", "Two.gba", "Three.zip"):
            self.put("Roms/GBA/" + name)
        self.put("Roms/GBA/Imgs/One.png", 300)
        self.put("Roms/GBA/Imgs/Nobody.png", 500)
        self.put("Roms/GBA/gamelist.xml", 77)
        facts = self.read()
        gba = self.system(facts, "GBA")
        self.assertEqual(facts["games_folder"], "Roms")
        self.assertEqual((gba["games"], gba["extensions"]), (3, {"gba": 2, "zip": 1}))
        art = gba["art"][0]
        self.assertEqual((art["folder"], art["files"], art["match_percent"]), ("Imgs", 2, 50))
        self.assertEqual(gba["gamelist_bytes"], 77)

    def test_art_names_of_minui_and_batocera_match(self):
        self.put("Roms/GB/A.gb")
        self.put("Roms/GB/.res/A.gb.png")
        self.put("Roms/GB/images/A-image.png")
        arts = self.system(self.read(), "GB")["art"]
        self.assertEqual({a["folder"]: a["match_percent"] for a in arts}, {".res": 100, "images": 100})

    def test_private_folders_are_counted_without_names(self):
        self.put("saves/Ana.srm")
        self.put("saves/._Ana.srm")
        self.put("bios/scph.bin")
        self.put("bios/.DS_Store")
        self.put("DCIM/me.jpg")
        self.put("Divorcio/x.txt")
        self.put("Android/data/com.bank/secret")
        self.put("Roms/PS/saves/Ana.mcr")
        facts = self.read()
        self.assertEqual(facts["saves"], [{"folder": "saves", "files": 1}, {"folder": "saves", "files": 1, "inside": "games"}])
        self.assertEqual(facts["bios_files"], 1)
        self.assertEqual(facts["other_folders"], 2)
        self.assertEqual(facts["android"], {"data": True, "obb": False})
        for secret in ("Ana", "DCIM", "Divorcio", "bank", "scph"):
            self.assertNotIn(secret, repr(facts))

    def test_personal_folders_are_not_even_listed(self):
        self.put("DCIM/me.jpg")
        self.put("Android/data/x")
        self.put("Other/x")
        listed = []
        real = os.scandir
        with mock.patch("os.scandir", side_effect=lambda p: listed.append(str(p)) or real(p)):
            self.read()
        self.assertEqual([os.path.relpath(p, self.root) for p in listed], [".", "Android"])

    def test_opens_nothing_but_the_short_list(self):
        self.put("Roms/GBA/A.gba")
        self.put("Roms/GBA/Imgs/A.png")
        self.put("Roms/GBA/gamelist.xml")
        self.put("Roms/GBA/systeminfo.txt", 10)
        self.put("retroarch.cfg")
        opened = []
        real = os.open
        with mock.patch("os.open", side_effect=lambda p, *a, **k: opened.append(os.path.basename(p)) or real(p, *a, **k)), \
             mock.patch.object(builtins, "open", side_effect=AssertionError("open() used")):
            self.read()
        self.assertEqual(opened, ["systeminfo.txt"])

    def test_small_files_give_only_known_words(self):
        self.put("ROMs/gba/A.gba")
        with open(os.path.join(self.root, "ROMs/gba/systeminfo.txt"), "w") as file:
            file.write("System name:\ngba\n\nLaunch command:\n/home/ana/secret\n")
        with open(os.path.join(self.root, "ROMs/systems.txt"), "w") as file:
            file.write("gba: Nintendo Game Boy Advance\nana-privado: Ana\n")
        facts = self.read()
        self.assertEqual(facts["small_files"], {"systems.txt": {"known": ["gba"], "unknown": 1},
                                                "systeminfo.txt": ["gba"]})
        self.assertNotIn("ana", repr(facts).lower().replace("banana", ""))

    def test_a_big_or_linked_small_file_is_not_opened(self):
        self.put("ROMs/systems.txt", 64 * 1024)
        self.put("ROMs/gba/A.gba")
        os.symlink("/etc/hosts", os.path.join(self.root, "ROMs/gba/systeminfo.txt"))
        self.assertEqual(self.read()["small_files"], {})

    def test_links_are_counted_and_never_followed(self):
        outside = os.path.join(self.box.name, "outside")
        os.mkdir(outside)
        open(os.path.join(outside, "Secret.gba"), "w").close()
        self.put("Roms/GBA/A.gba")
        os.symlink(outside, os.path.join(self.root, "Roms/GBA/way out"))
        os.symlink(outside, os.path.join(self.root, "Roms/NES"))
        os.symlink("..", os.path.join(self.root, "Roms/GBA/loop"))
        facts = self.read()
        self.assertEqual(facts["links"], 3)
        self.assertEqual(self.system(facts, "GBA")["games"], 1)
        self.assertEqual([s["name"] for s in facts["systems"]], ["GBA"])

    def test_a_games_folder_that_is_a_link_is_not_read(self):
        outside = os.path.join(self.box.name, "outside")
        os.makedirs(os.path.join(outside, "GBA"))
        os.symlink(outside, os.path.join(self.root, "Roms"))
        self.assertIsNone(self.read()["games_folder"])

    def test_strange_names(self):
        for name in ("with space.gba", "canción ñ.gba", "new\nline.gba", "-rf.gba", "--help.gba", "$(id).gba", "\x1b[2J.gba"):
            self.put("Roms/-rf/" + name)
        system = self.system(self.read(), "-rf")
        self.assertEqual(system["games"], 7)

    def test_accents_match_in_both_forms(self):
        self.put("Roms/GBA/Pokémon.gba")
        self.put("Roms/GBA/Imgs/Poke\u0301mon.png")
        self.assertEqual(self.system(self.read(), "GBA")["art"][0]["match_percent"], 100)

    def test_twelve_thousand_files(self):
        folder = os.path.join(self.root, "Roms/GBA")
        os.makedirs(folder)
        for i in range(12_000):
            os.close(os.open(os.path.join(folder, "Game %05d.gba" % i), os.O_CREAT | os.O_WRONLY))
        start = time.monotonic()
        facts = self.read()
        self.assertEqual(self.system(facts, "GBA")["games"], 12_000)
        self.assertEqual(facts["largest_folder"], 12_000)
        self.assertLess(time.monotonic() - start, 10)

    def test_read_errors_make_it_incomplete_not_empty(self):
        self.put("Roms/GBA/A.gba")
        self.put("Roms/NES/B.nes")
        os.chmod(os.path.join(self.root, "Roms/NES"), 0)
        try:
            facts = self.read()
        finally:
            os.chmod(os.path.join(self.root, "Roms/NES"), 0o700)
        self.assertEqual(facts["errors"], 1)
        self.assertFalse(facts["complete"])
        self.assertTrue(self.system(facts, "NES")["incomplete"])

    def test_an_error_halfway_through_a_folder(self):
        for i in range(5):
            self.put("Roms/GBA/%d.gba" % i)
        real = os.scandir

        class Broken:
            def __init__(self, path):
                self.inner = real(path)
            def __enter__(self):
                return self
            def __exit__(self, *_):
                self.inner.close()
            def __iter__(self):
                yield next(self.inner)
                raise OSError(errno.EIO, "read")

        with mock.patch("os.scandir", side_effect=lambda p: Broken(p) if str(p).endswith("GBA") else real(p)):
            facts = self.read()
        self.assertFalse(facts["complete"])
        self.assertEqual(self.system(facts, "GBA")["games"], 1)

    def test_counts_for_the_strategy(self):
        self.put("Roms/PS2/Big.iso", 4 * 1024**3 + 1)
        self.put("Roms/PS2/._Big.iso")
        self.put(".fseventsd/x")
        facts = self.read()
        self.assertEqual(facts["over_4gb"], 1)
        self.assertEqual(facts["mac_leftovers"], {"._ files": 1, ".fseventsd": 1})
        self.assertEqual(self.system(facts, "PS2")["games"], 1)

    def test_discs(self):
        self.put("Roms/PS/A/A.cue")
        self.put("Roms/PS/A/A (Track 1).bin")
        self.put("Roms/PS/A/A (Track 2).bin")
        self.put("Roms/PS/B (Disc 1).chd")
        self.put("Roms/PS/B (Disc 2).chd")
        self.put("Roms/PS/B.m3u")
        ps = self.system(self.read(), "PS")
        self.assertEqual(ps["games"], 3)
        self.assertEqual(ps["discs"], {"m3u": 1, "folder_per_game": 1, "loose": 2})

    def test_es_de_and_muos_art(self):
        self.put("ROMs/gba/A.gba")
        self.put("ES-DE/downloaded_media/gba/covers/A.png")
        self.put("ES-DE/downloaded_media/gba/covers/Z.png")
        self.put("ES-DE/gamelists/gba/gamelist.xml", 9)
        self.put("MUOS/info/catalogue/Nintendo Game Boy Advance/box/A.png")
        self.put("MUOS/save/x.srm")
        facts = self.read()
        self.assertEqual(facts["es_de"]["downloaded_media"], True)
        self.assertEqual(facts["es_de"]["gamelists"], 1)
        arts = {(a["where"], a["folder"]): a["match_percent"] for a in facts["shared_art"]}
        self.assertEqual(arts, {("ES-DE/downloaded_media", "covers"): 50, ("MUOS/info/catalogue", "box"): 100})
        self.assertEqual(facts["saves"], [{"folder": "MUOS/save", "files": 1}])

    def test_systems_at_the_root(self):
        self.put("GBA/A.gba")
        self.put("Mis cosas/x")
        facts = self.read()
        self.assertEqual(facts["games_folder"], "/")
        self.assertEqual([s["name"] for s in facts["systems"]], ["GBA"])
        self.assertEqual(facts["other_folders"], 1)

    def test_personal_folders_are_not_systems(self):
        # "music" and "desktop" are also names of systems.
        self.put("Music/Ana/song.mp3")
        self.put("Music/Ana/cover.jpg")
        self.put("desktop/letter.zip")
        self.put("GAMES/x")
        self.put("GBA/A.gba")
        facts = self.read()
        self.assertEqual([s["name"] for s in facts["systems"]], ["GBA"])
        self.assertEqual((facts["files"], facts["other_folders"]), (1, 3))
        self.assertNotIn("music", repr(facts).lower())

    def test_only_personal_folders_is_not_a_games_folder(self):
        self.put("Music/a.mp3")
        self.put("DCIM/me.jpg")
        self.put("Android/data/x")
        facts = self.read()
        self.assertEqual((facts["games_folder"], facts["systems"], facts["files"]), (None, [], 0))

    def test_personal_folders_among_the_games_are_not_opened(self):
        self.put("Roms/GBA/A.gba")
        self.put("Roms/Music/Ana.mp3")
        self.put("Roms/DCIM/me.jpg")
        facts = self.read()
        self.assertEqual([s["name"] for s in facts["systems"]], ["GBA"])
        self.assertEqual((facts["files"], facts["other_folders"]), (1, 2))

    def test_the_tick_can_stop_it(self):
        self.put("Roms/GBA/A.gba")
        class Out(Exception):
            pass
        def tick():
            raise Out
        with self.assertRaises(Out):
            self.read(tick=tick)


if __name__ == "__main__":
    unittest.main()
