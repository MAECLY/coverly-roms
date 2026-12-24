"""The few macOS commands this program runs, and the mount blocker.

This is the whole list: `diskutil list`, `diskutil info` of the new disk,
`diskutil mount readOnly`, `diskutil unmount`, `diskutil eject` and `mount`
without arguments. None is ever forced.
"""

import json
import os
import plistlib
import re
import signal
import subprocess
import time

from .ui import readable

DISKUTIL = "/usr/sbin/diskutil"
MOUNT = "/sbin/mount"
SWIFTC = "/usr/bin/swiftc"
SOURCE = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "mount_blocker.swift")


class BlockerDied(Exception):
    pass


class PhysicalDisks:
    """What counts as a card: a physical disk. The tests bring their own."""

    list_kind = "physical"
    swift_flags = ()
    helper_args = ()

    def why_not(self, described, info):
        """A reason to refuse the disk, or None."""
        if described.get("image") is not False or info.get("BusProtocol") == "Disk Image":
            return "Es una imagen de disco, no una tarjeta."
        # The slot built into a Mac counts as internal; nothing else may.
        if info.get("Internal") is not False and info.get("BusProtocol") != "Secure Digital":
            return "Es un disco interno del Mac, no una tarjeta."
        return None

    def mount_command(self, partition, point):
        return [DISKUTIL, "mount", "readOnly", "nobrowse", "-mountPoint", point, partition]

    def eject_command(self, disk):
        return [DISKUTIL, "eject", disk]

    def is_locked(self, info):
        return info.get("WritableMedia") is False

    def visible(self, _, names):
        return names

    def blocker_started(self, pid):
        pass


class Disks:
    def __init__(self, source, interrupts, folder):
        self.source = source
        self.interrupts = interrupts
        self.build = os.path.join(folder, "build")
        self.helper = os.path.join(self.build, "mount_blocker")

    def run(self, command, timeout=60):
        """Run a command to its end, out of reach of Ctrl-C."""
        with self.interrupts.hold():
            try:
                done = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                      stderr=subprocess.DEVNULL, timeout=timeout, start_new_session=True)
            except (OSError, subprocess.TimeoutExpired):
                return None
        return done.stdout if done.returncode == 0 else None

    def compile(self):
        os.mkdir(self.build, 0o700)
        self.run([SWIFTC, "-O", *self.source.swift_flags, "-module-cache-path", os.path.join(self.build, "cache"),
                  SOURCE, "-o", self.helper], timeout=300)
        return os.access(self.helper, os.X_OK)

    def plist(self, *arguments):
        out = self.run([DISKUTIL, *arguments])
        try:
            return plistlib.loads(out) if out else None
        except (plistlib.InvalidFileException, ValueError):
            return None

    def whole_disks(self):
        """Names of the disks of the kind we look for, or None if unknown."""
        listed = self.plist("list", "-plist", self.source.list_kind)
        return None if listed is None else self.source.visible(self, set(listed.get("WholeDisks", [])))

    def names(self, only=None):
        """Volume names in the plain disk list: of every disk, or of some."""
        listed = self.plist("list", "-plist")
        if listed is None:
            return None
        found = set()
        for disk in listed.get("AllDisksAndPartitions", []):
            stores = [store.get("DeviceIdentifier", "") for store in disk.get("APFSPhysicalStores", [])]
            owners = {disk.get("DeviceIdentifier")} | {re.sub(r"s\d+$", "", store) for store in stores}
            if only is None or owners & set(only):
                for volume in [disk, *disk.get("Partitions", []), *disk.get("APFSVolumes", [])]:
                    found.add(volume.get("VolumeName") or "")
        return found - {""}

    def layout(self, disk):
        listed = self.plist("list", "-plist", disk)
        return (listed or {}).get("AllDisksAndPartitions", [])

    def info(self, device):
        return self.plist("info", "-plist", device) or {}

    def describe(self, disk):
        """The disk in the I/O registry: identity, image or not, byte counter.

        "present" is None when it could not be asked, which is not the same as
        a disk that has left."""
        out = self.run([self.helper, "describe", disk, *self.source.helper_args], timeout=15)
        try:
            found = json.loads(out) if out else None
        except ValueError:
            found = None
        if isinstance(found, dict) and (found.get("present") is False or (found.get("present") is True and found.get("id"))):
            return found
        return {"present": None}

    def is_here(self, disk, disk_id):
        """Is that same disk connected? None when it could not be asked."""
        found = self.describe(disk)
        return None if found["present"] is None else found.get("id") == disk_id

    def mounts(self, disk):
        """{partition: (folder, read only?)} of one disk, or None if unknown."""
        out = self.run([MOUNT], timeout=15)
        if out is None:
            return None
        found = {}
        for line in out.decode("utf-8", "surrogateescape").splitlines():
            match = re.match(r"(?:/dev/|\w+://)(%s(?:s\d+)*)(?:/\S*)? on (.*) \(([^()]*)\)$" % disk, line)
            if match:
                found[match[1]] = (match[2], "read-only" in match[3].split(", "))
        return found

    def unmount(self, target):
        return self.run([DISKUTIL, "unmount", target], timeout=90) is not None

    def eject(self, disk):
        """Only a request: the I/O registry says whether the disk is gone."""
        self.run(self.source.eject_command(disk), timeout=90)


class Blocker:
    """The running mount blocker. It ends by itself if this program dies."""

    def __init__(self, disks):
        self.process = subprocess.Popen(
            [disks.helper, "guard", *disks.source.helper_args], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, start_new_session=True, bufsize=0)
        disks.source.blocker_started(self.process.pid)

    def answer(self, seconds):
        line, limit = b"", time.monotonic() + seconds
        while not line.endswith(b"\n"):
            left = limit - time.monotonic()
            if left <= 0 or not readable(self.process.stdout, left):
                raise BlockerDied
            piece = os.read(self.process.stdout.fileno(), 65536)
            if not piece:
                raise BlockerDied
            line += piece
        try:
            return json.loads(line)
        except ValueError:
            raise BlockerDied

    def wait_ready(self):
        if self.answer(20).get("ready") is not True:
            raise BlockerDied

    def ask(self, command):
        if self.process.poll() is not None:
            raise BlockerDied
        try:
            self.process.stdin.write(command.encode() + b"\n")
        except OSError:
            raise BlockerDied
        return self.answer(10)

    def stop(self):
        """End our own process, and only that one. True when it is over."""
        try:
            self.process.stdin.close()
        except OSError:
            pass
        for number in (None, signal.SIGTERM, signal.SIGKILL):
            if number is not None and self.process.poll() is None:
                self.process.send_signal(number)
            try:
                self.process.wait(3)
                break
            except subprocess.TimeoutExpired:
                continue
        self.process.stdout.close()
        return self.process.poll() is not None
