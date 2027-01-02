#!/usr/bin/env bash
# Says what a run of ci.yml has to check, as outputs of its step.
#
#   scripts/ci/plan.sh EVENT        in CI, on the merge commit of the PR
#   scripts/ci/plan.sh --files      reads one path per line, to try it
#
# rust=docs   only documents changed: the tests that read them, on Linux
# rust=linux  only the web interface (and documents): all the tests, on Linux
# rust=all    anything else, and whenever it is not a pull request
# profile     the one of .config/nextest.toml: `pr`, or `default` (everything)
set -euo pipefail

cd "$(dirname "$0")/../.."

# A path that no rule knows asks for everything.
scope_of() {
  case "$1" in
    docs/* | .github/*.md) echo docs ;;
    src/* | public/* | locales/* | design/* | index.html | components.json | \
      package.json | pnpm-lock.yaml | pnpm-workspace.yaml | tsconfig.json | \
      vite.config.ts | tailwind.config.ts | postcss.config.js | \
      eslint.config.js) echo linux ;;
    */*) echo all ;;
    *.md) echo docs ;;
    *) echo all ;;
  esac
}

scope_of_all() {
  local path rust=docs any=
  while IFS= read -r path; do
    [[ -n "$path" ]] || continue
    any=1
    case "$(scope_of "$path")" in
      all) rust=all ;;
      linux) if [[ "$rust" == docs ]]; then rust=linux; fi ;;
    esac
  done
  echo "${any:+$rust}"
}

if [[ "${1:?the event, or --files}" == --files ]]; then
  scope_of_all
  exit
fi

rust=all
profile=default
if [[ "$1" == pull_request ]]; then
  profile='pr'
  # GitHub's merge of the PR into its base: the first parent is the base.
  if git rev-parse -q --verify 'HEAD^2' >/dev/null; then
    files="$(git -c core.quotePath=false diff --name-only --no-renames 'HEAD^1' HEAD)"
    rust="$(scope_of_all <<<"$files")"
    echo "$files"
  fi
fi
{
  echo "rust=${rust:-all}"
  echo "profile=$profile"
} | tee -a "${GITHUB_OUTPUT:-/dev/null}"
