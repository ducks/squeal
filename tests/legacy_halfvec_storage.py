"""Recover frozen actual pre-migration stores with the current server."""
import hashlib
import json
import tarfile
import tempfile
import unittest
from pathlib import Path
from copy_cases import query, error_code
from extended_protocol_reference import Client
from storage import ROOT, Server

FIXTURES=ROOT/'tests/fixtures/legacy-halfvec'


def digest(path):
    with path.open('rb') as stream:return hashlib.file_digest(stream,'sha256').hexdigest()


class LegacyHalfvecTest(unittest.TestCase):
    def test_frozen_stores_preserve_identity_values_defaults_and_rollback(self):
        manifest=json.loads((FIXTURES/'manifest.json').read_text())
        self.assertTrue(manifest['producer_revision'].startswith('3c01f4c'))
        self.assertEqual(len(manifest['captures']),4)
        for capture in manifest['captures']:
            with self.subTest(capture=capture['name']),tempfile.TemporaryDirectory() as temporary:
                base=Path(temporary);root=base/'data';root.mkdir(mode=0o700)
                archive=FIXTURES/capture['archive']
                self.assertEqual(digest(archive),capture['archive_sha256'])
                with tarfile.open(archive,'r:gz') as tar:
                    members=tar.getmembers()
                    self.assertEqual({m.name for m in members},set(capture['files']))
                    for member in members:
                        path=Path(member.name)
                        self.assertTrue(member.isfile() and not path.is_absolute() and '..' not in path.parts)
                        self.assertEqual(member.size,capture['files'][member.name]['size'])
                    tar.extractall(root,filter='data')
                # Archives contain files only. Restore owner-only parent directories.
                for directory in root.rglob('*'):
                    if directory.is_dir(): directory.chmod(0o700)
                for name,record in capture['files'].items():
                    self.assertEqual(digest(root/name),record['sha256'])
                server=Server(root,base)
                try:
                    def ok(sql):
                        result=server.query(sql)
                        self.assertEqual(result.returncode,0,result.stderr)
                        return result.stdout
                    expected='1|[0,-0]\n2|[65504,-65504]\n3|\n4|[0,-0]\n'
                    self.assertEqual(ok('SELECT * FROM vectors ORDER BY id'),expected)
                    self.assertEqual(ok("SELECT oid,typinput::oid FROM pg_type WHERE typname='halfvec'"),'8000|8001\n')
                    self.assertEqual(ok("SELECT 'halfvec_in'::regproc::oid"),'8001\n')
                    self.assertEqual(ok("SELECT extname FROM pg_extension ORDER BY extname"),'hstore\npg_trgm\nunaccent\n')
                    client=Client(server.port)
                    try:
                        events=client.parse('SELECT $1 AS value',[8000])+client.describe('S')
                        events+=client.bind([bytes.fromhex('0002000000008000')],[1],[1])
                        events+=client.describe('P')+client.execute()+client.sync()
                        self.assertIsNone(error_code(events),events)
                        descriptions=[e for e in events if e['tag']=='T']
                        self.assertTrue(descriptions)
                        self.assertTrue(all(e['columns'][0]['oid']==8000 for e in descriptions))
                        self.assertEqual([e['value_hex'] for e in events if e['tag']=='D'],[['0002000000008000']])
                    finally:client.close()
                    ok('INSERT INTO vectors(id) VALUES(6)')
                    expected+='6|[-0,0]\n'
                    invalid=server.query("INSERT INTO vectors VALUES(7,'[1]')")
                    self.assertNotEqual(invalid.returncode,0)
                    self.assertIn('expected 2 dimensions, not 1',invalid.stderr)
                    server.kill();server=Server(root,base)
                    self.assertEqual(ok('SELECT * FROM vectors ORDER BY id'),expected)
                    self.assertEqual(ok("SELECT oid,typinput::oid FROM pg_type WHERE typname='halfvec'"),'8000|8001\n')
                finally:server.kill()
                self.assertEqual(digest(archive),capture['archive_sha256'])


if __name__=='__main__':unittest.main()
