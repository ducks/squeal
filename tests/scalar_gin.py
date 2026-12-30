"""Run the complete pinned PostgreSQL contrib/btree_gin schedule on fresh databases."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib

from storage import NORMAL, ROOT, Server
from transaction_timeout_reference import reference


def pin_sources(out):
    pin = tomllib.loads((ROOT / 'upstream.toml').read_text())['postgresql']
    archive = ROOT / '.cache' / (pin['source_directory'] + '.tar.bz2')
    with archive.open('rb') as stream:
        assert hashlib.file_digest(stream, 'sha256').hexdigest() == pin['source_sha256']
    prefix = pin['source_directory'] + '/contrib/btree_gin/'
    with tarfile.open(archive) as source:
        source.extractall(out, members=(m for m in source if m.name.startswith(prefix)), filter='data')
    src = out / prefix
    makefile = (src / 'Makefile').read_text().replace('\\\n', ' ')
    tests = re.search(r'^REGRESS = (.*)$', makefile, re.M)[1].split()
    assert len(set(tests)) == len(tests) == 30 and tests[0] == 'install_btree_gin'
    return src, tests, pin['source_sha256']


def regress(server, src, tests, out):
    base = ROOT / '.cache/reference'
    out.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC', HOME=str(out))
    command = [str(base / 'build/src/test/regress/pg_regress'),
               f'--bindir={base}/install/bin', f'--inputdir={src}', f'--outputdir={out}',
               '--host=127.0.0.1', f'--port={server.port}', '--user=tester', '--dbname=postgres',
               '--encoding=UTF8', '--use-existing', *tests]
    try:
        result = subprocess.run(command, cwd=out, env=env, text=True, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, timeout=120)
        print(result.stdout, flush=True)
        (out / 'run.log').write_text(result.stdout)
        assert result.returncode in (0, 1)
        status = re.findall(r'^(not ok|ok)\s+\d+\s+- (\w+)\s+', result.stdout, re.M)
        assert [name for _, name in status] == tests
        passed = [name for state, name in status if state == 'ok']
        assert (result.returncode == 0) == (passed == tests)
        for name in passed:
            assert (out / 'results' / (name + '.out')).read_bytes() == (
                src / 'expected' / (name + '.out')).read_bytes()
        return passed if tests[0] in passed else []
    finally:
        server.kill()


def main():
    out = Path(tempfile.mkdtemp(prefix='btree-gin-', dir=ROOT / 'evidence/runs'))
    print(out, flush=True)
    src, tests, checksum = pin_sources(out)
    ref = regress(reference(out), src, tests, out / 'reference')
    assert ref == tests
    binary = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else NORMAL
    passed = regress(Server(out / 'data', out, binary=binary), src, tests, out / 'squeal')
    report = dict(suite='contrib/btree_gin', source_sha256=checksum, tests=tests,
                  reference_passed=ref, squeal_passed=passed,
                  binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
    (out / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    print(f'Squeal btree_gin: {len(passed)}/{len(tests)}')


if __name__ == '__main__':
    main()
