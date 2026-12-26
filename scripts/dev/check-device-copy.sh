#!/usr/bin/env bash
# Try a copy to a card: copy, pull the card out halfway, go on, look at it in
# the console, and undo. Only on a spare card, never on the one of a console
# in use.
#
#   scripts/dev/check-device-copy.sh [--profile ID] CARD [GAMES]
#
# CARD already has the folders of a console. GAMES is a folder with games of
# yours in one folder for each system (gba/, psx/…), to see them in the
# console; without it, two invented files are copied that no console opens.
# With --profile, the format of the card; without it, it is asked if Coverly
# cannot tell. Coverly only adds files to the card, and at the end it takes them back.
# Everything else that it keeps goes to a temporary folder.
set -euo pipefail

profile=''
if [[ "${1:-}" == --profile ]]; then
  profile="${2:-}"
  shift "$(($# < 2 ? $# : 2))"
  if [[ -z "$profile" || "$profile" == -* ]]; then
    set --
  fi
fi
if [[ $# -lt 1 || $# -gt 2 || -z "$1" || "$1" == -* ]]; then
  echo 'Uso: scripts/dev/check-device-copy.sh [--profile FORMATO] TARJETA [CARPETA_CON_JUEGOS]' >&2
  exit 2
fi
for folder in "$@"; do
  if [[ ! -d "$folder" ]]; then
    echo "No es una carpeta: $folder" >&2
    exit 2
  fi
done
card="$(cd "$1" && pwd -P)"
case "$card" in
  / | "$HOME" | /Volumes)
    echo "Indica la carpeta de la tarjeta, no «${card}»." >&2
    exit 2
    ;;
esac

said_yes() { # said_yes <question>
  local answer
  read -r -p "$1 Escribe si: " answer
  case "$answer" in
    si | sí | Si | Sí | SI | SÍ) return 0 ;;
  esac
  return 1
}

cat <<'T'
Antes de empezar:
  - Usa una tarjeta de repuesto, con las carpetas de una consola. No la de una
    consola en uso: en esta prueba se saca mientras se escribe en ella.
  - Coverly solo añade archivos. No cambia ni borra nada de lo que haya, y al
    final quita lo que copió.
  - Si el ordenador ofrece inicializar o formatear algo, di que no.

T
if ! said_yes "¿Escribir en «${card}»?"; then
  echo 'No se ha escrito nada.'
  exit 1
fi

repo="$(cd "$(dirname "$0")/../.." && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/coverly-check-copy.XXXXXX")"
# Until something is copied there is nothing to undo.
done_with=yes
cleanup() {
  if [[ "$done_with" == yes ]]; then
    rm -rf "${tmp:?}"
  else
    echo
    echo "La copia no se ha deshecho. Lo necesario para hacerlo está en $tmp"
  fi
}
trap cleanup EXIT

echo 'Preparando Coverly…'
(cd "$repo" && cargo build --quiet --release -p coverly-cli)
coverly="$repo/target/release/coverly"
if [[ $# -eq 2 ]]; then
  games="$(cd "$2" && pwd -P)"
else
  games="$tmp/library"
  mkdir -p "$games/gba"
  head -c 300000 /dev/urandom >"$games/gba/Coverly prueba 1.gba"
  # Big enough to have time to pull the card out.
  head -c 1500000000 /dev/urandom >"$games/gba/Coverly prueba 2.gba"
fi

own=(--library-dir "$tmp/db" --data-dir "$tmp/data")
device() { "$coverly" device "$@" --library-dir "$tmp/db" --cache-dir "$tmp/cache"; }
copy() { # copy <options>: says also what it takes
  local since=$SECONDS out=0
  device sync "$id" --apply --same-as "$id" --data-dir "$tmp/data" "$@" || out=$?
  echo "   ($((SECONDS - since)) s)"
  return "$out"
}
# Names and sizes of what is on the card, but for what the computer puts.
there() {
  (cd "$card" && find . \( -name '.Spotlight-V100' -o -name '.fseventsd' -o -name '.Trashes' \
    -o -name 'System Volume Information' \) -prune -o -type f ! -name '._*' -print0 |
    xargs -0 ls -ln | awk '{ size = $5; $1 = $2 = $3 = $4 = $5 = $6 = $7 = $8 = ""; print size, $0 }' |
    LC_ALL=C sort)
}

"$coverly" library create --name Prueba --location "$games" --library-dir "$tmp/db" >/dev/null
"$coverly" library scan --library-dir "$tmp/db" >/dev/null
add() {
  if [[ -n "$profile" ]]; then
    set -- --profile "$profile"
  fi
  device add "$card" --name Prueba --json "$@" >"$tmp/add.json" 2>"$tmp/add.txt"
}
until add; do
  cat "$tmp/add.txt" >&2
  if ! grep -q 'choose one with --profile' "$tmp/add.txt"; then
    exit 1
  fi
  echo
  echo 'Hay que decir qué formato tiene la tarjeta. Arriba están los posibles.'
  read -r -p 'Escribe el identificador del suyo: ' profile
  if [[ -z "$profile" ]]; then
    echo 'No se ha escrito nada en la tarjeta.'
    exit 1
  fi
done
cat "$tmp/add.txt" >&2
id="$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["device"]["id"])' "$tmp/add.json")"
there >"$tmp/before"

echo
echo '1. Qué se copiaría'
device compare "$id" --same-as "$id" >/dev/null
device rules "$id" --games all >/dev/null
device sync "$id" --same-as "$id"

echo
done_with=no
echo '2. Sin decir que es esta tarjeta, no debe escribir nada'
if copy; then
  if diff <(there) "$tmp/before" >/dev/null; then
    done_with=yes
    echo 'No hay nada que copiar: arriba dice por qué.'
    exit 1
  fi
  echo 'Ha copiado sin preguntar. Anótalo: no debería.'
  exit 1
fi
if ! diff <(there) "$tmp/before" >/dev/null; then
  echo 'Ha escrito algo en la tarjeta. Anótalo: no debería.'
  exit 1
fi

echo
echo '3. Copiar, y sacar la tarjeta a mitad'
echo '   Cuando empiece, espera unos segundos y sácala sin expulsarla.'
read -r -p '   Pulsa Intro para empezar. '
if copy --yes-this-card; then
  echo 'Ha terminado sin que se sacara la tarjeta. Sigue igualmente.'
fi
job="$("$coverly" undo --list "${own[@]}" | awk '$2 == "device" { print $1; exit }')"
if [[ -z "$job" ]]; then
  done_with=yes
  echo 'No ha empezado ninguna copia: arriba dice por qué.'
  exit 1
fi
read -r -p '   Conecta la tarjeta otra vez y pulsa Intro. '
until [[ -d "$card" ]]; do
  read -r -p "   No está en «${card}». Conéctala y pulsa Intro. "
done

echo
echo '4. Continuar'
state="$("$coverly" undo --list "${own[@]}" | grep -F "$job")"
if [[ "$state" == *unfinished* ]]; then
  copy --yes-this-card --resume "$job"
fi
device compare "$id" --same-as "$id" --check >/dev/null
echo 'Juegos que están en los dos sitios, byte a byte:'
device compare "$id" --stored --status same

cat <<'T'

5. En la consola
  - Expulsa la tarjeta, ponla en la consola y enciéndela.
  - ¿Salen los juegos copiados? Si son tuyos, ¿se abren?
  - Apágala y vuelve a conectar la tarjeta aquí.
T
read -r -p '   Pulsa Intro para deshacer la copia. '

echo
echo '6. Deshacer'
if ! "$coverly" undo --job "$job" --same-as "$id" --yes-this-card "${own[@]}"; then
  echo
  echo 'No se ha podido deshacer. Lo que hay en la tarjeta y no estaba al principio:'
  diff "$tmp/before" <(there) | sed -n 's/^> /  /p'
  exit 1
fi
done_with=yes
if diff "$tmp/before" <(there); then
  echo 'La tarjeta tiene lo mismo que al principio.'
else
  echo 'Arriba, lo que cambió (con <, lo de antes; con >, lo de ahora). Puede ser de la consola.'
fi
