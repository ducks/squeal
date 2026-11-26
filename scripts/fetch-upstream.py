#!/usr/bin/env python3
"""Fetch the pinned reference source, without building or running it."""
import hashlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from pathlib import Path


def verify(path, expected):
    with path.open("rb") as stream:
        actual = hashlib.file_digest(stream, "sha256").hexdigest()
    if actual != expected:
        raise ValueError(f"Checksum mismatch for {path}: {actual}")


def fetch(root):
    config = tomllib.loads((root / "upstream.toml").read_text())["postgresql"]
    cache = root / ".cache"
    cache.mkdir(exist_ok=True)
    archive = cache / f"postgresql-{config['version']}.tar.bz2"
    if not archive.exists():
        with tempfile.TemporaryDirectory(dir=cache) as temporary:
            download = Path(temporary) / "source.tar.bz2"
            subprocess.run([
                "curl", "--fail", "--location", "--show-error", "--silent",
                "--connect-timeout", "15", "--max-time", "180",
                config["source_url"], "--output", str(download),
            ], check=True)
            verify(download, config["source_sha256"])
            download.replace(archive)
    verify(archive, config["source_sha256"])
    destination = cache / config["source_directory"]
    if destination.exists():
        print(f"Archive verified. Existing extraction retained: {destination}")
        print("This does not certify an existing extraction is unmodified; scored runs must verify their input files.")
        return
    with tempfile.TemporaryDirectory(dir=cache) as temporary:
        with tarfile.open(archive, "r:bz2") as source:
            source.extractall(temporary, filter="data")
        extracted = Path(temporary) / config["source_directory"]
        if not (extracted / "COPYRIGHT").is_file():
            raise ValueError("Archive lacks the expected PostgreSQL source root")
        shutil.move(str(extracted), destination)
    print(f"Verified source extracted to {destination}")


if __name__ == "__main__":
    try:
        fetch(Path(__file__).resolve().parent.parent)
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError, tarfile.TarError) as error:
        print(f"Source fetch failed: {error}", file=sys.stderr)
        sys.exit(1)
