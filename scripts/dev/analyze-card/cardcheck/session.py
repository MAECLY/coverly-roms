"""One card from "insert it" to "you can take it out", step by step.

The letters and numbers in the comments are the steps of section 4.3 of
docs/02-research/devices-consoles.md. Anything unexpected raises Stop; whatever
happens, close() unmounts, measures and ejects, and says so when it cannot.
"""

import fcntl
import os
import shutil
import sys
import tempfile
import time
import traceback

from . import disks as d
from . import report, rules, ui, walk
from .ui import Cancelled, say

BACKUP_NAME = "Disco Backup"
# Every disk prepared on a Mac has a partition with this name.
COMMON_NAMES = {"EFI"}
LARGEST_CARD = 2_200_000_000_000
CONSOLES = ["Anbernic RG SP", "Anbernic RG Rotate", "Ayaneo Pocket DS", "Una tarjeta de prueba que no me importa", "Otra consola"]
RG_SP, ROTATE, AYANEO, SPARE, _ = CONSOLES
# Said only when the trial proved the reader. The next card asks for it.
TRIAL_PASSED = "PRUEBA SUPERADA: ESTE LECTOR SIRVE"
BLOCKER_STOPPED = "El programa que impide que el Mac escriba en la tarjeta se ha parado."
APPLE = ("Apple_APFS", "Apple_HFS", "Apple_CoreStorage", "Apple_RAID", "Apple_Boot")


class Stop(Exception):
    """End here, for this reason, told to the user."""


class Unplugged(Stop):
    pass


class Session:
    def __init__(self, source, interrupts, results, wait_seconds=300):
        self.source, self.interrupts, self.results = source, interrupts, results
        self.wait_seconds = wait_seconds
        self.seen = []
        self.folder = os.path.realpath(tempfile.mkdtemp(prefix="coverly-tarjeta-"))
        self.disks = d.Disks(source, interrupts, self.folder)

    def run(self):
        """Every card, one after another. The exit code."""
        try:
            with open(os.path.join(tempfile.gettempdir(), "coverly-analyze-card.lock"), "w") as lock:
                try:
                    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except OSError:
                    say("Este programa ya está abierto en otra ventana. Termina allí primero.")
                    return 1
                self.welcome()
                while True:
                    code = Card(self).run()
                    if code or not ui.yes_no("\n¿Quieres analizar otra tarjeta?"):
                        return code
        except Cancelled:
            say("\nCancelado.")
            return 130
        finally:
            self.interrupts.shield()
            self.clean()

    def welcome(self):
        ui.title("Analizar una tarjeta sin escribir en ella")
        say("Voy a mirar una tarjeta de una consola y a apuntar cómo está organizada. No escribo nada en ella, no abro "
            "juegos ni partidas y no envío nada por internet.")
        say()
        say("Puedes pararlo cuando quieras con Ctrl-C. Yo cierro la tarjeta y te digo cuándo sacarla.")
        say()
        say("El resultado se guardará en una carpeta nueva dentro de:\n  " + rules.printable(self.results))
        say()
        say("Preparando el programa que impide que el Mac escriba en la tarjeta...")
        if not self.disks.compile():
            raise SystemExit("No he podido preparar ese programa. Sin él no sigo.\nNO metas la tarjeta. "
                             "Copia este mensaje y pásaselo a Claude.")
        say("Listo.")

    def clean(self):
        """Remove our own temporary folder, never anything still mounted."""
        points = os.path.join(self.folder, "mnt")
        try:
            for name in os.listdir(points) if os.path.isdir(points) else []:
                os.rmdir(os.path.join(points, name))
            shutil.rmtree(self.disks.build, ignore_errors=True)
            if os.path.isdir(points):
                os.rmdir(points)
            os.rmdir(self.folder)
        except OSError:
            pass


class Card:
    def __init__(self, session):
        self.session = session
        self.disks, self.interrupts = session.disks, session.interrupts
        self.blocker = None
        self.disk = self.disk_id = None
        self.confirmed = False
        self.points = {}
        self.start_bytes = None
        self.first_bytes = {}
        self.ids = set()
        self.last_look = 0.0
        self.closed = False
        self.unmounted = False
        self.safe = None
        self.facts = {
            "format": 1, "date": time.strftime("%Y-%m-%d %H:%M"), "asked": {}, "system": None, "system_matches": [],
            "disk": {}, "partitions": [], "volumes": [], "checks": {"valid": False}, "answers": {}, "closed_properly": None,
        }
        self.checks = self.facts["checks"]

    # -- the whole of it -----------------------------------------------------

    def run(self):
        problem = None
        cancelled = False
        try:
            try:
                self.prepare()
                self.start_blocker()
                self.wait_for_card()
                self.recognise_disk()
                self.read_volumes()
            except Stop as stop:
                problem = str(stop)
            except d.BlockerDied:
                self.checks["blocker_alive"] = False
                problem = BLOCKER_STOPPED
                if not self.disk:
                    problem += " NO metas la tarjeta. Si ya la has metido, expúlsala desde el Finder y sácala."
            except Cancelled:
                cancelled = True
            except Exception as error:  # noqa: BLE001 - the card must be closed whatever happens
                where = traceback.extract_tb(error.__traceback__)[-1]
                problem = "Ha fallado algo que no esperaba (%s, %s:%s)." % (
                    type(error).__name__, os.path.basename(where.filename), where.lineno)
            self.close_shielded()
            if problem:
                say("\nME PARO AQUÍ. " + problem)
            if cancelled:
                raise Cancelled
            if not problem:
                problem = self.closing_problem()
                if problem:
                    say("\nEL RESULTADO NO VALE. " + problem)
            self.tell_removal()
            # The blocker goes on until the disk is out: without it, macOS
            # could mount what is still connected.
            if self.blocker and self.safe is not False:
                self.interrupts.lift()
                ui.enter("Saca la tarjeta del lector." if self.safe else
                         "Sigue solo cuando no quede ninguna tarjeta ni disco nuevo conectado.")
        finally:
            try:
                self.close_shielded()
            finally:
                self.stop_blocker()
        self.interrupts.lift()
        return self.finish(problem)

    def closing_problem(self):
        """What went wrong from the last look until the card was let go."""
        if self.checks.get("blocker_alive") is not True:
            return BLOCKER_STOPPED + " El Mac ha podido abrir la tarjeta sin que yo lo viera."
        if self.checks.get("bytes_changed") != 0:
            return "No he podido demostrar que no se escribió nada en la tarjeta."
        if not self.safe:
            return "No he podido soltar la tarjeta."
        return None

    def close_shielded(self):
        while not self.closed:
            try:
                self.interrupts.shield()
                self.close()
            except Cancelled:
                continue

    # -- A. before inserting ---------------------------------------------------

    def prepare(self):
        asked = self.facts["asked"]
        ui.title("Paso 1 de 5: qué tarjeta es")
        console = ui.choose("¿De qué consola es la tarjeta?", CONSOLES)
        asked["Consola"] = console
        if console != SPARE:
            if not ui.yes_no("\nLa primera vez hay que probar con una tarjeta que no te importe. ¿Ya hiciste esa prueba con "
                             "este mismo lector y este mismo adaptador, y terminó con la frase «%s»?" % TRIAL_PASSED):
                raise Stop("Empieza por una tarjeta que no te importe. Así comprobamos tu lector sin arriesgar nada.")
            asked["Ranura"] = ui.choose("\n¿De qué ranura la vas a sacar?", ["La ranura 1", "La ranura 2", "Solo tiene una", "No lo sé"])
        asked["Marca y tamaño que pone en la tarjeta"] = ui.free_text("\n¿Qué marca y qué tamaño pone en la tarjeta? Por ejemplo: SanDisk 128 GB. No escribas tu nombre.")
        ui.title("Paso 2 de 5: prepararla")
        if console != SPARE:
            ui.enter("Apaga la consola del todo (no basta con dejarla dormida) y saca la tarjeta. Apunta en un papel de qué consola y ranura es.")
        say("\nNO la metas todavía en el ordenador.\n")
        if not ui.yes_no("Pon la tarjeta en un adaptador SD y mueve la pestañita lateral a LOCK. Es lo que impide escribir en ella. "
                         "¿Está puesta en LOCK?"):
            raise Stop("Hace falta un adaptador SD con la pestaña en LOCK. Un lector donde la microSD entra directamente no sirve, "
                       "porque no tiene esa pestaña.")

    def start_blocker(self):
        # 3. The disks that are already here are never touched.
        self.starting = self.disks.whole_disks()
        self.starting_names = self.disks.names()
        if self.starting is None or self.starting_names is None:
            raise Stop("No he podido ver qué discos hay conectados.")
        self.starting_names -= COMMON_NAMES
        # 4. The blocker, before the card.
        with self.interrupts.hold():
            self.blocker = d.Blocker(self.disks)
        self.blocker.wait_ready()
        status = self.blocker.ask("status")
        if status["new"] or status["gone"] or self.disks.whole_disks() != self.starting:
            raise Stop("Se ha conectado o desconectado un disco justo ahora. No lo he tocado. Desconéctalo y empieza de nuevo.")

    def wait_for_card(self):
        # 5.
        ui.title("Paso 3 de 5: meter la tarjeta")
        say("Lee esto antes:")
        say("- Si el Mac dice que no puede leer el disco, pulsa IGNORAR. Nunca «Inicializar».")
        say("- Si pregunta si Terminal puede acceder a un volumen extraíble, pulsa Permitir.")
        say("- No conectes ni desconectes ningún otro disco hasta el final.")
        say()
        say("METE AHORA LA TARJETA en el lector. La detecto yo solo; no hace falta que pulses nada.")
        limit = time.monotonic() + self.session.wait_seconds
        same = 0
        before = None
        while True:
            status = self.status()
            now = (status["new"], [self.first_sight(disk) for disk in status["new"]],
                   [self.disks.layout(disk) for disk in status["new"]])
            same = same + 1 if status["new"] and now == before else 0
            before = now
            if same >= 3:
                break
            if not status["new"] and time.monotonic() > limit:
                raise Stop("No ha aparecido ninguna tarjeta. Si ya estaba metida antes de empezar, expúlsala desde el Finder, "
                           "sácala y empieza de nuevo. Si no, prueba con otro lector o adaptador.")
            time.sleep(1)
        # 6. Exactly one, and nothing that looks like a disk of his.
        new = before[0]
        names = self.disks.names(only=new)
        if names is None:
            raise Stop("No he podido ver qué hay conectado. No he tocado nada.")
        if BACKUP_NAME in names or names & self.starting_names:
            raise Stop("El disco nuevo se llama igual que uno de los tuyos. No lo he tocado. Desconéctalo y empieza de nuevo solo "
                       "con la tarjeta.")
        if len(new) != 1:
            raise Stop("Han aparecido %d discos nuevos y no sé cuál es la tarjeta. No he tocado ninguno. Desconéctalos y empieza "
                       "de nuevo solo con la tarjeta." % len(new))
        listed = self.disks.whole_disks()
        if listed is None or new[0] not in listed or listed - self.starting - set(new):
            raise Stop("La lista de discos no cuadra. No he tocado nada. Saca la tarjeta y empieza de nuevo.")
        self.disk = new[0]

    def first_sight(self, disk):
        """The id of a new disk. Its counter is kept from the first moment:
        he can take minutes to answer, and the card is already connected."""
        found = self.disks.describe(disk)
        if found.get("bytesWritten") is not None:
            self.first_bytes.setdefault(found["id"], found["bytesWritten"])
        return found.get("id")

    # -- B. recognise it without mounting ----------------------------------------

    def status(self):
        status = self.blocker.ask("status")
        if status["gone"]:
            raise Stop("Se ha desconectado un disco que estaba al empezar. Vuelve a empezar sin conectar ni desconectar nada más.")
        return status

    def recognise_disk(self):
        described = self.disks.describe(self.disk)
        info = self.disks.info(self.disk)
        if described["present"] is None:
            raise Stop("No he podido mirar qué disco es. No lo he tocado.")
        if not described["present"] or not info:
            raise Stop("La tarjeta ha desaparecido antes de mirarla.")
        self.disk_id = described["id"]
        refusal = self.session.source.why_not(described, info)
        size = int(info.get("TotalSize") or info.get("Size") or 0)
        if not refusal and (size <= 0 or size > LARGEST_CARD):
            refusal = "Su tamaño (%s) no es el de una tarjeta." % report.size(size)
        parts = self.partitions(info)
        if not refusal and any(p["type"].startswith(APPLE) or p["filesystem"] in ("apfs", "hfs") for p in parts):
            refusal = "Tiene el formato de un disco de Mac, no el de una tarjeta de consola."
        if refusal:
            raise Stop(refusal + " No lo he tocado. Desconéctalo y empieza de nuevo.")
        # 8.
        ui.title("Paso 4 de 5: comprobar que es esa")
        say("Ha aparecido un disco de %s con %d %s%s." % (
            report.size(size), len(parts), "partición" if len(parts) == 1 else "particiones", self.volumes_text(parts)))
        if info.get("RemovableMedia") is not True:
            say("Ojo: el Mac dice que no es una tarjeta extraíble. Podría ser un disco externo.")
        if not ui.yes_no("¿Es la tarjeta que acabas de meter? Fíjate en el tamaño; suele salir un poco menos de lo que pone en ella. "
                         "Si dudas, contesta n."):
            raise Stop("De acuerdo. No he tocado ese disco.")
        self.confirmed = True
        self.start_bytes = self.checks["bytes_at_start"] = self.first_bytes.get(self.disk_id)
        self.facts["partitions"] = parts
        self.facts["disk"] = {
            "size": size, "removable": info.get("RemovableMedia"),
            "scheme": {"GUID_partition_scheme": "GPT", "FDisk_partition_scheme": "MBR"}.get(info.get("Content"), "ninguna"),
        }
        self.remember_ids(described, parts)
        # 9.
        mounted = self.disks.mounts(self.disk)
        self.checks["not_mounted_by_mac"] = mounted == {}
        if mounted is None:
            raise Stop("No he podido comprobar si el Mac ha abierto la tarjeta.")
        if mounted:
            raise Stop("El Mac ha abierto la tarjeta por su cuenta, aunque yo se lo impedía. Puede haber escrito algo en ella. "
                       "No metas ninguna otra tarjeta y pásale este mensaje a Claude.")
        # 10.
        if self.start_bytes is None:
            raise Stop("No puedo contar los bytes que se escriben en esta tarjeta, así que no podría demostrar que no se tocó.")
        if self.start_bytes:
            say("\nAviso: cuando vi la tarjeta, el contador del lector ya marcaba %d bytes. Pueden ser de otra tarjeta, pero no "
                "puedo saberlo." % self.start_bytes)
        # The question may have been open for minutes: is all as it was?
        self.look()
        # 11. Stricter than the first dossier: see its section 3. Unmounting an
        # exFAT volume mounted readOnly writes to a card that is not locked.
        self.checks["locked"] = self.session.source.is_locked(info) and all(p.pop("locked") for p in parts)
        for part in parts:
            part.pop("locked", None)

    def volumes_text(self, parts):
        names = [rules.printable(p["volume"]) for p in parts if p["volume"]]
        return " (%s)" % ", ".join(names) if names else ""

    def partitions(self, whole):
        # 7.
        layout = self.disks.layout(self.disk)
        devices = [p["DeviceIdentifier"] for p in (layout[0].get("Partitions") or [])] if layout else []
        gpt = whole.get("Content") == "GUID_partition_scheme"
        found = []
        for device in devices or [self.disk]:
            info = self.disks.info(device) if devices else whole
            if not info:
                raise Stop("No he podido leer la lista de particiones. No he tocado nada.")
            tail = device[len(self.disk):].lstrip("s")
            found.append({
                "number": int(tail) if tail.isdigit() else 0,
                # MBR has no names: macOS makes up "Untitled 1".
                "name": (info.get("IORegistryEntryName") or "") if gpt and devices else "",
                "type": report.UUID.sub("tipo poco común", str(info.get("Content") or "desconocido")),
                "size": int(info.get("Size") or info.get("TotalSize") or 0),
                "filesystem": info.get("FilesystemType") or None,
                "volume": info.get("VolumeName") or "",
                "status": "pending",
                "device": device,
                "locked": self.session.source.is_locked(info),
                "ids": [info.get("VolumeUUID"), info.get("DiskUUID")],
            })
        return found

    def remember_ids(self, described, parts):
        """Compare ids with the other cards of this session; keep none."""
        volumes = [p["ids"][0] for p in parts if p["filesystem"] in rules.FAT]
        self.facts["own_volume_ids"] = (all(volumes) and len(set(volumes)) == len(volumes)) if volumes else None
        mine = {"disco": {described.get("tableID")} - {None}, "volumen": set(volumes) - {None}}
        if self.session.seen:
            shared = [what for what in mine if any(mine[what] & other[what] for other in self.session.seen)]
            self.facts["shares_ids"] = "sí (%s)" % " y ".join(shared) if shared else "no"
        self.session.seen.append(mine)
        self.ids = {i for p in parts for i in p.pop("ids") if i} | {described.get("tableID") or ""} | {self.disk_id}

    # -- C and D. mount read-only and list -------------------------------------------

    def look(self, expected=()):
        """Nothing has changed around the card since the last look."""
        self.last_look = time.monotonic()
        status = self.status()
        found = self.disks.describe(self.disk)
        if found["present"] is None:
            raise Stop("No he podido comprobar que la tarjeta sigue conectada.")
        if found.get("id") != self.disk_id:
            raise Unplugged("La tarjeta se ha desconectado antes de tiempo.")
        if status["new"] != [self.disk]:
            raise Stop("Ha aparecido otro disco. No lo he tocado. Desconéctalo y empieza de nuevo solo con la tarjeta.")
        mounted = self.disks.mounts(self.disk)
        if mounted is None or {part: folder for part, (folder, _) in mounted.items()} != dict(expected):
            raise Stop("La tarjeta no está abierta como yo la dejé.")
        if not all(read_only for _, read_only in mounted.values()):
            self.checks["read_only"] = False
            raise Stop("La tarjeta no está abierta solo para leer.")
        if found.get("bytesWritten") != self.start_bytes:
            raise Stop("El contador de bytes escritos ha cambiado.")

    def tick(self, expected):
        if time.monotonic() - self.last_look > 3:
            self.look(expected)

    def read_volumes(self):
        ui.title("Paso 5 de 5: mirar la tarjeta")
        parts = self.facts["partitions"]
        readable = [p for p in parts if p["filesystem"] in rules.FAT]
        for part in parts:
            if part not in readable:
                part["status"] = "not-readable"
        if not self.checks["locked"]:
            for part in readable:
                part["status"] = "not-locked"
            say("La tarjeta NO está protegida: o la pestaña no está en LOCK, o este lector no le hace caso. Por seguridad no la "
                "abro. Me quedo solo con la lista de particiones.")
            say("Para leerla entera, prueba con otro adaptador u otro lector.")
        else:
            say("La protección LOCK funciona. No saques la tarjeta hasta que te lo diga.")
            for part in readable:
                self.read_volume(part)
            if not readable:
                say("El Mac no puede leer ninguna partición de esta tarjeta. Eso no quiere decir que esté vacía.")
        # Also when nothing was opened: a card that is not locked needs it most.
        self.look()
        roots = {v["partition"]: {"root": set(v["signs"]), "has_board": v["has_board"]} for v in self.facts["volumes"]}
        self.facts["system"], self.facts["system_matches"] = rules.recognise(parts, roots)

    def read_volume(self, part):
        device = part["device"]
        say("\nMirando la partición %d (%s)..." % (part["number"], report.size(part["size"])))
        self.look()
        point = os.path.join(self.session.folder, "mnt", device)
        os.makedirs(point, 0o700, exist_ok=True)
        # 13. The blocker lets this one through, once.
        self.points[device] = point
        if not self.blocker.ask("allow " + device)["ok"]:
            raise Stop("No he podido abrir la tarjeta de forma segura.")
        try:
            self.disks.run(self.session.source.mount_command(device, point), timeout=300)
        finally:
            self.blocker.ask("deny")
        mounted = self.disks.mounts(self.disk)
        if mounted == {}:
            # 15. Refused: it is noted and never repaired.
            self.look()
            part["status"] = "unmountable"
            self.facts["closed_properly"] = "probably-not"
            say("No se deja abrir. Lo normal es que no se cerrara bien la última vez. No la reparo.")
            say("Métela en la consola, enciéndela, apágala desde su menú y vuelve a probar.")
            return
        # 14. Before listing anything.
        expected = {device: point}
        self.look(expected)
        if self.disks.info(device).get("WritableVolume") is not False:
            self.checks["read_only"] = False
            raise Stop("La tarjeta se ha abierto permitiendo escribir. La cierro sin mirar nada.")
        self.checks.setdefault("read_only", True)
        mounted_device = os.lstat(point).st_dev
        if mounted_device == os.lstat(os.path.dirname(point)).st_dev:
            raise Stop("La tarjeta no está abierta donde debería.")
        # 16 to 19.
        start = time.monotonic()
        volume = walk.read_volume(point, lambda: self.tick(expected))
        first = time.monotonic() - start
        start = time.monotonic()
        again = walk.read_volume(point, lambda: self.tick(expected))
        second = time.monotonic() - start
        self.look(expected)
        if os.lstat(point).st_dev != mounted_device:
            raise Unplugged("La tarjeta se ha desconectado antes de tiempo.")
        if not volume["root_read"]:
            say("El Mac no me deja mirar dentro. Abre Ajustes del Sistema, Privacidad y seguridad, Archivos y carpetas, y permite "
                "a Terminal los volúmenes extraíbles. Después empieza de nuevo.")
        if any(volume[key] != again[key] for key in ("files", "folders", "errors")):
            volume["complete"] = False
            volume["errors"] = max(1, volume["errors"], again["errors"])
        try:
            volume["free"] = shutil.disk_usage(point).free
        except OSError:
            volume["free"] = 0
        volume.update(partition=part["number"], seconds_first=round(first, 2), seconds_second=round(second, 2))
        self.facts["volumes"].append(volume)
        part["status"] = "read"
        if not volume["complete"]:
            say("ATENCIÓN: ha habido errores al leer. La lista está incompleta; lo que falta no significa que esté vacía.")
        say("%d archivos en %d carpetas." % (volume["files"], volume["folders"]))
        if not self.unmount_all():
            raise Stop("No he podido cerrar la tarjeta a la primera.")

    # -- E. close and prove it ---------------------------------------------------------

    def unmount_all(self):
        for attempt in range(8):
            mounted = self.disks.mounts(self.disk)
            if mounted == {}:
                return True
            if attempt:
                time.sleep(1)
            for part, (folder, _) in (mounted or {}).items():
                here = self.disks.is_here(self.disk, self.disk_id)
                if here:
                    self.disks.unmount(part)
                elif here is None and folder in self.points.values():
                    self.disks.unmount(folder)
        return self.disks.mounts(self.disk) == {}

    def close(self):
        """Unmount, measure and eject the card, if it was one. Runs once."""
        if self.disk and self.confirmed:
            self.check_blocker("deny")
            say("\nCerrando la tarjeta...")
            if self.disks.is_here(self.disk, self.disk_id) is False:
                self.close_unplugged()
            else:
                self.safe = False
                self.unmounted = self.unmount_all()
                self.compare_bytes()
                self.safe = self.unmounted and self.eject()
            # It had to be there until the card was gone.
            self.check_blocker("status")
        self.closed = True

    def check_blocker(self, command):
        try:
            self.blocker.ask(command)
            self.checks.setdefault("blocker_alive", True)
        except d.BlockerDied:
            self.checks["blocker_alive"] = False

    def eject(self):
        """True when macOS has let the card go. Asked again, never forced.
        Not being able to ask is no proof that it went."""
        for _ in range(4):
            here = self.disks.is_here(self.disk, self.disk_id)
            if here:
                self.disks.eject(self.disk)
            limit = time.monotonic() + 5
            while time.monotonic() < limit:
                if here is False:
                    return True
                time.sleep(0.5)
                here = self.disks.is_here(self.disk, self.disk_id)
        return here is False

    def close_unplugged(self):
        self.checks["bytes_changed"] = None
        table = self.disks.mounts(self.disk) or {}
        for folder, _ in table.values():
            if folder in self.points.values():
                self.disks.unmount(folder)
        self.unplugged = True

    def compare_bytes(self):
        # 20.
        found = self.disks.describe(self.disk)
        end = found.get("bytesWritten") if found.get("id") == self.disk_id else None
        self.checks["bytes_changed"] = None
        if end is None or self.start_bytes is None:
            say("No he podido comprobar si se ha escrito algo en la tarjeta.")
            return
        if end == self.start_bytes and not self.unmounted:
            # macOS writes when it unmounts: it is too soon to know.
            say("La tarjeta sigue abierta, así que todavía no se puede comprobar si se ha escrito algo en ella.")
            return
        self.checks["bytes_changed"] = end - self.start_bytes
        if end != self.start_bytes:
            say("\n¡ATENCIÓN! SE HAN ESCRITO %d BYTES EN LA TARJETA. NO METAS NINGUNA OTRA Y PÁSALE ESTE MENSAJE A CLAUDE." %
                (end - self.start_bytes))
        elif self.checks["blocker_alive"] is False:
            say("El contador no ha cambiado, pero sin ese programa en marcha no lo doy por bueno.")
        elif self.start_bytes:
            say("Desde que vi la tarjeta no se ha escrito nada en ella. Lo de antes no lo puedo demostrar: el contador ya "
                "marcaba %d bytes." % self.start_bytes)
        else:
            say("Comprobado: 0 bytes escritos en la tarjeta.")

    def tell_removal(self):
        # 21.
        say()
        if self.safe:
            say("YA PUEDES SACAR LA TARJETA.")
        elif self.safe is False and self.unmounted:
            say("NO SAQUES LA TARJETA TODAVÍA. Está cerrada, pero el Mac no ha confirmado que la haya soltado. Apaga el Mac y sácala "
                "cuando esté apagado.")
        elif self.safe is False:
            say("NO SAQUES LA TARJETA TODAVÍA. Algún programa la está usando y no he podido cerrarla. No la fuerzo. Apaga el Mac desde "
                "el menú y saca la tarjeta cuando esté apagado.")
        elif getattr(self, "unplugged", False):
            say("La tarjeta se desconectó sin avisar. Estaba abierta solo para leer. Si sigue en el lector, sácala. No vuelvas a "
                "meterla sin empezar este programa de nuevo.")
        elif self.disk:
            say("No he abierto ese disco. Desconéctalo antes de seguir.")
        elif self.blocker:
            say("Si habías metido la tarjeta, sácala ahora, antes de hacer otra cosa.")

    def stop_blocker(self):
        # 22.
        self.interrupts.shield()
        if sys.exc_info()[0] is not None:
            self.tell_removal()
        if self.blocker and not self.blocker.stop():
            say("No he podido parar el programa que impide abrir tarjetas. Reinicia el Mac para pararlo.")
        self.blocker = None

    # -- the report ------------------------------------------------------------------------

    def finish(self, problem):
        for part in self.facts["partitions"]:
            part.pop("device", None)
            part.pop("locked", None)
        if not self.confirmed:
            return 1
        checks = self.checks
        checks["valid"] = (problem is None and checks.get("not_mounted_by_mac") is True and
                           checks.get("read_only", True) is True and checks.get("blocker_alive") is True and
                           checks.get("bytes_changed") == 0)
        spare = self.facts["asked"].get("Consola") == SPARE
        if spare:
            self.facts["trial_why"] = self.trial_failure(problem)
            self.facts["trial_passed"] = self.facts["trial_why"] is None
        approved = set()
        if problem:
            checks["why"] = problem
        else:
            self.ask_the_rest()
            approved = self.approve_names()
        result = report.build(self.facts, approved)
        try:
            report.check_private(result, [i for i in self.ids if i] + [self.session.folder])
            path = self.save(result)
        except report.PrivateData:
            say("\nHe encontrado un dato privado en el resultado y NO lo he guardado. Pásale este mensaje a Claude.")
            return 1
        except OSError as error:
            say("\nNo he podido guardar el resultado (%s)." % error.strerror)
            return 1
        ui.title("Terminado" if checks["valid"] else "Terminado, pero el resultado no es válido")
        say("El resultado está en esta carpeta de tu ordenador:\n  " + rules.printable(path))
        say()
        say("Son dos archivos: informe.md, para leerlo tú, y datos.json, para Claude. Léelo antes de compartirlo.")
        if spare:
            say()
            if self.facts["trial_passed"]:
                say(TRIAL_PASSED)
            else:
                say("LA PRUEBA NO HA SERVIDO. " + self.facts["trial_why"])
                say("No metas todavía ninguna tarjeta que te importe.")
        return 1 if problem else 0

    def trial_failure(self, problem):
        """Why the spare card did not prove this reader, or None."""
        if problem:
            return problem
        if not self.checks["locked"]:
            return "La pestaña LOCK no protegió la tarjeta. Comprueba la pestaña, o prueba con otro adaptador u otro lector."
        if self.start_bytes:
            return ("El contador del lector no empezaba en cero. Desconecta el lector y vuelve a conectarlo, o reinicia el Mac si es "
                    "la ranura del propio Mac, y repite la prueba.")
        volumes = self.facts["volumes"]
        if not volumes:
            return "El Mac no pudo abrir la tarjeta, así que no se probó nada. Usa otra que el Mac sí pueda leer."
        if not all(volume["root_read"] and volume["complete"] for volume in volumes):
            return "Hubo errores al leer la tarjeta. Repite la prueba, con otra tarjeta si vuelve a pasar."
        return None

    def ask_the_rest(self):
        console = self.facts["asked"]["Consola"]
        if console == SPARE:
            return
        ui.title("Unas preguntas sobre la consola")
        answers = self.facts["answers"]
        unsure = ["Sí", "No", "No lo sé"]
        answers["¿Se cambió el sistema de la consola?"] = ui.choose("¿Has cambiado alguna vez el sistema de esta consola?", unsure)
        if console == RG_SP:
            cards = ui.choose("\n¿Usas una tarjeta o dos en la RG SP?", ["Una", "Dos", "No lo sé"])
            answers["Tarjetas en la RG SP"] = cards
            if cards == "Dos":
                answers["Dónde están los juegos"] = ui.choose("\n¿En cuál están los juegos?", ["En la ranura 1", "En la ranura 2", "En las dos", "No lo sé"])
        if console in (ROTATE, AYANEO):
            answers["Programa que abre los juegos"] = ui.free_text("\n¿Con qué programa abres los juegos en esa consola?")
            answers["Carpeta que dice ese programa"] = ui.free_text("\n¿Dónde dice ese programa que está su carpeta de juegos? "
                                                                      "Si sale algo como 1A2B-3C4D, no lo copies: es el número de serie de la tarjeta.")
        if console == AYANEO:
            answers["Dónde guarda los juegos"] = ui.choose("\n¿Dónde guardas los juegos de la Ayaneo?", ["Dentro de la consola", "En la tarjeta", "En un disco externo", "En varios sitios", "No lo sé"])
        say("\nÚltima cosa: haz una foto de la pantalla «Acerca de» de la consola, TAPANDO el Wi-Fi, tu cuenta y el número de serie.")

    def approve_names(self):
        """Names nobody knows are shown to him, and he decides."""
        names = report.unknown_names(self.facts)
        if not names:
            return set()
        ui.title("Nombres que no conozco")
        say("Estos nombres de la tarjeta no son de los habituales. Mira si alguno es privado:")
        for number, name in enumerate(names, 1):
            say("  %d. %s" % (number, rules.printable(name)))
        some, every, none = "Decidir uno por uno", "Guardarlos todos", "No guardar ninguno"
        choice = ui.choose("\n¿Qué hago con ellos?", [none, every, some])
        if choice == every:
            return set(names)
        if choice == none:
            return set()
        return {name for name in names if ui.yes_no("\n¿Guardo el nombre «%s»?" % rules.printable(name))}

    def save(self, result):
        base = self.session.results
        os.makedirs(base, 0o700, exist_ok=True)
        if os.path.islink(base) or os.lstat(base).st_dev != os.lstat(os.path.dirname(base)).st_dev:
            raise OSError(0, "la carpeta de resultados no está en el disco de tu ordenador")
        name = time.strftime("%Y-%m-%d_%H-%M-%S_") + self.facts["asked"]["Consola"].lower().replace(" ", "-")
        folder = os.path.join(base, name)
        os.mkdir(folder, 0o700)
        for file, text in (("informe.md", report.markdown(result)), ("datos.json", report.as_json(result))):
            handle = os.open(os.path.join(folder, file), os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(handle, "w", encoding="utf-8") as out:
                out.write(text)
        return folder
