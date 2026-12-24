"""Privacy and recognition rules, without any disk."""

import json
import tempfile
import unittest

from cardcheck import disks, report, rules, session, walk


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

    def test_the_serial_number_of_a_card_is_hidden_in_what_he_types(self):
        for typed in ("/storage/1A2B-3C4D/ROMs", "/storage/1a2b-3c4d", "1A2B3C4D", "1A2B\u20113C4D",
                      "0123456789ABCDEF", "x 4997B4D8-3738-3CF9-86E5-C6AED5367FDA y"):
            for where in ("asked", "answers"):
                card = dict(self.CARD, **{where: {"q": typed}})
                result = report.build(card, approved=set())
                report.check_private(result, [])
                text = report.as_json(result) + report.markdown(result)
                self.assertIn("oculto", result[where]["q"])
                self.assertNotRegex(text.lower(), "1a2b|3c4d|0123456789|4997b4d8|c6aed5367fda")
        for typed in ("/storage/emulated/0/ROMs", "SanDisk 128 GB", "ES-DE", "RG35XX-2024", "sin respuesta"):
            self.assertEqual(rules.without_serials(typed), typed)

    def test_it_never_says_nothing_was_written_when_it_cannot_know(self):
        checks = {"valid": True, "locked": True, "bytes_changed": 0, "bytes_at_start": 4096, "blocker_alive": True}
        text = report.markdown(report.build(dict(self.CARD, checks=checks), set()))
        self.assertIn("con una duda", text)
        self.assertNotIn("No se escribió nada en la tarjeta (0 bytes)", text)
        text = report.markdown(report.build(dict(self.CARD, checks=dict(checks, bytes_at_start=0)), set()))
        self.assertIn("No se escribió nada en la tarjeta (0 bytes)", text)
        text = report.markdown(report.build(dict(self.CARD, checks={"valid": False, "bytes_changed": None}), set()))
        self.assertIn("Bytes escritos: no se pudo comprobar", text)

    def test_it_says_that_it_does_not_know_if_it_was_closed_properly(self):
        text = report.markdown(report.build(self.CARD, set()))
        self.assertIn("¿Se cerró bien la última vez que se usó?: no se sabe", text)
        text = report.markdown(report.build(dict(self.CARD, closed_properly="probably-not"), set()))
        self.assertIn("probablemente no", text)

    def test_markdown_survives_hostile_names(self):
        text = report.markdown(report.build(self.CARD, approved={"Fotos\nde Ana"}))
        self.assertNotIn("Fotos\nde", text)
        self.assertIn("NO", text)


class Identity(unittest.TestCase):
    """Not being able to ask about a disk is not the same as its absence."""

    def asked(self, out):
        found = disks.Disks(disks.PhysicalDisks(), None, "/nowhere")
        found.run = lambda *_, **__: out
        return found.is_here("disk99", "7")

    def test_only_an_explicit_answer_counts(self):
        for broken in (None, b"", b"{", b"[]", b"{}", b'{"present": true}', b'{"present": null}'):
            self.assertIsNone(self.asked(broken), broken)
        self.assertIs(self.asked(b'{"present": false}'), False)
        self.assertIs(self.asked(b'{"present": true, "id": "8"}'), False)
        self.assertIs(self.asked(b'{"present": true, "id": "7"}'), True)


class Trial(unittest.TestCase):
    """What the spare card must have proved."""

    def failure(self, problem=None, start=0, locked=True, volumes=({"root_read": True, "complete": True},)):
        card = session.Card.__new__(session.Card)
        card.checks, card.start_bytes, card.facts = {"locked": locked}, start, {"volumes": list(volumes)}
        return card.trial_failure(problem)

    def test_everything_is_needed(self):
        self.assertIsNone(self.failure())
        self.assertEqual(self.failure(problem="x"), "x")
        self.assertIn("LOCK", self.failure(locked=False))
        self.assertIn("contador", self.failure(start=1))
        self.assertIn("no se probó nada", self.failure(volumes=()))
        for broken in ({"root_read": False, "complete": False}, {"root_read": True, "complete": False}):
            self.assertIn("errores", self.failure(volumes=[broken]))


if __name__ == "__main__":
    unittest.main()
