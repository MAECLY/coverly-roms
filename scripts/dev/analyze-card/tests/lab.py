"""Disk images to stand in for cards, and the program run against them.

Everything lives in one folder, given in COVERLY_CARD_LAB or made in the
temporary folder. Nothing outside it is mounted, unmounted or ejected: a disk
is only touched after the I/O registry says its image file is in that folder.
"""

import hashlib
import json
import os
import plistlib
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
import uuid
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
SWIFT = os.path.join(os.path.dirname(HERE), "mount_blocker.swift")
MARK = ".coverly-card-lab"
TYPES = {"ms": "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7", "linux": "0FC63DAF-8483-4772-8E79-3D69D8477DE4",
         "odd": "11111111-2222-4333-8444-555555555555", "apfs": "7C3457EF-0000-11AA-AA11-00306543ECAC",
         "hfs": "48465300-0000-11AA-AA11-00306543ECAC"}


def quiet(*command, **more):
    return subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **more)


def gpt(path, parts):
    """An image with a GPT: parts are (name, MiB, type)."""
    sectors = (sum(mib for _, mib, _ in parts) + 2) * 2048
    entries, at = b"", 2048
    for name, mib, kind in parts:
        entries += uuid.UUID(TYPES[kind]).bytes_le + uuid.uuid4().bytes_le
        entries += struct.pack("<QQQ", at, at + mib * 2048 - 1, 0) + name.encode("utf-16le").ljust(72, b"\0")
        at += mib * 2048
    entries = entries.ljust(128 * 128, b"\0")
    disk = uuid.uuid4().bytes_le

    def header(here, other, table):
        raw = struct.pack("<8sIIIIQQQQ16sQIII", b"EFI PART", 0x10000, 92, 0, 0, here, other, 34, sectors - 34,
                          disk, table, 128, 128, zlib.crc32(entries))
        return (raw[:16] + struct.pack("<I", zlib.crc32(raw)) + raw[20:]).ljust(512, b"\0")

    with open(path, "wb") as image:
        image.truncate(sectors * 512)
        image.seek(446)
        image.write(struct.pack("<B3sB3sII", 0, b"\0\2\0", 0xEE, b"\xff" * 3, 1, sectors - 1))
        image.seek(510)
        image.write(b"\x55\xaa" + header(1, sectors - 1, 2) + entries)
        image.seek((sectors - 33) * 512)
        image.write(entries + header(sectors - 1, 1, sectors - 33))


class Lab:
    def __init__(self):
        wanted = os.environ.get("COVERLY_CARD_LAB")
        self.owned = wanted is None
        self.root = os.path.realpath(wanted or tempfile.mkdtemp(prefix="coverly-card-lab-"))
        os.makedirs(self.root, exist_ok=True)
        with open(os.path.join(self.root, MARK), "w") as mark:
            mark.write("disk images for the tests of analyze-card\n")
        self.helper = os.path.join(self.root, "helper")
        done = quiet("/usr/bin/swiftc", "-O", "-D", "IMAGE_LAB", "-module-cache-path",
                     os.path.join(self.root, "cache"), SWIFT, "-o", self.helper)
        if done.returncode:
            raise RuntimeError(done.stderr.decode())
        self.attached = {}
        self.count = 0

    def scribble(self, disk):
        """Write 4096 bytes in the first partition of one of our images."""
        if not self.is_attached(disk):
            raise RuntimeError("not one of our images")
        with open("/dev/r%ss1" % disk, "r+b", buffering=0) as raw:
            raw.seek(40 << 20)
            raw.write(b"X" * 4096)

    def path(self, name):
        return os.path.join(self.root, name)

    def describe(self, disk):
        return json.loads(quiet(self.helper, "describe", disk, "--lab", self.root).stdout)

    # -- attaching: only our images, only by the device macOS gave us --------

    def attach(self, image, locked=True):
        done = quiet("/usr/bin/hdiutil", "attach", "-imagekey", "diskimage-class=CRawDiskImage", "-nomount", "-plist",
                     *(["-readonly"] if locked else []), image)
        if done.returncode:
            raise RuntimeError(done.stderr.decode())
        names = [e["dev-entry"] for e in plistlib.loads(done.stdout)["system-entities"]]
        disk = min(names, key=len).replace("/dev/", "")
        info = self.describe(disk)
        if not info.get("ours") or os.path.realpath(info["imagePath"]) != os.path.realpath(image):
            raise RuntimeError("the device is not the image just attached")
        self.attached[disk] = info["id"]
        return disk

    def is_attached(self, disk):
        return disk in self.attached and self.describe(disk).get("id") == self.attached[disk]

    def detach(self, disk, force=False):
        if self.is_attached(disk):
            quiet("/usr/bin/hdiutil", "detach", *(["-force"] if force else []), "/dev/" + disk)
        if not self.is_attached(disk):
            self.attached.pop(disk, None)

    def close(self):
        for disk in list(self.attached):
            self.detach(disk)
            if self.is_attached(disk):
                self.detach(disk, force=True)
        if self.attached:
            raise RuntimeError("still attached: %s" % ", ".join(self.attached))
        if self.owned:
            shutil.rmtree(self.root)

    # -- making cards -------------------------------------------------------------

    def card(self, parts, fill=None):
        """parts: (name, MiB, type, file system or None, volume). Its path."""
        self.count += 1
        image = self.path("card-%d.img" % self.count)
        gpt(image, [part[:3] for part in parts])
        disk = self.attach(image, locked=False)
        for number, (_, _, _, system, volume) in enumerate(parts, 1):
            if system:
                tool = {"exfat": ["/sbin/newfs_exfat", "-b", "4096"], "hfs": ["/sbin/newfs_hfs"]}.get(
                    system, ["/sbin/newfs_msdos", "-F", system])
                done = quiet(*tool, "-v", volume, "/dev/r%ss%d" % (disk, number))
                if done.returncode:
                    raise RuntimeError(done.stderr.decode())
        self.detach(disk)
        for number, files in (fill or {}).items():
            self.fill(image, number, files)
        return image

    def fill(self, image, number, files):
        disk = self.attach(image, locked=False)
        point = tempfile.mkdtemp(dir=self.root)
        done = quiet("/usr/sbin/diskutil", "mount", "nobrowse", "-mountPoint", point, "%ss%d" % (disk, number))
        if done.returncode or not os.path.ismount(point):
            raise RuntimeError("could not fill the image")
        try:
            files(point)
        finally:
            quiet("/usr/sbin/diskutil", "unmount", "%ss%d" % (disk, number))
            self.detach(disk)
            os.rmdir(point)

    def one_volume(self, volume="CARDLAB", files=None, mib=64, system="exfat"):
        return self.card([("games", mib, "ms", system, volume)], {1: files} if files else None)


def patch(image, offset, raw):
    with open(image, "r+b") as file:
        file.seek(offset)
        file.write(raw)


def break_folders(image, names):
    """Point these exFAT folders outside the volume: opening them fails."""
    with open(image, "rb") as file:
        raw = bytearray(file.read())
    broken, at = 0, raw.find(b"\x85")
    while at >= 0:
        # An entry set: file (0x85), stream (0xC0) and name (0xC1).
        if at % 32 == 0 and raw[at + 32] == 0xC0 and raw[at + 64] == 0xC1 and raw[at + 4] & 0x10:
            name = raw[at + 66 : at + 66 + 2 * raw[at + 35]].decode("utf-16le", "replace")
            if name in names:
                struct.pack_into("<I", raw, at + 52, 0xFFFFFFF0)
                total = 0
                for i in range((1 + raw[at + 1]) * 32):
                    if i not in (2, 3):
                        total = (((total << 15) | (total >> 1)) + raw[at + i]) & 0xFFFF
                struct.pack_into("<H", raw, at + 2, total)
                broken += 1
        at = raw.find(b"\x85", at + 1)
    with open(image, "wb") as file:
        file.write(raw)
    return broken


def digest(path):
    whole = hashlib.sha256()
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            whole.update(block)
    return whole.hexdigest()


class Frozen:
    def __init__(self, pid):
        self.pid = pid

    def __enter__(self):
        os.kill(self.pid, signal.SIGSTOP)

    def __exit__(self, *_):
        os.kill(self.pid, signal.SIGCONT)


class Program:
    """The real program, talking through pipes, in its own process group."""

    def __init__(self, lab, *faults, wait=20):
        self.lab = lab
        self.results = tempfile.mkdtemp(prefix="results-", dir=lab.root)
        self.temp = tempfile.mkdtemp(prefix="tmp-", dir=lab.root)
        self.pid_file = os.path.join(self.temp, "blocker.pid")
        self.text = ""
        self.position = 0
        self.process = subprocess.Popen(
            ["/usr/bin/python3", "-B", "-X", "utf8", os.path.join(HERE, "lab_run.py"), lab.root, self.results,
             str(wait), self.pid_file, *faults],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, bufsize=0,
            start_new_session=True, env=dict(os.environ, TMPDIR=self.temp))

    def until(self, words, seconds=60):
        """Read until the words appear after what was already matched."""
        limit = time.monotonic() + seconds
        import select
        while True:
            flat = " ".join(self.text.split())
            at = flat.find(words, self.position)
            if at >= 0:
                self.position = at + len(words)
                return
            if time.monotonic() > limit:
                raise AssertionError("never said %r:\n%s" % (words, self.text))
            if select.select([self.process.stdout], [], [], 0.2)[0]:
                piece = os.read(self.process.stdout.fileno(), 65536)
                if not piece:
                    raise AssertionError("ended without saying %r:\n%s" % (words, self.text))
                self.text += piece.decode("utf-8", "replace")

    def type(self, text):
        self.process.stdin.write(text.encode() + b"\n")

    def answer(self, words, text):
        self.until(words)
        self.type(text)

    def interrupt(self):
        os.killpg(self.process.pid, signal.SIGINT)

    def frozen(self):
        """The program (not its blocker) stopped while the test does something."""
        return Frozen(self.process.pid)

    def blocker_pid(self):
        with open(self.pid_file) as file:
            return int(file.read())

    def blocker_alive(self):
        try:
            pid = self.blocker_pid()
        except (OSError, ValueError):
            return False
        return b"helper" in quiet("/bin/ps", "-p", str(pid), "-o", "args=").stdout or \
            b"mount_blocker" in quiet("/bin/ps", "-p", str(pid), "-o", "args=").stdout

    def finish(self, seconds=90):
        try:
            rest, _ = self.process.communicate(timeout=seconds)
        except subprocess.TimeoutExpired:
            self.process.kill()
            rest, _ = self.process.communicate()
            raise AssertionError("did not end:\n" + self.text + rest.decode("utf-8", "replace"))
        self.text += rest.decode("utf-8", "replace")
        return self.process.returncode

    def finish_unopened(self):
        """It waits, with the blocker running, until the disk is out."""
        self.until("ni disco nuevo conectado")
        assert self.blocker_alive() or "se ha parado" in self.flat(), self.text
        self.type("")
        return self.finish()

    def flat(self):
        return " ".join(self.text.split())

    def result(self):
        """(datos.json, informe.md) of the only card analysed, or None."""
        folders = os.listdir(self.results)
        if not folders:
            return None
        assert len(folders) == 1, folders
        with open(os.path.join(self.results, folders[0], "datos.json")) as data, \
                open(os.path.join(self.results, folders[0], "informe.md")) as text:
            return json.load(data), text.read()

    # -- the usual conversation ------------------------------------------------------

    def to_insert(self):
        self.answer("Escribe el número", "4")
        self.answer("Escríbelo", "Prueba 1 GB")
        self.answer("Escribe s (sí)", "s")
        self.until("METE AHORA LA TARJETA")

    def to_insert_console(self, console, question):
        """The same, for a console whose card matters."""
        self.answer("Escribe el número", console)
        self.until(question)
        self.answer("Escribe s (sí)", "s")
        self.answer("Escribe el número", "3")
        self.answer("Escríbelo", "Prueba 1 GB")
        self.answer("Pulsa Intro cuando esté", "")
        self.answer("Escribe s (sí)", "s")
        self.until("METE AHORA LA TARJETA")

    def to_confirm(self):
        self.until("¿Es la tarjeta que acabas de meter?")
        self.until("Escribe s (sí)")


if __name__ == "__main__":
    sys.exit("This is a library for the tests.")
