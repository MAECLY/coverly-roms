"""Checks the two lists of tests that CI treats apart (run with python3 -I).

- The tests that a pull request runs only on Linux (.config/nextest.toml)
  exist, and have no code for one system.
- Every Rust test that reads a document of the repository is one of those that
  run when only documents change (DOCUMENTS below, and the `documents` job of
  ci.yml).
"""

import pathlib
import re
import sys
import tomllib

REPO = pathlib.Path(__file__).resolve().parents[2]
TESTS = {
    "coverly-core": REPO / "crates/coverly-core/tests",
    "coverly-cli": REPO / "crates/coverly-cli/tests",
    "coverly-roms": REPO / "src-tauri/tests",
}
DOCUMENTS = {"release_pipeline", "bundle_resources"}

ONE_SYSTEM = re.compile(r"cfg(?:_attr)?\([^\n]*\b(?:windows|unix|target_os|target_family)\b")
# A document by its path from the root: "README.md", "../../docs/x.md".
DOCUMENT = re.compile(r'"(?:\.\./)*(?:docs/[^"]*|docs|[A-Z][A-Z-]+(?:\.[a-z]{2})?\.md|LICENSES)"')
FROM_REPO = re.compile(r"CARGO_MANIFEST_DIR|include_(?:str|bytes)!")


def main() -> int:
    wrong = []
    config = tomllib.loads((REPO / ".config/nextest.toml").read_text("utf-8"))
    (only,) = config["profile"]["pr"]["overrides"]
    listed = re.findall(r"binary_id\(([\w-]+)::([\w-]+)\)", only["default-filter"])
    if not listed:
        wrong.append(".config/nextest.toml: the list of the tests for Linux alone is empty")
    for package, name in listed:
        path = TESTS[package] / f"{name}.rs"
        if not path.is_file():
            wrong.append(f"{path.relative_to(REPO)} is in the list and does not exist")
        elif ONE_SYSTEM.search(path.read_text("utf-8")):
            wrong.append(f"{path.relative_to(REPO)} has code for one system: it runs on all")

    ci = (REPO / ".github/workflows/ci.yml").read_text("utf-8")
    for name in sorted(DOCUMENTS):
        if f"--test {name}" not in ci:
            wrong.append(f"ci.yml does not run {name} when only documents change")
    for folder in [*TESTS.values(), *(p.with_name("src") for p in TESTS.values())]:
        for path in sorted(folder.rglob("*.rs")):
            text = path.read_text("utf-8")
            if path.stem in DOCUMENTS or not FROM_REPO.search(text):
                continue
            if found := DOCUMENT.search(text):
                wrong.append(
                    f"{path.relative_to(REPO)} names {found[0]}: if it reads that document, "
                    "add it to DOCUMENTS and to the documents job of ci.yml"
                )
    for line in wrong:
        print(f"::error::{line}")
    print(f"{len(listed)} test programs run only on Linux in a pull request")
    return bool(wrong)


sys.exit(main())
