"""Finds commits by the names that `tools/blitz.py update` takes."""

import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

from blitz import commit_of, git  # noqa: E402

PERSON = ("-c", "user.name=Test", "-c", "user.email=test@page.test", "-c", "commit.gpgsign=false")


def main() -> None:
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:

        def change(*arguments: str) -> str:
            return git("-C", folder, *PERSON, *arguments)

        change("init", "--quiet", "--initial-branch", "evolos")
        change("commit", "--quiet", "--allow-empty", "--message", "First")
        first = change("rev-parse", "HEAD")
        change("tag", "--no-sign", "plain")
        change("tag", "--no-sign", "--annotate", "--message", "Text", "with-text")
        change("commit", "--quiet", "--allow-empty", "--message", "Second")
        newest = change("rev-parse", "HEAD")

        assert change("rev-parse", "with-text") not in (first, newest)
        for name, commit in {None: newest, "plain": first, "with-text": first, first: first}.items():
            assert commit_of(folder, "evolos", name) == commit, name
        for branch, name in (("evolos", "missing"), ("evolos", first[:12]), ("missing", None)):
            try:
                commit_of(folder, branch, name)
            except SystemExit:
                continue
            raise AssertionError(f"{branch} and {name} name no commit")
    print("OK: finds the commit of a branch and of a tag.")


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, subprocess.CalledProcessError) as error:
        sys.exit(f"ERROR: {error!r}")
