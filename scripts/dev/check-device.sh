#!/usr/bin/env bash
# Try «Dispositivos» on a card: is it recognised, how many games it has and
# how long two reads take. Coverly writes nothing in it, unless it is asked to
# try its own file.
#
#   scripts/dev/check-device.sh FOLDER [--ficha]
#
# With --ficha it also writes the folder .coverly on the card, reads the card
# as a second computer would, and asks whether to delete it. Only on a spare
# card, never on the one of a console in use.
#
# FOLDER is the card, or a copy of it. Everything Coverly keeps goes to a
# temporary folder that is deleted at the end: your library is not opened.
set -euo pipefail

own=no
if [[ $# -eq 2 && "$2" == --ficha ]]; then
  own=yes
  set -- "$1"
fi
if [[ $# -ne 1 || -z "$1" || "$1" == -* ]]; then
  echo 'Uso: scripts/dev/check-device.sh CARPETA_DE_LA_TARJETA [--ficha]' >&2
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

echo 'Antes de empezar:'
if [[ "$own" == yes ]]; then
  cat <<'T'
  - Con --ficha, Coverly escribe en la tarjeta la carpeta .coverly, de 4 MB
    como mucho: card.coverly, index-a.coverly e index-b.coverly. Nada más.
  - Un Mac escribe también lo suyo: al conectarla crea en ella archivos
    ocultos, antes de que se abra ningún programa.
T
else
  cat <<'T'
  - Coverly no escribe nada en la tarjeta, pero un Mac sí: al conectarla crea
    en ella archivos ocultos, antes de que se abra ningún programa.
T
fi
cat <<'T'
  - Usa primero una tarjeta de repuesto, no la de una consola.
  - Si el ordenador ofrece inicializar o formatear algo, di que no.

T
said_yes() { # said_yes <question>
  local answer
  read -r -p "$1 Escribe si: " answer
  case "$answer" in
    si | sí | Si | Sí | SI | SÍ) return 0 ;;
  esac
  return 1
}
what='Leer'
[[ "$own" == yes ]] && what='Leer y escribir en'
if ! said_yes "¿${what} «${card}»?"; then
  echo 'No se ha leído ni escrito nada.'
  exit 1
fi

repo="$(cd "$(dirname "$0")/../.." && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/coverly-check-device.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

echo 'Preparando Coverly…'
(cd "$repo" && cargo build --quiet --release -p coverly-cli)
coverly="$repo/target/release/coverly"

# A library of one invented game, only to have something to compare with.
mkdir -p "$tmp/library/gba"
printf 'coverly check-device\n' >"$tmp/library/gba/Coverly check.gba"
computer() { # computer <name>: a library of its own, as another computer has
  db="$tmp/$1" cache="$tmp/$1-cache"
  "$coverly" library create --name Prueba --location "$tmp/library" --library-dir "$db" >/dev/null
  "$coverly" library scan --library-dir "$db" >/dev/null
}
computer first

device() { "$coverly" device "$@" --library-dir "$db" --cache-dir "$cache"; }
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
profile="$(field 'v["device"]["profile_id"]' "$tmp/add.json")"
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
[[ "$own" == yes ]] || exit 0

echo
echo '5. Escribir la ficha'
time device card-file "$id" --create --apply --same-as "$id"
ls -la "$card/.coverly"

echo
echo '6. Otro ordenador lee la tarjeta por primera vez'
echo '   (con la ficha; compara el tiempo con el de la primera lectura, en el punto 2)'
computer second
device add "$card" --name Otra --profile "$profile" --json >"$tmp/other.json"
other="$(field 'v["device"]["id"]' "$tmp/other.json")"
time device compare "$other" --same-as "$other" --json >"$tmp/third.json"
echo "$(field 'len([r for r in v["rows"] if r["device"]])' "$tmp/third.json") juegos"

cat <<'T'

Ahora puedes dejar la ficha en la tarjeta, para probarla en la consola, o
borrarla ya.
T
if said_yes '¿Borrar la ficha?'; then
  db="$tmp/first" cache="$tmp/first-cache"
  device card-file "$id" --delete --apply
else
  cat <<'T'
Se queda en la carpeta .coverly de la tarjeta. En la consola, mira:
  - ¿Aparece .coverly en alguna lista de sistemas o de juegos?
  - Apágala y enciéndela: ¿sigue la carpeta al volver a conectarla aquí?
Para quitarla, borra a mano la carpeta .coverly.
T
fi
