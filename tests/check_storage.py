"""Durable CHECK definitions and row invariants across both WAL layouts."""
import shutil
import unittest
import storage
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases


class CheckStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    ok=storage.StorageTest.ok
    file=storage.StorageTest.file
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record

    def test_checks_recover_and_uncommitted_rows_disappear(self):
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,'CREATE TABLE checked (n int, CONSTRAINT positive CHECK (n>0))')
                    self.ok(server,'INSERT INTO checked VALUES (1),(NULL)')
                    client=Client(server.port);self.addCleanup(client.close)
                    success(copy_cases.query(client,'BEGIN'))
                    success(copy_cases.query(client,'INSERT INTO checked VALUES (2)'))
                    server.kill()
                    server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT n FROM checked ORDER BY n'),'1\n\n')
                    result=server.query('INSERT INTO checked VALUES (3),(-1)')
                    self.assertNotEqual(result.returncode,0)
                    self.assertIn('violates check constraint "positive"',result.stderr)
                    self.assertEqual(self.ok(server,'SELECT n FROM checked ORDER BY n'),'1\n\n')
                    self.ok(server,'INSERT INTO checked VALUES (4)')
                    server.kill()
                    server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT n FROM checked ORDER BY n'),'1\n4\n\n')
                    server.kill()

    def test_corrupt_checks_and_violating_rows_fail_before_serving(self):
        for checkpoint in [1,1000]:
            root=self.path/f'source-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,'CREATE TABLE checked (n int NOT NULL, CONSTRAINT positive CHECK (n>0))')
            self.ok(server,'INSERT INTO checked VALUES (1)')
            server.kill()
            filename='checkpoint' if checkpoint==1 else 'wal'
            corruptions=['false','missing>0','1','now() IS NOT NULL','true; DROP TABLE checked','row','collision','oversize']
            for index,change in enumerate(corruptions):
                corrupt=self.path/f'corrupt-{checkpoint}-{index}'
                shutil.copytree(root,corrupt)
                def mutate(catalog):
                    table=catalog['tables'].get('checked')
                    if not table:return
                    if change=='row':
                        for row in table['rows']:row[0]={'Integer':-1}
                    elif change=='collision':table['checks']['checked_n_not_null']='true'
                    elif change=='oversize':table['checks']['positive']=' '*8193+'true'
                    else:table['checks']['positive']=change
                self.rewrite_catalog_records(corrupt,filename,mutate)
                self.fails_startup(corrupt,'recover database')


if __name__=='__main__':unittest.main()
