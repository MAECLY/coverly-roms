#!/usr/bin/env bash
# Try «Dispositivos» on a card: is it recognised, how many games it has and
# how long two reads take. Coverly writes nothing in it.
#
#   scripts/dev/check-device.sh FOLDER
#
# FOLDER is the card, or a copy of it. Everything Coverly keeps goes to a
# temporary folder that is deleted at the end: your library is not opened.
set -euo pipefail

if [[ $# -ne 1 || -z "$1" ]]; then
  echo 'Uso: scripts/dev/check-device.sh CARPETA_DE_LA_TARJETA' >&2
  exit 2
fi
if [[ ! -d "$1" ]]; then
  echo "No es una carpeta: $1" >&2
  exit 2
fi
card="$(cd "$1" && pwd -P)"
case "$card" in
  / | "$HOME" | /Volumes)
    echo "Indica la carpeta de la tarjeta, no «${card}»." >&2
    exit 2
    ;;
esac

cat <<'T'
Antes de empezar:
  - Coverly no escribe nada en la tarjeta, pero un Mac sí: al conectarla crea
    en ella archivos ocultos, antes de que se abra ningún programa.
  - Usa primero una tarjeta de repuesto, no la de una consola.
  - Si el ordenador ofrece inicializar o formatear algo, di que no.

T
read -r -p "¿Leer «${card}»? Escribe si: " yes
case "$yes" in
  si | sí | Si | Sí | SI | SÍ) ;;
  *)
    echo 'No se ha leído nada.'
    exit 1
    ;;
esac

repo="$(cd "$(dirname "$0")/../.." && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/coverly-check-device.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

echo 'Preparando Coverly…'
(cd "$repo" && cargo build --quiet --release -p coverly-cli)
coverly="$repo/target/release/coverly"

# A library of one invented game, only to have something to compare with.
mkdir -p "$tmp/library/gba"
printf 'coverly check-device\n' >"$tmp/library/gba/Coverly check.gba"
"$coverly" library create --name Prueba --location "$tmp/library" --library-dir "$tmp/db" >/dev/null
"$coverly" library scan --library-dir "$tmp/db" >/dev/null

device() { "$coverly" device "$@" --library-dir "$tmp/db" --cache-dir "$tmp/cache"; }
field() { # field <python expression over v> <file>
  python3 -I -c 'import json, sys; v = json.load(open(sys.argv[2])); print(eval(sys.argv[1]))' "$1" "$2"
}

echo
echo '1. ¿Qué es?'
if ! device add "$card" --name Prueba --json >"$tmp/add.json"; then
  echo
  echo 'Coverly no la ha añadido: arriba dice por qué. Si no sabe qué usa la consola,'
  read -r -p 'escribe uno de los que propone (vacío para terminar): ' profile
  [[ -n "$profile" ]] || exit 1
  device add "$card" --name Prueba --profile "$profile" --json >"$tmp/add.json"
fi
id="$(field 'v["device"]["id"]' "$tmp/add.json")"
device list

# The first read may ask which card it is: here there is only this one.
echo '2. Primera lectura (abre un poco de cada juego)'
time device compare "$id" --same-as "$id" --json >"$tmp/first.json"
echo
echo '3. Segunda lectura (no debería preguntar, y tardar mucho menos)'
known=yes
time device compare "$id" --json >"$tmp/second.json" || known=no
if [[ "$known" == no ]]; then
  echo 'No la ha reconocido sin preguntar. Anótalo: arriba dice por qué.'
  exit 1
fi

echo
echo '4. Lo que ha encontrado'
python3 -I - "$tmp/second.json" <<'P'
import collections, json, sys

v = json.load(open(sys.argv[1]))
mine = [r for r in v["rows"] if r["device"]]
print(f"{len(mine)} juegos")
for system, n in sorted(collections.Counter(r["system_id"] for r in mine).items()):
    print(f"  {system}: {n}")
cut = [r["device"]["title"] for r in mine if r["device"]["incomplete"]]
if cut:
    print(f"Parecen incompletos: {len(cut)}")
    for title in cut[:20]:
        print(f"  {title}")
if v["unknown_folders"]:
    print("Carpetas que no reconoce: " + ", ".join(v["unknown_folders"]))
P
cat <<'T'

Comprueba:
  - ¿El sistema de la consola y el número de juegos son los que esperabas?
  - Saca la tarjeta, conéctala otra vez y repite: ¿sale lo mismo?
T
