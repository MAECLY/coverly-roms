"""The result: what may leave the card, as JSON and as Markdown in Spanish."""

import copy
import json
import re

from . import rules

UUID = re.compile(r"[0-9A-Fa-f]{8}-(?:[0-9A-Fa-f]{4}-){3}[0-9A-Fa-f]{12}")


class PrivateData(Exception):
    """Something that must not leave was about to be saved."""


def unknown_names(card):
    """Names nobody has approved yet, in the order they appear."""
    found = []
    for part in card["partitions"]:
        found += [part.get("name") or "", part.get("volume") or ""]
    for volume in card["volumes"]:
        found += [system["name"] for system in volume["systems"]]
    return [name for name in dict.fromkeys(found) if name and not rules.is_known(name)]


def build(card, approved):
    """A copy of the card's facts where unapproved names are numbers."""
    out = copy.deepcopy(card)
    hidden = [name for name in unknown_names(card) if name not in approved]

    def shown(name):
        return "(nombre oculto %d)" % (hidden.index(name) + 1) if name in hidden else name

    for part in out["partitions"]:
        for key in ("name", "volume"):
            part[key] = shown(part.get(key) or "")
    for volume in out["volumes"]:
        for system in volume["systems"]:
            system["known"] = rules.is_known(system["name"])
            system["name"] = shown(system["name"])
    # What he typed: the path of a card on Android has its serial number.
    for typed in ("asked", "answers"):
        out[typed] = {question: rules.without_serials(answer) for question, answer in out.get(typed, {}).items()}
    out["hidden_names"] = len(hidden)
    return out


def strings(value):
    if isinstance(value, dict):
        for key, inner in value.items():
            yield str(key)
            yield from strings(inner)
    elif isinstance(value, (list, tuple)):
        for inner in value:
            yield from strings(inner)
    elif isinstance(value, str):
        yield value


def check_private(result, secrets):
    """Last look before saving: no ids, and none of the given secrets."""
    for text in strings(result):
        if UUID.search(text) or any(secret and secret in text for secret in secrets):
            raise PrivateData


def as_json(result):
    return json.dumps(result, ensure_ascii=True, indent=2, sort_keys=False) + "\n"


def size(number):
    for unit, step in (("TB", 1e12), ("GB", 1e9), ("MB", 1e6), ("KB", 1e3)):
        if number >= step:
            return ("%.1f %s" % (number / step, unit)).replace(".", ",")
    return "%d bytes" % number


def yes(value):
    return {True: "sí", False: "no", None: "no se sabe"}.get(value, str(value))


def cell(text):
    return re.sub(r"([\\`*_|<>\[\]])", r"\\\1", rules.printable(str(text))) or "—"


STATUS = {
    "read": "leída",
    "unmountable": "no se dejó leer: probablemente no se cerró bien",
    "not-readable": "este Mac no puede leer este formato",
    "not-locked": "no leída: la tarjeta no estaba protegida contra escritura",
    "pending": "no se llegó a leer",
}


# A protected card opens the same with the "not closed properly" mark or
# without it, and reading the mark itself needs a password.
CLOSED_WELL = {
    None: "no se sabe. Con la tarjeta protegida el Mac la abre igual, y mirar esa marca pide contraseña",
    "probably-not": "probablemente no: hay una partición que no se dejó abrir",
}


def markdown(result):
    lines = []
    add = lines.append
    checks = result["checks"]
    add("# Análisis de una tarjeta")
    add("")
    if checks.get("valid"):
        if checks.get("bytes_at_start"):
            add("**Resultado válido, con una duda.** Desde que el programa vio la tarjeta no se escribió nada en ella. Pero el "
                "contador del lector ya marcaba %d bytes en ese momento. Lo normal es que sean de otra tarjeta, y no se puede "
                "demostrar." % checks["bytes_at_start"])
        else:
            add("**Resultado válido.** No se escribió nada en la tarjeta (0 bytes).")
        if not checks.get("locked"):
            add("")
            add("**Solo tiene la lista de particiones:** la tarjeta no estaba protegida y no se abrió.")
    else:
        add("**ESTE RESULTADO NO ES VÁLIDO.** " + cell(checks.get("why") or "No se completaron las comprobaciones."))
    if "trial_passed" in result:
        add("")
        add("**La prueba del lector:** " + (
            "superada." if result["trial_passed"] else "no ha servido. " + cell(result.get("trial_why") or "")))
    add("")
    add("Léelo antes de compartirlo. No contiene nombres de juegos ni de partidas, ni números de serie.")
    add("")
    add("## La tarjeta")
    add("")
    for label, value in result["asked"].items():
        add("- %s: %s" % (cell(label), cell(value)))
    disk = result["disk"]
    add("- Tamaño real: %s" % size(disk.get("size", 0)))
    add("- Tabla de particiones: %s" % cell(disk.get("scheme")))
    add("- Extraíble: %s" % yes(disk.get("removable")))
    add("- Sistema: **%s**" % cell(rules.SYSTEM_LABELS.get(result.get("system"), "No se sabe")))
    if len(result.get("system_matches", [])) > 1:
        add("- Coincide con varios: %s" % ", ".join(cell(rules.SYSTEM_LABELS[m]) for m in result["system_matches"]))
    add("- Cada volumen tiene su propio identificador: %s" % yes(result.get("own_volume_ids")))
    add("- Comparte identificador con otra tarjeta de esta sesión: %s" % cell(result.get("shares_ids", "no comparado")))
    add("")
    add("| N.º | Nombre | Tipo | Tamaño | Formato | Volumen | Estado |")
    add("|---|---|---|---|---|---|---|")
    for part in result["partitions"]:
        add("| %s | %s | %s | %s | %s | %s | %s |" % (
            part["number"], cell(part["name"]), cell(part["type"]), size(part["size"]),
            cell(part.get("filesystem") or "desconocido"), cell(part["volume"]),
            STATUS.get(part.get("status"), "no se llegó a leer")))
    add("")
    add("## Comprobaciones")
    add("")
    add("- El Mac no la montó por su cuenta: %s" % yes(checks.get("not_mounted_by_mac")))
    add("- El interruptor LOCK funciona: %s" % yes(checks.get("locked")))
    add("- Se montó solo para leer: %s" % yes(checks.get("read_only")))
    add("- El programa que impide montarla siguió en marcha hasta el final: %s" % yes(checks.get("blocker_alive")))
    changed, start = checks.get("bytes_changed"), checks.get("bytes_at_start")
    add("- Bytes escritos: %s (contador al empezar: %s)" % (
        "no se pudo comprobar" if changed is None else changed, "no se pudo medir" if start is None else start))
    add("- ¿Se cerró bien la última vez que se usó?: %s" % CLOSED_WELL.get(result.get("closed_properly"), "no se sabe"))
    for volume in result["volumes"]:
        add("")
        add("## Partición %s" % volume["partition"])
        add("")
        if not volume["complete"]:
            add("**Lectura incompleta:** %d errores. Lo que falta no significa que la tarjeta esté vacía." % volume["errors"])
            add("")
        add("- Espacio libre: %s" % size(volume.get("free", 0)))
        add("- Carpeta de juegos: %s" % (cell(volume["games_folder"]) if volume.get("games_folder") else "no encontrada"))
        add("- Archivos: %d. Carpetas: %d. La carpeta mayor tiene %d elementos. Archivos de más de 4 GB: %d" % (
            volume["files"], volume["folders"], volume["largest_folder"], volume["over_4gb"]))
        add("- Segundos en listar: %s la primera vez, %s la segunda" % (
            volume.get("seconds_first", "—"), volume.get("seconds_second", "—")))
        add("- Otras carpetas, sin mirar dentro: %d" % volume["other_folders"])
        for save in volume["saves"]:
            add("- Partidas: carpeta %s%s, %d archivos" % (
                cell(save["folder"]), " dentro de los juegos" if save.get("inside") else "", save["files"]))
        add("- BIOS: %s" % ("no hay carpeta" if volume["bios_files"] is None else "%d archivos" % volume["bios_files"]))
        if volume["android"]:
            add("- Carpeta Android: sí (data: %s, obb: %s)" % (yes(volume["android"]["data"]), yes(volume["android"]["obb"])))
        if volume["es_de"]:
            add("- ES-DE: sí (imágenes: %s, listas de juegos: %s)" % (
                yes(volume["es_de"]["downloaded_media"]), volume["es_de"]["gamelists"] or 0))
        else:
            add("- ES-DE: no está en esta partición")
        add("- RetroArch: %s" % yes(volume["retroarch"]))
        if volume["small_files"]:
            add("- Archivos pequeños leídos: %s" % cell(json.dumps(volume["small_files"], ensure_ascii=False)))
        add("- Restos de un Mac: %s" % (cell(", ".join("%s: %d" % i for i in volume["mac_leftovers"].items())) if volume["mac_leftovers"] else "ninguno"))
        if volume["systems"]:
            add("")
            add("| Carpeta | Juegos | Extensiones | gamelist.xml | m3u / carpeta por juego / discos sueltos |")
            add("|---|---|---|---|---|")
            for system in volume["systems"]:
                discs = system.get("discs", {})
                add("| %s%s | %d | %s | %s | %d / %d / %d |" % (
                    cell(system["name"]), " (incompleta)" if system.get("incomplete") else "", system["games"],
                    cell(", ".join("%s: %d" % i for i in system.get("extensions", {}).items())),
                    "no" if system.get("gamelist_bytes") is None else size(system["gamelist_bytes"]),
                    discs.get("m3u", 0), discs.get("folder_per_game", 0), discs.get("loose", 0)))
        arts = [(system["name"], art) for system in volume["systems"] for art in system.get("art", [])]
        arts += [(art["where"], art) for art in volume.get("shared_art", [])]
        if arts:
            add("")
            add("| Imágenes de | Carpeta | Cuántas | Formato | Tamaño típico | Coinciden con un juego | Juegos con imagen |")
            add("|---|---|---|---|---|---|---|")
            for where, art in arts:
                add("| %s | %s | %d | %s | %s | %d %% | %d %% |" % (
                    cell(where), cell(art["folder"]), art["files"], cell(", ".join(sorted(art["formats"]))),
                    size(art["typical_bytes"]), art["match_percent"], art["games_with_art_percent"]))
            add("")
            add("El tamaño de las imágenes en píxeles no se midió: habría que abrirlas.")
    if result.get("answers"):
        add("")
        add("## Lo que contestó Miguel")
        add("")
        for question, answer in result["answers"].items():
            add("- %s: %s" % (cell(question), cell(answer)))
    return "\n".join(lines) + "\n"
