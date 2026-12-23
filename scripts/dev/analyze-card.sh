#!/bin/bash
# Look at the card of a handheld without writing a single byte on it, and
# keep what was found in ~/Coverly-analisis-de-tarjetas. macOS only.
#
#   scripts/dev/analyze-card.sh
#
# It takes no options: it asks everything, in Spanish, one step at a time.
# How it works and how it is tested: scripts/dev/analyze-card/README.md
set -euo pipefail

stop() {
  printf '%s\n' "$1" 'NO metas la tarjeta en el ordenador.' >&2
  exit 1
}

if [[ $# -gt 0 ]]; then
  case "$1" in
    -h | --help)
      sed -n '2,8s/^# \{0,1\}//p' "$0"
      exit 0
      ;;
    *) stop 'Este programa no admite opciones. Ejecútalo sin nada detrás.' ;;
  esac
fi

[[ "$(/usr/bin/uname)" == Darwin ]] || stop 'Este programa solo funciona en un Mac.'
[[ "$(/usr/bin/id -u)" != 0 ]] || stop 'No lo ejecutes con sudo: no hace falta y es más peligroso.'
[[ -t 0 && -t 1 ]] || stop 'Ábrelo en una ventana de Terminal: necesita hacerte preguntas.'

# Without the developer tools, /usr/bin/swiftc and /usr/bin/python3 only open
# a window that offers to install them.
if ! /usr/bin/xcode-select -p >/dev/null 2>&1 ||
  ! /usr/bin/xcrun --find swiftc >/dev/null 2>&1 ||
  ! /usr/bin/xcrun --find python3 >/dev/null 2>&1; then
  stop 'Faltan las herramientas de desarrollo de Apple (swiftc y python3). Sin ellas no puedo impedir que el Mac escriba en la tarjeta.'
fi

here="$(cd "$(dirname "$0")" && pwd -P)"
exec /usr/bin/env -i HOME="$HOME" TMPDIR="${TMPDIR:-/tmp}" TERM="${TERM:-dumb}" \
  PATH=/usr/bin:/bin:/usr/sbin:/sbin LC_ALL=en_US.UTF-8 \
  /usr/bin/python3 -I -B -X utf8 "$here/analyze-card/run.py"
