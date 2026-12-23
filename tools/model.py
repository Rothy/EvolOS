"""Downloads the language model once and converts it for EvolOS."""

import hashlib
import subprocess
import sys
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import MODEL, ROOT, find_cargo, host_target  # noqa: E402

REPOSITORY = "https://huggingface.co/unsloth/Qwen3-1.7B-GGUF"
REVISION = "d7f544eead698dbd1f15126ef60b45a1e1933222"
FILE = "Qwen3-1.7B-Q4_K_M.gguf"
SHA_256 = "b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897"
TIMEOUT = 60
CHUNK = 1 << 20


def digest(path: Path) -> str:
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def download(target: Path) -> None:
    print(f"Downloading {FILE} from {REPOSITORY} (about 1.1 GB, Apache-2.0)")
    part = target.with_suffix(".part")
    url = f"{REPOSITORY}/resolve/{REVISION}/{FILE}"
    with urllib.request.urlopen(url, timeout=TIMEOUT) as source, part.open("wb") as file:
        total = int(source.headers.get("Content-Length", 0))
        done = 0
        while chunk := source.read(CHUNK):
            file.write(chunk)
            done += len(chunk)
            if total and done % (CHUNK * 32) == 0:
                print(f"  {done * 100 // total} %", flush=True)
    if digest(part) != SHA_256:
        part.unlink()
        sys.exit("The download is incomplete or not the expected file. Please try again.")
    part.replace(target)


def convert(source: Path, target: Path) -> None:
    """Converts a GGUF file. Works with other small Qwen3 and Llama models too."""
    part = target.with_suffix(".part")
    subprocess.run(
        [
            find_cargo(), "run", "--release", "--locked", "--package", "nrconvert", "--target", host_target(),
            "--", str(source), str(part),
        ],
        cwd=ROOT,
        check=True,
    )
    part.replace(target)


def main() -> None:
    if len(sys.argv) > 2:
        sys.exit("Usage: python tools/model.py [OTHER.gguf]")
    MODEL.parent.mkdir(exist_ok=True)
    if len(sys.argv) == 2:
        source = Path(sys.argv[1]).resolve()
    else:
        source = MODEL.parent / FILE
        if not source.exists():
            download(source)
        elif digest(source) != SHA_256:
            sys.exit(f"{source} is not the expected file. Delete it and try again.")
    convert(source, MODEL)
    print(f"The model is ready: {MODEL}")


if __name__ == "__main__":
    main()
