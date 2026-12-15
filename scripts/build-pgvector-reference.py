#!/usr/bin/env python3
"""Build pinned pgvector in a separate copy of the pinned PostgreSQL install."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PIN = tomllib.loads((ROOT / 'pgvector.toml').read_text())['pgvector']
BASE = ROOT / '.cache/pgvector-reference'
REFERENCE = ROOT / '.cache/reference'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def verify_files(base, files):
    for name, expected in files.items():
        path = base / name
        if not path.is_file() or digest(path) != expected:
            raise SystemExit(f'Reference checksum mismatch: {path}')


def main():
    original = json.loads((REFERENCE / 'manifest.json').read_text())
    verify_files(REFERENCE, original['files'])
    original_digest = digest(REFERENCE / 'manifest.json')
    archive = ROOT / '.cache' / f"pgvector-{PIN['version']}.tar.gz"
    if not archive.exists():
        subprocess.run(['curl', '-fL', '--retry', '2', PIN['source_url'],
                        '-o', str(archive)], check=True)
    if digest(archive) != PIN['source_sha256']:
        raise SystemExit('pgvector archive checksum mismatch')
    manifest = BASE / 'manifest.json'
    if manifest.exists():
        previous = json.loads(manifest.read_text())
        if previous['source_sha256'] != PIN['source_sha256'] or previous['postgres_manifest_sha256'] != original_digest:
            raise SystemExit('Existing pgvector reference uses different source pins')
        verify_files(BASE, previous['files'])
        print('Verified pgvector reference:', manifest, flush=True)
        return
    BASE.mkdir(exist_ok=True)
    install = BASE / 'install'
    if install.exists():
        raise SystemExit('Incomplete pgvector reference install exists; move it aside before retrying')
    shutil.copytree(REFERENCE / 'install', install)
    source = BASE / PIN['source_directory']
    if source.exists():
        raise SystemExit('Unverified pgvector source exists; move it aside before retrying')
    with tarfile.open(archive, 'r:gz') as tar:
        tar.extractall(BASE, filter='data')
    pg_config = install / 'bin/pg_config'
    # pg_config relocates paths relative to its executable, keeping install isolated.
    for option in ['--bindir', '--pkglibdir', '--sharedir', '--includedir-server', '--pgxs']:
        path = Path(subprocess.check_output([str(pg_config), option], text=True).strip())
        if not path.is_relative_to(install):
            raise SystemExit(f'Unsafe pg_config path for {option}: {path}')
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC')
    commands = [
        ['make', '-j2', f'PG_CONFIG={pg_config}', 'OPTFLAGS='],
        ['make', 'install', f'PG_CONFIG={pg_config}', 'OPTFLAGS='],
    ]
    with (BASE / 'build.log').open('w') as log:
        for command in commands:
            print('Running:', ' '.join(command), flush=True)
            log.write('COMMAND: ' + repr(command) + '\n')
            log.flush()
            subprocess.run(command, cwd=source, env=env, stdout=log,
                           stderr=subprocess.STDOUT, check=True)
    verify_files(REFERENCE, original['files'])
    if digest(REFERENCE / 'manifest.json') != original_digest:
        raise SystemExit('Original reference manifest changed during build')
    files = {str(path.relative_to(BASE)): digest(path)
             for path in sorted(install.rglob('*')) if path.is_file()}
    report = {
        'version': PIN['version'], 'source_sha256': PIN['source_sha256'],
        'postgres_version': original['version'],
        'postgres_manifest_sha256': original_digest,
        'original_reference_verified_unchanged': True,
        'commands': commands, 'files': files,
    }
    manifest.write_text(json.dumps(report, indent=2) + '\n')
    print('Built pgvector reference:', manifest, flush=True)


if __name__ == '__main__':
    main()
