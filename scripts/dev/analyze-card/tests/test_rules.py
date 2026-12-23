"""Privacy and recognition rules, without any disk."""

import json
import tempfile
import unittest

from cardcheck import report, rules, walk


def part(number, name="", fs=None, volume="", size=50_000_000, type="t", **more):
    return dict(number=number, name=name, type=type, size=size, filesystem=fs, volume=volume, **more)


with tempfile.TemporaryDirectory() as folder:
    EMPTY = walk.read_volume(folder)


def signs(**roots):
    return {"root": set(roots.get("root", ())), "has_board": roots.get("board", False)}


class FileKinds(unittest.TestCase):
    def test_saves_keys_and_settings_are_only_counted(self):
        for name in ("a.srm", "a.SAV", "a.state", "a.state1", "a.state.auto", "b.mcr", "b.mcd", "b.ps2"):
            self.assertEqual(rules.file_kind(name), "save", name)
        for name in ("prod.keys", "prod.keys.bak", "title.keys", "x.rap", "x.RIF", "x.tik", "x.cert", "x.pem"):
            self.assertEqual(rules.file_kind(name), "key", name)
        for name in ("retroarch.cfg", "es_settings.xml", "batocera.conf", "x.ini", "wpa_supplicant.conf",
                     "home.nmconnection", "wifi-home.txt"):
            self.assertEqual(rules.file_kind(name), "settings", name)

    def test_games_art_and_pico8(self):
        self.assertEqual(rules.file_kind("Game.GBA"), "game")
        self.assertEqual(rules.file_kind("cart.p8.png"), "game")
        self.assertEqual(rules.file_kind("cover.PNG"), "image")
        self.assertEqual(rules.file_kind("._Game.gba"), "mac")
        self.assertEqual(rules.file_kind("notes about me.txt"), "other")

    def test_shown_names_cannot_drive_the_terminal(self):
        shown = rules.printable("a\nb\x1b[31m\u202e|`c\udcff")
        for bad in ("\n", "\x1b", "\u202e", "\udcff"):
            self.assertNotIn(bad, shown)
        shown.encode("utf-8")


class Recognise(unittest.TestCase):
    def one(self, parts, roots):
        found, _ = rules.recognise(parts, roots)
        return found

    def test_each_system(self):
        self.assertEqual(self.one([part(3, volume="BATOCERA", fs="msdos")], {3: signs(root=["boot"], board=True)}), "knulli")
        self.assertEqual(self.one([part(1, "spare"), part(6, "roms", "exfat")], {}), "muos")
        self.assertEqual(self.one([part(1, volume="ROCKNIX", fs="msdos"), part(2, "STORAGE")], {}), "rocknix")
        self.assertEqual(self.one([part(1, "uboot"), part(2, "bootfs", "msdos"), part(3, "rootfs", type="Linux Filesystem")], {}), "plorpos")
        self.assertEqual(self.one([part(1, fs="msdos", size=30_000_000_000), part(2, "boot-resource", "msdos")],
                                  {1: signs(root=["roms", "anbernic"]), 2: signs(root=["bootlogo.bmp"])}), "anbernic")
        self.assertEqual(self.one([part(i, n) for i, n in enumerate(
            ("special", "boot-resource", "env", "boot", "rootfs", "UDISK", "primary"), 1)], {}), "baseos")
        self.assertEqual(self.one([part(1, fs="exfat")], {1: signs(root=["android", "roms"])}), "android-games")
        self.assertEqual(self.one([part(1, fs="exfat")], {1: signs(root=["roms"])}), "games")
        self.assertEqual(self.one([part(1, "android_meta", size=16_000_000), part(2, "android_expand", size=60_000_000_000)], {}), "android-internal")

    def test_none_or_two_is_not_sure(self):
        self.assertEqual(self.one([part(1, fs="exfat")], {1: signs()}), "unsure")
        found, matches = rules.recognise([part(1, fs="exfat")], {1: signs(root=["android", "muos"])})
        self.assertEqual(found, "unsure")
        self.assertEqual(sorted(matches), ["android-games", "muos"])


class Report(unittest.TestCase):
    CARD = {
        "asked": {"console": "RG SP", "slot": "1"},
        "disk": {"size": 1000, "removable": True, "scheme": "GPT"},
        "partitions": [part(1, "mi particion", "exfat", "TARJETA DE ANA", status="read")],
        "volumes": [dict(EMPTY, partition=1, games_folder="Roms",
                         systems=[{"name": "GBA", "games": 2}, {"name": "Fotos\nde Ana", "games": 0}])],
        "checks": {},
    }

    def test_unknown_names_do_not_leave_unless_approved(self):
        unknown = report.unknown_names(self.CARD)
        self.assertEqual(unknown, ["mi particion", "TARJETA DE ANA", "Fotos\nde Ana"])
        clean = json.dumps(report.build(self.CARD, approved=set()), ensure_ascii=False)
        for name in ("mi particion", "ANA", "Ana"):
            self.assertNotIn(name, clean)
        self.assertIn("GBA", clean)
        self.assertIn("TARJETA DE ANA", json.dumps(report.build(self.CARD, approved={"TARJETA DE ANA"})))

    def test_an_id_in_the_result_stops_the_saving(self):
        bad = {"x": ["id 4997B4D8-3738-3CF9-86E5-C6AED5367FDA"]}
        with self.assertRaises(report.PrivateData):
            report.check_private(bad, [])
        with self.assertRaises(report.PrivateData):
            report.check_private({"x": "tail secret-name"}, ["secret-name"])

    def test_markdown_survives_hostile_names(self):
        text = report.markdown(report.build(self.CARD, approved={"Fotos\nde Ana"}))
        self.assertNotIn("Fotos\nde", text)
        self.assertIn("NO", text)


if __name__ == "__main__":
    unittest.main()
