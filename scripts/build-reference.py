#!/usr/bin/env python3
"""Build the pinned reference in an isolated, reproducible source tree."""
import hashlib
import json
import os
import shutil
import sys
import time
import subprocess
import tarfile
import tomllib
from pathlib import Path

root = Path(__file__).resolve().parent.parent
config = tomllib.loads((root / 'upstream.toml').read_text())['postgresql']
archive = root / '.cache' / f"postgresql-{config['version']}.tar.bz2"
with archive.open('rb') as stream:
    actual = hashlib.file_digest(stream, 'sha256').hexdigest()
if actual != config['source_sha256']:
    raise SystemExit('Reference archive checksum mismatch')
base = root / '.cache/reference'
manifest = base / 'manifest.json'
if manifest.exists():
    if '--rebuild' not in sys.argv:
        print('Reference already built. The runner verifies its manifest before each run.')
        raise SystemExit(0)
    manifest.unlink()
base.mkdir(exist_ok=True)
source = base / config['source_directory']
if not source.exists():
    with tarfile.open(archive, 'r:bz2') as tar:
        tar.extractall(base, filter='data')
build = base / 'build'
install = base / 'install'
if not (build / "configure").exists():
    if build.exists():
        build.rename(base / f"build-failed-{time.time_ns()}")
    shutil.copytree(source, build)
shell = shutil.which('sh')
if not shell:
    raise SystemExit('sh is required to build the reference tools')
commands = [
    [str(build / 'configure'), f'--prefix={install}', '--without-icu', '--without-readline'],
    ['make', f'SHELL={shell}', '-j2'],
    ['make', f'SHELL={shell}', 'install'],
    ['make', '-C', 'src/test/regress', 'clean'],
    ['make', f'SHELL={shell}', '-C', 'src/test/regress', '-j2'],
]
env = os.environ.copy()
for key in list(env):
    if key.startswith('PG'):
        del env[key]
env.update(LC_ALL='C', TZ='UTC')
with (base / 'build.log').open('w') as log:
    for command in commands:
        print('Running:', ' '.join(command), flush=True)
        log.write('COMMAND: '+repr(command)+'\n')
        log.flush()
        subprocess.run(command, cwd=build, env=env, stdout=log, stderr=subprocess.STDOUT, check=True)
files = {}
for directory in [install, source / 'src/test/regress', build / 'src/test/regress']:
    for path in sorted(directory.rglob('*')):
        if path.is_file():
            with path.open('rb') as stream:
                files[str(path.relative_to(base))] = hashlib.file_digest(stream, 'sha256').hexdigest()
metadata = {
    'version': config['version'], 'source_sha256': actual,
    'source': str(source.relative_to(base)), 'commands': commands,
    'cc_version': subprocess.check_output(['cc','--version'], text=True).splitlines()[0],
    'rust_version': subprocess.check_output(['rustc','--version'], text=True).strip(),
    'platform': subprocess.check_output(['uname','-sm'], text=True).strip(),
    'path': env['PATH'], 'files': files,
}
manifest.write_text(json.dumps(metadata, indent=2)+'\n')
print('Built reference:', manifest, flush=True)
