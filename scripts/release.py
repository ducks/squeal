"""Build and smoke-test a Date-Ver source distribution from the committed tree."""
import hashlib
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from datetime import datetime
from pathlib import Path


def main():
    if subprocess.check_output(['git', 'status', '--porcelain']):
        sys.exit('Commit changes before packaging the release.')
    version = Path('VERSION').read_text().strip()
    if not re.fullmatch(r'[0-9]{8}(\.[1-9][0-9]*)?', version):
        sys.exit('Expected YYYYMMDD or YYYYMMDD.N in VERSION.')
    date, _, sequence = version.partition('.')
    stamp = datetime.strptime(date, '%Y%m%d').strftime('%Y-%m-%dT00:00:00Z')
    cargo = tomllib.loads(Path('Cargo.toml').read_text())
    if cargo['package']['version'] != f'{date}.{sequence or "0"}.0':
        sys.exit('Cargo package version disagrees with VERSION.')

    dist = Path('dist').resolve()
    dist.mkdir(exist_ok=True)
    name = f'squeal-{version}'
    with tempfile.TemporaryDirectory(dir=dist) as tmp:
        root = Path(tmp)
        archive = root / f'{name}-source.tar.gz'
        subprocess.run(['git', 'archive', '--format=tar.gz', f'--prefix={name}/',
                        f'--mtime={stamp}', '-o', archive, 'HEAD^{tree}'], check=True)
        with tarfile.open(archive) as source:
            source.extractall(root, filter='data')
        tree = root / name
        subprocess.run(['cargo', 'build', '--locked', '--release', '--bin', 'squeal',
                        '--target-dir', dist / 'build'], cwd=tree, check=True)
        binary = dist / 'build/release/squeal'
        if subprocess.check_output([binary, '--version'], text=True).strip() != f'squeal {version}':
            sys.exit('Unexpected release binary version.')
        sys.path.insert(0, str(tree / 'tests'))
        from extended_wire import row_values
        from storage import Server
        from wire_server import packet, until_ready
        server = Server(root / 'store', root, binary=binary)
        try:
            with server.client() as client:
                client.sendall(packet(b'Q', b'SELECT 42\0'))
                reply = until_ready(client)
                if ([tag for tag, _ in reply] != [b'T', b'D', b'C', b'Z']
                        or row_values(reply[1][1]) != [b'42']):
                    sys.exit(f'Unexpected release query result: {reply!r}')
        finally:
            server.kill()
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        checksum = f'{digest}  {archive.name}\n'
        archive.replace(dist / archive.name)
        (dist / f'{archive.name}.sha256').write_text(checksum)
        print(checksum, end='')


if __name__ == '__main__':
    main()
