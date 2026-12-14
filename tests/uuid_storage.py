"""Durable UUID bits, canonical typed defaults and fail-closed stored payloads."""
import shutil
import unittest
import storage
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases

FIRST='00112233-4455-6677-8899-aabbccddeeff'
SECOND='ffeeddcc-bbaa-9988-7766-554433221100'
ZERO='00000000-0000-0000-0000-000000000000'
ONES='ffffffff-ffff-ffff-ffff-ffffffffffff'


class UuidStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    ok=storage.StorageTest.ok
    file=storage.StorageTest.file
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record

    def test_rows_typed_defaults_copy_and_rollback_recover(self):
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,f"CREATE TABLE ids (id int, value uuid DEFAULT '{FIRST.upper()}'::uuid)")
                    self.ok(server,'INSERT INTO ids(id) VALUES(1)')
                    self.ok(server,f"ALTER TABLE ids ALTER value SET DEFAULT '{{{SECOND.upper()}}}'::uuid")
                    self.ok(server,f"INSERT INTO ids VALUES(2,'{ZERO}'),(3,NULL)")
                    client=Client(server.port);self.addCleanup(client.close)
                    success(copy_cases.copy(client,'ids',f'4\t{ONES}\n'.encode()))
                    self.assertEqual(copy_cases.error_code(copy_cases.copy(client,'ids',f'5\t{FIRST}\n6\tnot-a-uuid\n'.encode())),'22P02')
                    expected=f'1|{FIRST}\n2|{ZERO}\n3|\n4|{ONES}\n'
                    self.assertEqual(self.ok(server,'SELECT * FROM ids ORDER BY id'),expected)
                    success(copy_cases.query(client,'BEGIN'))
                    success(copy_cases.query(client,'INSERT INTO ids(id) VALUES(5)'))
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM ids ORDER BY id'),expected)
                    self.ok(server,'INSERT INTO ids(id) VALUES(5)')
                    self.assertEqual(self.ok(server,'SELECT value FROM ids WHERE id=5'),SECOND+'\n')
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM ids ORDER BY id'),expected+f'5|{SECOND}\n')
                    server.kill()

    def test_malformed_and_noncanonical_rows_defaults_fail_before_serving(self):
        bad_values=[
            'not-a-uuid', FIRST[:-1], FIRST+'0', FIRST.upper(),
            FIRST.replace('-',''), '{'+FIRST+'}',
            '00112233-4455-6677-8899-aabbccddee\x00f',
            {'bytes':[0]*16}, [0]*16,
        ]
        for checkpoint in [1,1000]:
            root=self.path/f'source-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,f"CREATE TABLE ids(value uuid DEFAULT '{FIRST}'::uuid)")
            self.ok(server,'INSERT INTO ids DEFAULT VALUES')
            server.kill()
            for target in ['row','default']:
                for index,value in enumerate(bad_values):
                    with self.subTest(checkpoint=checkpoint,target=target,value=value):
                        corrupt=self.path/f'corrupt-{checkpoint}-{target}-{index}'
                        shutil.copytree(root,corrupt)
                        def mutate(catalog):
                            table=catalog['tables'].get('ids')
                            if not table:return
                            if target=='default':table['defaults']['0']['value']={'Uuid':value}
                            else:
                                for row in table['rows']:row[0]={'Uuid':value}
                        self.rewrite_catalog_records(corrupt,'checkpoint' if checkpoint==1 else 'wal',mutate)
                        self.fails_startup(corrupt,'recover database')


if __name__=='__main__':unittest.main()
