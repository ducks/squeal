"""One-time capture from the pinned pre-migration producer, never a test setup."""
import gzip
import hashlib
import json
import shutil
import subprocess
import tarfile
import tempfile
from pathlib import Path
from copy_cases import copy, error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server, NORMAL

DEST = ROOT / 'tests/fixtures/legacy-halfvec'
PRODUCER = '3c01f4c'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def capture():
    revision = subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip()
    assert revision.startswith(PRODUCER), 'capture requires the pinned pre-migration checkout'
    assert not subprocess.check_output(['git','diff','HEAD','--','src','Cargo.toml','Cargo.lock'],cwd=ROOT), 'producer sources changed'
    assert not DEST.exists(), 'legacy fixtures are immutable; choose a new fixture version'
    DEST.mkdir(parents=True)
    report = {'producer_revision':revision,'binary_sha256':digest(NORMAL),'captures':[]}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base=Path(temporary)
        binary=base/'producer';shutil.copy2(NORMAL,binary)
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                name=f'{layout}-{checkpoint}'
                root=base/name
                server=Server(root,base,binary=binary,layout=layout,checkpoint=checkpoint)
                client=Client(server.port)
                statements=[]
                try:
                    def ok(sql):
                        events=query(client,sql)
                        assert error_code(events) is None,(sql,events)
                        statements.append(sql)
                    ok('CREATE EXTENSION hstore')
                    ok('CREATE EXTENSION pg_trgm')
                    ok('CREATE EXTENSION unaccent')
                    ok("CREATE TABLE vectors(id int,value halfvec(2) DEFAULT '[0,-0]'::halfvec)")
                    ok('INSERT INTO vectors(id) VALUES(1)')
                    ok("INSERT INTO vectors VALUES(2,'[65519,-65519]'),(3,NULL)")
                    ok("ALTER TABLE vectors ALTER value SET DEFAULT '[-0,0]'::halfvec")
                    payload=b'4\t[1e-100,-1e-100]\n'
                    events=copy(client,'vectors',payload)
                    assert error_code(events) is None,events
                    ok('BEGIN')
                    ok('INSERT INTO vectors(id) VALUES(5)')
                    server.kill()
                finally:
                    client.close();server.kill()
                files={str(p.relative_to(root)):{'sha256':digest(p),'size':p.stat().st_size}
                       for p in sorted(root.rglob('*')) if p.is_file()}
                archive=DEST/f'{name}.tar.gz'
                with archive.open('wb') as output:
                    with gzip.GzipFile(fileobj=output,mode='wb',filename='',mtime=0) as compressed:
                        with tarfile.open(fileobj=compressed,mode='w|') as tar:
                            for relative in files:
                                path=root/relative
                                info=tar.gettarinfo(str(path),arcname=relative)
                                info.uid=info.gid=0;info.uname=info.gname='';info.mtime=0
                                with path.open('rb') as stream:tar.addfile(info,stream)
                report['captures'].append({'name':name,'layout':layout,'checkpoint':checkpoint,
                                           'archive':archive.name,'archive_sha256':digest(archive),
                                           'files':files,'statements':statements,'copy_hex':payload.hex(),
                                           'termination':'SIGKILL with transaction open'})
    (DEST/'manifest.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps({'fixtures':len(report['captures']),'compressed_bytes':sum(p.stat().st_size for p in DEST.glob('*.gz'))}))


if __name__=='__main__':capture()
