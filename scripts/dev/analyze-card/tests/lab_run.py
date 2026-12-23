"""The program with disk images in place of cards. Only for the tests.

The program the user runs has no option, setting or variable that leads here:
it never imports this file, and the blocker it compiles does not contain the
code that accepts an image. In exchange, this one refuses every physical disk,
and every image that is not in the test folder.
"""

import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))

from cardcheck import disks as d  # noqa: E402
from cardcheck import walk  # noqa: E402
from cardcheck.session import Session  # noqa: E402
from cardcheck.ui import Interrupts  # noqa: E402

MARK = ".coverly-card-lab"


class ImagesInFolder(d.PhysicalDisks):
    list_kind = "virtual"
    swift_flags = ("-D", "IMAGE_LAB")

    def __init__(self, folder, pid_file, faults):
        self.folder = os.path.realpath(folder)
        self.helper_args = ("--lab", self.folder)
        self.pid_file, self.faults = pid_file, faults
        if "no-compiler" in faults:
            self.swift_flags = ("--no-such-option",)
        if not os.path.isfile(os.path.join(self.folder, MARK)):
            sys.exit("not a test folder")

    def visible(self, disks, names):
        return {name for name in names if disks.describe(name).get("ours")}

    def why_not(self, described, info):
        path = os.path.realpath(described.get("imagePath") or "/")
        if described.get("image") is True and info.get("BusProtocol") == "Disk Image" and \
                path.startswith(self.folder + os.sep):
            return None
        return "No es una imagen de las pruebas."

    def is_locked(self, info):
        return "pretend-locked" in self.faults or super().is_locked(info)

    def eject_command(self, disk):
        if "eject-fails-once" in self.faults:
            self.faults.remove("eject-fails-once")
            return ["/usr/bin/false"]
        return super().eject_command(disk)

    def mount_command(self, partition, point):
        command = super().mount_command(partition, point)
        if "writable" in self.faults:
            command.remove("readOnly")
        return command

    def blocker_started(self, pid):
        with open(self.pid_file, "w") as file:
            file.write(str(pid))


if __name__ == "__main__":
    folder, results, wait, pid_file, *faults = sys.argv[1:]
    if "slow" in faults:  # a listing long enough to be interrupted
        listing = walk.read_volume
        walk.read_volume = lambda root, tick: listing(root, lambda: (time.sleep(0.01), tick()))
    sys.exit(Session(ImagesInFolder(folder, pid_file, faults), Interrupts(), results, int(wait)).run())
