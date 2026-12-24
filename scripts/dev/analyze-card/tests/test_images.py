"""The whole program against disk images. Needs macOS and swiftc.

A disk image is not a card in a reader: see README.md for what this leaves
unproven. Every image is hashed before and after.
"""

import fcntl
import json
import os
import pty
import select
import signal
import subprocess
import sys
import termios
import time
import unittest

from cardcheck.session import TRIAL_PASSED
from tests.lab import HERE, Lab, Program, break_folders, digest, patch, quiet

UUID = r"[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-"
BOOT = 2048 * 512  # where the first partition starts


def write(root, path, size=1):
    full = os.path.join(root, path)
    os.makedirs(os.path.dirname(full), exist_ok=True)
    with open(full, "wb") as file:
        file.truncate(size)


def games(root):
    write(root, "Roms/GBA/One.gba")
    write(root, "Roms/GBA/Imgs/One.png", 2000)
    write(root, "Roms/Mis juegos/Two.zip")
    write(root, "saves/Ana.srm")


class Images(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.lab = Lab()

    @classmethod
    def tearDownClass(cls):
        cls.lab.close()

    def setUp(self):
        self.programs = []

    def tearDown(self):
        for program in self.programs:
            if program.process.poll() is None:
                program.process.kill()
                program.process.communicate()
            program.process.stdin.close()
            program.process.stdout.close()
        for disk in list(self.lab.attached):
            self.lab.detach(disk)
        self.assertEqual(self.lab.attached, {})

    def program(self, *faults, **more):
        program = Program(self.lab, *faults, **more)
        self.programs.append(program)
        return program

    def assertClean(self, program, disk=None, ejected=True):
        """Nothing left behind: no blocker, no mount, no temporary folder."""
        self.assertFalse(program.blocker_alive(), program.text)
        mounts = quiet("/sbin/mount").stdout.decode("utf-8", "replace")
        self.assertNotIn(self.lab.root, mounts)
        left = [name for name in os.listdir(program.temp) if name.startswith("coverly-tarjeta-")]
        self.assertEqual(left, [], program.text)
        if disk:
            self.assertEqual(self.lab.is_attached(disk), not ejected, program.text)

    def to_end(self, program, names="1"):
        program.until("Saca la tarjeta del lector")
        program.type("")
        if names:
            program.until("¿Qué hago con ellos?")
            program.type(names)
        program.answer("¿Quieres analizar otra tarjeta?", "n")
        return program.finish()

    # -- cards that can be read --------------------------------------------------

    def test_clean_card(self):
        image = self.lab.card([("primary", 64, "ms", "exfat", "JUEGOSX"), ("boot-resource", 20, "ms", "16", "BOOTRES"),
                               ("env", 4, "odd", None, ""), ("rootfs", 8, "linux", None, "")],
                              {1: games, 2: lambda root: write(root, "bootlogo.bmp")})
        patch(image, (2048 + (64 + 20 + 4) * 2048) * 512 + 1080, b"\x53\xef")  # ext4 magic
        before = digest(image)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        self.assertEqual(self.to_end(program), 0, program.text)
        self.assertClean(program, disk)
        self.assertEqual(digest(image), before)
        self.assertIn("Comprobado: 0 bytes escritos", program.flat())
        self.assertIn("YA PUEDES SACAR LA TARJETA", program.flat())
        self.assertIn(TRIAL_PASSED, program.flat())
        data, text = program.result()
        self.assertTrue(data["checks"]["valid"])
        self.assertTrue(data["trial_passed"])
        self.assertTrue(data["checks"]["blocker_alive"])
        self.assertEqual(data["checks"]["bytes_changed"], 0)
        self.assertEqual([(p["name"], p["status"]) for p in data["partitions"]],
                         [("primary", "read"), ("boot-resource", "read"), ("env", "not-readable"), ("rootfs", "not-readable")])
        self.assertEqual([p["filesystem"] for p in data["partitions"]], ["exfat", "msdos", None, None])
        self.assertEqual(data["volumes"][0]["systems"][0]["games"], 1)
        self.assertEqual(data["disk"]["scheme"], "GPT")
        for private in ("Mis juegos", "Ana", "One", "Two", "JUEGOSX", self.lab.root):
            self.assertNotIn(private, json.dumps(data) + text)
        self.assertNotRegex(json.dumps(data) + text, UUID)
        self.assertIn("nombre oculto", text)
        folder = os.path.join(program.results, os.listdir(program.results)[0])
        self.assertEqual(os.stat(folder).st_mode & 0o777, 0o700)

    def test_two_cards_in_one_session_share_ids(self):
        image = self.lab.one_volume("BATOCERA", games)
        twin = self.lab.path("twin.img")
        with open(image, "rb") as one, open(twin, "wb") as two:
            two.write(one.read())
        program = self.program()
        program.to_insert()
        self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        program.answer("Saca la tarjeta del lector", "")
        program.answer("¿Qué hago con ellos?", "2")
        program.answer("¿Quieres analizar otra tarjeta?", "s")
        program.to_insert()
        self.lab.attach(twin)
        program.to_confirm()
        program.type("s")
        self.assertEqual(self.to_end(program, "2"), 0, program.text)
        self.assertClean(program)
        shared = set()
        for folder in os.listdir(program.results):
            with open(os.path.join(program.results, folder, "datos.json")) as file:
                data = json.load(file)
                shared.add(data.get("shares_ids"))
                self.assertIn("Mis juegos", [s["name"] for s in data["volumes"][0]["systems"]])
        self.assertEqual(shared, {None, "sí (disco y volumen)"})

    def test_strange_names_and_links(self):
        def fill(root):
            for name in ("a b.gba", "Pokémon ñ.gba", "new\nline.gba", "-rf.gba", "\x1b[2Jx.gba"):
                write(root, "Roms/GBA/" + name)
            write(root, "Roms/-rf\n\x1b[31m| x/A.zip")
            os.symlink("/etc", os.path.join(root, "Roms/GBA/out"))
            os.symlink("/", os.path.join(root, "Roms/NES"))
        image = self.lab.one_volume("CAFÉ -X", fill)
        before = digest(image)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        self.assertEqual(self.to_end(program, "2"), 0, program.text)
        self.assertClean(program, disk)
        self.assertEqual(digest(image), before)
        self.assertNotIn("\x1b", program.text)
        data, text = program.result()
        self.assertNotIn("\x1b", text)
        volume = data["volumes"][0]
        self.assertEqual({s["name"]: s["games"] for s in volume["systems"]}, {"GBA": 5, "-rf\n\x1b[31m| x": 1})
        self.assertEqual(volume["links"], 2)

    def test_twelve_thousand_files(self):
        def fill(root):
            os.makedirs(os.path.join(root, "Roms/GBA"))
            for number in range(12_000):
                os.close(os.open(os.path.join(root, "Roms/GBA/Game %05d.gba" % number), os.O_CREAT | os.O_WRONLY))
        image = self.lab.one_volume("ROMS", fill, mib=256)
        before = digest(image)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        self.assertEqual(self.to_end(program, None), 0, program.text)
        self.assertClean(program, disk)
        self.assertEqual(digest(image), before)
        self.assertEqual(program.result()[0]["volumes"][0]["systems"][0]["games"], 12_000)

    # -- cards that are only described ------------------------------------------------

    def test_unlocked_card_is_not_opened(self):
        image = self.lab.one_volume("ROMS", games)
        before = digest(image)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image, locked=False)
        program.to_confirm()
        program.type("s")
        program.until("La tarjeta NO está protegida")
        self.assertEqual(self.to_end(program, None), 0, program.text)
        self.assertClean(program, disk)
        self.assertEqual(digest(image), before)
        data, text = program.result()
        self.assertIn("Solo tiene la lista de particiones", text)
        self.assertTrialFailed(program, "La pestaña LOCK no protegió")
        self.assertEqual((data["volumes"], data["partitions"][0]["status"]), ([], "not-locked"))

    def test_dirty_card(self):
        for system, where, raw in (("exfat", BOOT + 106, b"\x02\0"), ("16", 3, b"\x7f"), ("32", 7, b"\x07")):
            with self.subTest(system):
                image = self.lab.one_volume("ROMS", games, system=system)
                if system == "exfat":
                    patch(image, where, raw)
                else:
                    with open(image, "rb") as file:
                        file.seek(BOOT)
                        reserved = int.from_bytes(file.read(16)[14:16], "little")
                    patch(image, BOOT + reserved * 512 + where, raw)  # FAT[1] without the clean bit
                before = digest(image)
                program = self.program()
                program.to_insert()
                disk = self.lab.attach(image)
                program.to_confirm()
                program.type("s")
                self.assertEqual(self.to_end(program, "1"), 0, program.text)
                self.assertClean(program, disk)
                self.assertEqual(digest(image), before)
                self.assertEqual(program.result()[0]["partitions"][0]["status"], "read")
                self.assertIn("¿Se cerró bien la última vez que se usó?: no se sabe", program.result()[1])

    def test_dirty_card_that_refuses_to_mount(self):
        # On a device that could be written macOS refuses; it is not repaired.
        image = self.lab.one_volume("ROMS", games)
        patch(image, BOOT + 106, b"\x02\0")
        before = digest(image)
        program = self.program("pretend-locked")
        program.to_insert()
        disk = self.lab.attach(image, locked=False)
        program.to_confirm()
        program.type("s")
        program.until("No se deja abrir")
        self.assertEqual(self.to_end(program, None), 0, program.text)
        self.assertClean(program, disk)
        self.assertEqual(digest(image), before)
        self.assertEqual(program.result()[0]["partitions"][0]["status"], "unmountable")
        self.assertIn("probablemente no", program.result()[1])
        self.assertTrialFailed(program, "no se probó nada")

    def test_only_linux_and_unknown(self):
        image = self.lab.card([("rootfs", 8, "linux", None, ""), ("mine", 8, "odd", None, "")])
        before = digest(image)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        program.until("El Mac no puede leer ninguna partición")
        self.assertEqual(self.to_end(program), 0, program.text)
        self.assertClean(program, disk)
        self.assertEqual(digest(image), before)
        self.assertTrialFailed(program, "no se probó nada")

    def test_a_console_card(self):
        # It asks for the sentence of a trial that proved something, and hides
        # the serial number that Android shows in the path of a card.
        def fill(root):
            write(root, "Music/Ana/song.mp3")
            write(root, "GBA/A.gba")
        image = self.lab.one_volume("ROMS", fill)
        before = digest(image)
        program = self.program()
        program.to_insert_console("2", TRIAL_PASSED)
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        program.answer("Saca la tarjeta del lector", "")
        program.answer("cambiado alguna vez el sistema", "2")
        program.answer("¿Con qué programa", "ES-DE")
        program.until("no lo copies")
        program.answer("Escríbelo", "/storage/1A2B-3C4D/ROMs")
        program.answer("¿Quieres analizar otra tarjeta?", "n")
        self.assertEqual(program.finish(), 0, program.text)
        self.assertClean(program, disk)
        self.assertEqual(digest(image), before)
        self.assertNotIn(TRIAL_PASSED, program.flat()[program.flat().find("METE AHORA"):])
        data, text = program.result()
        self.assertNotIn("trial_passed", data)
        self.assertEqual([s["name"] for s in data["volumes"][0]["systems"]], ["GBA"])
        for private in ("1A2B", "3C4D", "Music", "Ana"):
            self.assertNotIn(private, json.dumps(data) + text)

    def assertTrialFailed(self, program, why):
        self.assertIn("LA PRUEBA NO HA SERVIDO", program.flat())
        self.assertIn(why, program.flat())
        self.assertNotIn(TRIAL_PASSED, program.flat())
        self.assertFalse(program.result()[0]["trial_passed"])

    # -- the counter of written bytes -------------------------------------------------

    def test_written_while_the_question_is_open(self):
        image = self.lab.one_volume("ROMS", games)
        before = digest(image)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image, locked=False)
        program.to_confirm()
        self.lab.scribble(disk)
        program.type("s")
        program.answer("Saca la tarjeta del lector", "")
        self.assertEqual(program.finish(), 1)
        self.assertClean(program, disk)
        self.assertNotEqual(digest(image), before)
        self.assertIn("SE HAN ESCRITO 4096 BYTES", program.flat())
        self.assertNotIn("0 bytes escritos", program.flat())
        checks = program.result()[0]["checks"]
        self.assertEqual((checks["valid"], checks["bytes_at_start"], checks["bytes_changed"]), (False, 0, 4096))
        self.assertTrialFailed(program, "contador de bytes escritos ha cambiado")

    def test_a_counter_that_was_not_zero_leaves_a_doubt(self):
        image = self.lab.one_volume("ROMS", games)
        program = self.program()
        program.to_insert()
        with program.frozen():  # written before the program can see it
            disk = self.lab.attach(image, locked=False)
            self.lab.scribble(disk)
        program.to_confirm()
        program.type("s")
        self.assertEqual(self.to_end(program, None), 0, program.text)
        self.assertClean(program, disk)
        self.assertNotIn("0 bytes escritos", program.flat())
        self.assertIn("Lo de antes no lo puedo demostrar", program.flat())
        data, text = program.result()
        self.assertEqual((data["checks"]["bytes_at_start"], data["checks"]["bytes_changed"]), (4096, 0))
        self.assertIn("con una duda", text)
        self.assertNotIn("No se escribió nada en la tarjeta (0 bytes)", text)
        self.assertFalse(data["trial_passed"])

    # -- what stops it --------------------------------------------------------------------

    def test_card_that_mounts_writable(self):
        image = self.lab.one_volume("ROMS", games)
        program = self.program("pretend-locked", "writable")
        program.to_insert()
        disk = self.lab.attach(image, locked=False)
        program.to_confirm()
        program.type("s")
        program.until("La tarjeta no está abierta solo para leer")
        program.answer("Saca la tarjeta del lector", "")
        self.assertEqual(program.finish(), 1)
        self.assertClean(program, disk)
        self.assertIn("SE HAN ESCRITO", program.flat())
        data, text = program.result()
        self.assertFalse(data["checks"]["valid"])
        self.assertGreater(data["checks"]["bytes_changed"], 0)
        self.assertEqual(data["volumes"], [])
        self.assertIn("NO ES VÁLIDO", text)

    def test_readonly_mount_of_an_unlocked_exfat_card_writes(self):
        # Why an unlocked card is never opened: macOS rewrites the boot
        # region when it unmounts, and the counter must catch it.
        image = self.lab.one_volume("ROMS", games)
        patch(image, BOOT + 112, b"\xff")
        before = digest(image)
        program = self.program("pretend-locked")
        program.to_insert()
        disk = self.lab.attach(image, locked=False)
        program.to_confirm()
        program.type("s")
        program.answer("Saca la tarjeta del lector", "")
        self.assertEqual(program.finish(), 1)
        self.assertClean(program, disk)
        self.assertNotEqual(digest(image), before)
        self.assertIn("SE HAN ESCRITO", program.flat())
        self.assertFalse(program.result()[0]["checks"]["valid"])

    def test_two_disks_at_once(self):
        images = [self.lab.one_volume("ONE"), self.lab.one_volume("TWO")]
        before = [digest(i) for i in images]
        program = self.program()
        program.to_insert()
        disks = [self.lab.attach(i) for i in images]
        program.until("Han aparecido 2 discos nuevos")
        self.assertEqual(program.finish_unopened(), 1)
        for disk in disks:
            self.assertClean(program, disk, ejected=False)
        self.assertEqual([digest(i) for i in images], before)
        self.assertIsNone(program.result())

    def test_a_second_disk_later(self):
        image, other = self.lab.one_volume("ONE"), self.lab.one_volume("TWO")
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        second = self.lab.attach(other)
        program.type("s")
        program.until("Ha aparecido otro disco")
        program.answer("Saca la tarjeta del lector", "")
        self.assertEqual(program.finish(), 1)
        self.assertClean(program, disk)
        self.assertTrue(self.lab.is_attached(second))

    def test_a_second_disk_later_and_an_unlocked_card(self):
        image, other = self.lab.one_volume("ONE"), self.lab.one_volume("TWO")
        before = digest(image), digest(other)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image, locked=False)
        program.to_confirm()
        second = self.lab.attach(other, locked=False)
        program.type("s")
        program.until("Ha aparecido otro disco")
        program.answer("Saca la tarjeta del lector", "")
        self.assertEqual(program.finish(), 1)
        self.assertClean(program, disk)
        self.assertTrue(self.lab.is_attached(second))
        self.assertEqual((digest(image), digest(other)), before)
        self.assertFalse(program.result()[0]["checks"]["valid"])

    def test_no_disk(self):
        program = self.program(wait=3)
        program.to_insert()
        program.until("No ha aparecido ninguna tarjeta")
        self.assertEqual(program.finish_unopened(), 1)
        self.assertClean(program)

    def test_a_disk_that_was_already_there(self):
        there = self.lab.attach(self.lab.one_volume("OLDONE"))
        program = self.program(wait=3)
        program.to_insert()
        program.until("No ha aparecido ninguna tarjeta")
        self.assertEqual(program.finish_unopened(), 1)
        self.assertClean(program, there, ejected=False)

    def test_a_starting_disk_leaves(self):
        there = self.lab.attach(self.lab.one_volume("OLDONE"))
        program = self.program()
        program.to_insert()
        self.lab.detach(there)
        # Its number is free now: the new one must not pass for the old one.
        disk = self.lab.attach(self.lab.one_volume("NEWONE"))
        program.until("Se ha desconectado un disco")
        self.assertEqual(program.finish_unopened(), 1)
        self.assertClean(program, disk, ejected=False)

    def test_names_of_his_disks(self):
        there = self.lab.attach(self.lab.one_volume("MIDISCO"))
        for volume in ("MIDISCO", "Disco Backup"):
            with self.subTest(volume):
                # FAT names end at 11 letters: only a Mac disk can have the second.
                image = self.lab.card([("d", 40, "hfs", "hfs", volume)]) if " " in volume else self.lab.one_volume(volume)
                program = self.program()
                program.to_insert()
                disk = self.lab.attach(image)
                program.until("se llama igual que uno de los tuyos")
                self.assertEqual(program.finish_unopened(), 1)
                self.assertClean(program, disk, ejected=False)
                self.lab.detach(disk)
        self.assertTrue(self.lab.is_attached(there))

    def test_an_efi_partition_is_not_a_name_of_his(self):
        self.lab.attach(self.lab.one_volume("EFI"))
        image = self.lab.one_volume("EFI", games)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        self.assertEqual(self.to_end(program), 0, program.text)
        self.assertClean(program, disk)

    def test_no_means_no(self):
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(self.lab.one_volume("ROMS"))
        program.to_confirm()
        program.type("n")
        program.until("No he tocado ese disco")
        self.assertEqual(program.finish_unopened(), 1)
        self.assertClean(program, disk, ejected=False)

    def test_a_mac_disk_is_refused(self):
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(self.lab.card([("data", 40, "apfs", None, "")]))
        program.until("formato de un disco de Mac")
        self.assertEqual(program.finish_unopened(), 1)
        self.assertClean(program, disk, ejected=False)

    def test_unplugged_in_the_middle(self):
        def fill(root):
            for number in range(300):
                write(root, "Roms/GBA/%d/Game.gba" % number)
        image = self.lab.one_volume("ROMS", fill, mib=256)
        before = digest(image)
        program = self.program("slow")
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        program.until("Mirando la partición 1")
        self.wait_mounted(program)
        time.sleep(0.5)
        for _ in range(10):
            self.lab.detach(disk, force=True)
            if not self.lab.is_attached(disk):
                break
        self.assertFalse(self.lab.is_attached(disk))
        self.assertEqual(program.finish_unopened(), 1)
        self.assertIn("se desconectó sin avisar", program.flat())
        self.assertNotIn("YA PUEDES SACAR", program.flat())
        self.assertClean(program, disk)
        self.assertEqual(digest(image), before)
        self.assertFalse(program.result()[0]["checks"]["valid"])

    def wait_mounted(self, program):
        for _ in range(200):
            if program.temp in quiet("/sbin/mount").stdout.decode("utf-8", "replace"):
                return
            time.sleep(0.02)
        self.fail("never mounted: " + program.text)

    def test_read_errors(self):
        image = self.lab.one_volume("ROMS", lambda root: [write(root, "Roms/GBA/%d/A.gba" % n) for n in range(400)])
        self.assertEqual(break_folders(image, {"5", "50", "350"}), 3)
        before = digest(image)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        program.until("Saca la tarjeta del lector")
        program.type("")
        program.until("analizar otra tarjeta")
        program.type("n")
        self.assertEqual(program.finish(), 0, program.text)
        self.assertClean(program, disk)
        self.assertEqual(digest(image), before)
        volume = program.result()[0]["volumes"][0]
        self.assertEqual((volume["complete"], volume["errors"]), (False, 3))
        self.assertEqual(volume["systems"][0]["games"], 397)
        self.assertIn("Lectura incompleta", program.result()[1])
        self.assertIn("La lista está incompleta", program.flat())

    def test_busy_card_is_not_forced(self):
        image = self.lab.one_volume("ROMS", lambda root: [write(root, "Roms/GBA/%d/A.gba" % n) for n in range(300)], mib=256)
        program = self.program("slow")
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        self.wait_mounted(program)
        point = next(os.path.join(base, "mnt", disk + "s1") for base in
                     (os.path.join(program.temp, n) for n in os.listdir(program.temp)) if os.path.isdir(os.path.join(base, "mnt")))
        holder = os.open(os.path.join(point, "Roms"), os.O_RDONLY)
        try:
            self.assertEqual(program.finish(), 1)
            self.assertIn("NO SAQUES LA TARJETA TODAVÍA", program.flat())
            self.assertNotIn("YA PUEDES SACAR", program.flat())
            self.assertFalse(program.blocker_alive())
            self.assertTrue(self.lab.is_attached(disk))
        finally:
            os.close(holder)
            quiet("/usr/sbin/diskutil", "unmount", disk + "s1")

    def test_an_open_card_is_never_called_unwritten(self):
        # On a device that can be written, macOS writes when it unmounts.
        image = self.lab.one_volume("ROMS", lambda root: [write(root, "Roms/GBA/%d/A.gba" % n) for n in range(300)], mib=256)
        program = self.program("slow", "pretend-locked")
        program.to_insert()
        disk = self.lab.attach(image, locked=False)
        program.to_confirm()
        program.type("s")
        self.wait_mounted(program)
        lines = quiet("/sbin/mount").stdout.decode().splitlines()
        point = next(line.split(" on ")[1].split(" (")[0] for line in lines if program.temp in line)
        holder = os.open(os.path.join(point, "Roms"), os.O_RDONLY)
        try:
            self.assertEqual(program.finish(), 1)
            self.assertIn("NO SAQUES LA TARJETA TODAVÍA", program.flat())
            self.assertIn("todavía no se puede comprobar", program.flat())
            self.assertNotIn("0 bytes escritos", program.flat())
            checks = program.result()[0]["checks"]
            self.assertEqual((checks["valid"], checks["bytes_changed"]), (False, None))
        finally:
            os.close(holder)
            quiet("/usr/sbin/diskutil", "unmount", disk + "s1")
        self.assertGreater(self.lab.describe(disk)["bytesWritten"], 0)

    def test_not_knowing_if_the_card_left_is_not_leaving(self):
        image = self.lab.one_volume("ROMS", games)
        before = digest(image)
        program = self.program("eject-fails-once")
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        program.until("Comprobado: 0 bytes")
        for base, _, files in os.walk(program.temp):
            if "mount_blocker" in files:
                os.chmod(os.path.join(base, "mount_blocker"), 0)
        self.assertEqual(program.finish(), 1)
        self.assertNotIn("YA PUEDES SACAR", program.flat())
        self.assertIn("NO SAQUES LA TARJETA TODAVÍA", program.flat())
        self.assertClean(program, disk, ejected=False)
        self.assertEqual(digest(image), before)
        self.assertFalse(program.result()[0]["checks"]["valid"])
        self.assertTrialFailed(program, "No he podido soltar la tarjeta")

    def test_no_compiler_no_analysis(self):
        program = self.program("no-compiler")
        program.until("Sin él no sigo")
        self.assertEqual(program.finish(), 1)
        self.assertNotIn("Paso 1", program.flat())
        self.assertClean(program)

    def test_eject_is_asked_again(self):
        image = self.lab.one_volume("ROMS", games)
        program = self.program("eject-fails-once")
        program.to_insert()
        disk = self.lab.attach(image)
        program.to_confirm()
        program.type("s")
        self.assertEqual(self.to_end(program), 0, program.text)
        self.assertClean(program, disk)

    # -- the blocker -------------------------------------------------------------------------

    def test_blocker_refuses_ordinary_mounts(self):
        image = self.lab.one_volume("ROMS")
        before = digest(image)
        point = self.lab.path("auto")
        os.makedirs(point, exist_ok=True)
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(image, locked=False)
        done = quiet("/usr/sbin/diskutil", "mount", "-mountPoint", point, disk + "s1")
        self.assertNotEqual(done.returncode, 0)
        # The mount macOS starts by itself when a disk arrives.
        other = self.lab.one_volume("AUTO")
        done = quiet("/usr/bin/hdiutil", "attach", "-imagekey", "diskimage-class=CRawDiskImage", "-mountpoint", point, other)
        self.assertNotEqual(done.returncode, 0)
        self.assertFalse(os.path.ismount(point))
        program.interrupt()
        self.assertEqual(program.finish(), 130)
        self.lab.detach(disk)
        self.assertEqual(digest(image), before)

    def test_blocker_dies(self):
        for moment in ("waiting", "confirm", "reading"):
            with self.subTest(moment):
                image = self.lab.one_volume("ROMS", lambda root: [write(root, "Roms/GBA/%d/A.gba" % n) for n in range(300)], mib=256)
                before = digest(image)
                program = self.program("slow")
                program.to_insert()
                disk = None
                if moment != "waiting":
                    disk = self.lab.attach(image)
                    program.to_confirm()
                if moment == "reading":
                    program.type("s")
                    self.wait_mounted(program)
                self.assertTrue(program.blocker_alive())
                os.kill(program.blocker_pid(), signal.SIGKILL)
                if moment == "confirm":
                    program.type("s")
                if disk:
                    program.until("se ha parado")
                    program.answer("Saca la tarjeta del lector", "")
                    self.assertEqual(program.finish(), 1)
                else:
                    program.until("NO metas la tarjeta")
                    self.assertEqual(program.finish_unopened(), 1)
                self.assertClean(program, disk)
                self.assertEqual(digest(image), before)

    def test_blocker_dies_and_the_card_is_not_opened(self):
        # Unlocked, or with nothing the Mac can read: nothing else asks it.
        for locked, parts in ((False, [("games", 64, "ms", "exfat", "ROMS")]), (True, [("rootfs", 8, "linux", None, "")])):
            with self.subTest(locked=locked):
                image = self.lab.card(parts)
                before = digest(image)
                program = self.program()
                program.to_insert()
                disk = self.lab.attach(image, locked=locked)
                program.to_confirm()
                os.kill(program.blocker_pid(), signal.SIGKILL)
                program.type("s")
                program.until("se ha parado")
                program.answer("Saca la tarjeta del lector", "")
                self.assertEqual(program.finish(), 1)
                self.assertClean(program, disk)
                self.assertEqual(digest(image), before)
                self.assertNotIn("0 bytes escritos", program.flat())
                checks = program.result()[0]["checks"]
                self.assertEqual((checks["valid"], checks["blocker_alive"]), (False, False))
                self.assertTrialFailed(program, "se ha parado")

    def test_blocker_dies_while_closing(self):
        for locked in (True, False):
            with self.subTest(locked=locked):
                image = self.lab.one_volume("ROMS", games)
                program = self.program()
                program.to_insert()
                disk = self.lab.attach(image, locked=locked)
                program.to_confirm()
                program.type("s")
                program.until("Cerrando la tarjeta")
                os.kill(program.blocker_pid(), signal.SIGKILL)
                program.until("EL RESULTADO NO VALE")
                program.answer("Saca la tarjeta del lector", "")
                self.assertEqual(program.finish(), 1)
                self.assertClean(program, disk)
                checks = program.result()[0]["checks"]
                self.assertEqual((checks["valid"], checks["blocker_alive"]), (False, False))
                self.assertTrialFailed(program, "se ha parado")

    def test_frozen_blocker_counts_as_dead(self):
        program = self.program()
        program.to_insert()
        os.kill(program.blocker_pid(), signal.SIGSTOP)
        program.until("NO metas la tarjeta")
        self.assertEqual(program.finish_unopened(), 1)
        self.assertClean(program)

    def test_blocker_ends_with_the_program(self):
        program = self.program()
        program.to_insert()
        program.process.kill()
        program.process.wait()
        for _ in range(50):
            if not program.blocker_alive():
                return
            time.sleep(0.1)
        self.fail("the blocker outlived the program")

    # -- Ctrl-C --------------------------------------------------------------------------------

    def test_ctrl_c_at_every_question(self):
        steps = [("Preparando el programa", None), ("Escribe el número", "4"), ("Escríbelo", "x"), ("Escribe s (sí)", "s"), ("METE AHORA", None),
                 ("Escribe s (sí)", "s"), ("Mirando la partición 1", None), ("Saca la tarjeta del lector", ""),
                 ("¿Qué hago con ellos?", "1"), ("¿Quieres analizar otra tarjeta?", None)]
        image = self.lab.one_volume("ROMS", games)
        before = digest(image)
        for stop in range(len(steps)):
            with self.subTest(steps[stop][0], step=stop):
                program = self.program()
                disk = None
                for number, (words, reply) in enumerate(steps):
                    program.until(words)
                    if number == stop:
                        break
                    if words == "METE AHORA":
                        disk = self.lab.attach(image)
                    elif reply is not None:
                        program.type(reply)
                program.interrupt()
                program.interrupt()  # impatient
                self.assertEqual(program.finish(), 130, program.text)
                # Not confirmed yet: it is not known to be the card.
                self.assertClean(program, disk, ejected=stop != 5)
                if stop in (6, 7):
                    self.assertIn("YA PUEDES SACAR", program.flat())
                self.assertIn("Cancelado", program.flat())
                self.assertEqual(digest(image), before)
                if disk:
                    self.lab.detach(disk)

    def test_ctrl_c_while_reading_and_closed_terminal(self):
        image = self.lab.one_volume("ROMS", lambda root: [write(root, "Roms/GBA/%d/A.gba" % n) for n in range(300)], mib=256)
        before = digest(image)
        for number in (signal.SIGINT, signal.SIGHUP, signal.SIGTERM, signal.SIGQUIT):
            with self.subTest(number):
                program = self.program("slow")
                program.to_insert()
                disk = self.lab.attach(image)
                program.to_confirm()
                program.type("s")
                self.wait_mounted(program)
                time.sleep(0.3)
                os.killpg(program.process.pid, number)
                self.assertEqual(program.finish(), 130)
                self.assertClean(program, disk)
                self.assertEqual(digest(image), before)

    def test_no_more_input(self):
        program = self.program()
        program.to_insert()
        disk = self.lab.attach(self.lab.one_volume("ROMS"))
        program.to_confirm()
        program.process.stdin.close()
        self.assertEqual(program.process.wait(30), 130)
        self.assertClean(program, disk, ejected=False)

    # -- images are for the tests only ------------------------------------------------------------

    def test_the_real_program_does_not_take_images(self):
        from cardcheck import disks as d
        real = d.PhysicalDisks()
        disk = self.lab.attach(self.lab.one_volume("ROMS"))
        described = self.lab.describe(disk)
        self.assertIsNotNone(real.why_not(described, {"BusProtocol": "Disk Image", "Internal": False}))
        self.assertIsNotNone(real.why_not(described, {"BusProtocol": "USB", "Internal": False}))
        self.assertIsNotNone(real.why_not({"image": False}, {"BusProtocol": "Apple Fabric", "Internal": True}))
        self.assertIsNone(real.why_not({"image": False}, {"BusProtocol": "Secure Digital", "Internal": True}))
        self.assertIsNone(real.why_not({"image": False}, {"BusProtocol": "USB", "Internal": False}))
        # The blocker he runs neither sees the image nor has the option.
        blocker = self.lab.path("real_blocker")
        quiet("/usr/bin/swiftc", os.path.join(os.path.dirname(HERE), "mount_blocker.swift"), "-o", blocker, check=True)
        with open(blocker, "rb") as file:
            self.assertNotIn(b"--lab", file.read())
        answer = json.loads(quiet(blocker, "describe", disk, "--lab", self.lab.root).stdout)
        self.assertEqual((answer["image"], answer["ours"]), (True, False))

    def test_the_test_mode_refuses_physical_disks(self):
        from tests.lab_run import ImagesInFolder
        images = ImagesInFolder(self.lab.root, "", [])
        self.assertIsNotNone(images.why_not({"image": False}, {"BusProtocol": "USB", "Internal": False}))
        self.assertIsNotNone(images.why_not({"image": True, "imagePath": "/elsewhere/a.img"}, {"BusProtocol": "Disk Image"}))
        self.assertIsNotNone(images.why_not({"image": True, "imagePath": self.lab.path("a.img")}, {"BusProtocol": "USB"}))
        with self.assertRaises(SystemExit):
            ImagesInFolder(os.path.dirname(HERE), "", [])

    def test_the_entry_takes_no_options(self):
        entry = os.path.join(os.path.dirname(os.path.dirname(HERE)), "analyze-card.sh")
        for arguments in (["--lab", self.lab.root], ["x"]):
            done = quiet(entry, *arguments)
            self.assertEqual(done.returncode, 1)
            self.assertIn("no admite opciones", done.stderr.decode())
        self.assertIn("Terminal", quiet(entry, stdin=subprocess.DEVNULL).stderr.decode())

    def in_terminal(self, words, then=b"", **variables):
        """Run the user's own command in a terminal, up to these words."""
        entry = os.path.join(os.path.dirname(os.path.dirname(HERE)), "analyze-card.sh")
        ours, its = pty.openpty()
        process = subprocess.Popen([entry], stdin=its, stdout=its, stderr=its, start_new_session=True,
                                   preexec_fn=lambda: fcntl.ioctl(0, termios.TIOCSCTTY, 0),
                                   env=dict(os.environ, **variables))
        os.close(its)
        text, limit = "", time.monotonic() + 90
        try:
            while time.monotonic() < limit:
                if select.select([ours], [], [], 0.2)[0]:
                    try:
                        piece = os.read(ours, 65536)
                    except OSError:
                        piece = b""
                    if not piece:
                        break
                    text += piece.decode("utf-8", "replace")
                    if words in " ".join(text.split()) and then:
                        os.write(ours, then)
                        then = b""
            return process.wait(10), " ".join(text.split())
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            os.close(ours)

    def test_the_entry_without_developer_tools(self):
        code, text = self.in_terminal("swiftc", DEVELOPER_DIR="/nonexistent")
        self.assertEqual(code, 1)
        self.assertIn("Faltan las herramientas de desarrollo", text)
        self.assertNotIn("Paso 1", text)

    def test_the_entry_starts_and_obeys_ctrl_c(self):
        # Only to its first question, before it looks at any disk.
        code, text = self.in_terminal("Escribe el número", b"\x03", TMPDIR=self.lab.root)
        self.assertEqual(code, 130, text)
        self.assertIn("Coverly-analisis-de-tarjetas", text)
        self.assertIn("Cancelado", text)
        self.assertEqual([n for n in os.listdir(self.lab.root) if n.startswith("coverly-tarjeta-")], [])


if __name__ == "__main__":
    sys.exit(unittest.main())
