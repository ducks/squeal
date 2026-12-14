"""Durable typed vectors, defaults and malformed persisted payloads."""
import shutil
import unittest
import storage
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases


class TsVectorStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    ok=storage.StorageTest.ok
    file=storage.StorageTest.file
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record

    def test_rows_defaults_and_rollback_recover(self):
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,"CREATE TABLE docs (id int, v tsvector DEFAULT 'dog:2 cat:1A'::tsvector)")
                    self.ok(server,'INSERT INTO docs(id) VALUES(1)')
                    self.ok(server,"ALTER TABLE docs ALTER v SET DEFAULT 'cat:3B,2 cat:3A'::tsvector")
                    self.ok(server,"INSERT INTO docs VALUES(2,''),(3,NULL)")
                    expected=self.ok(server,'SELECT * FROM docs ORDER BY id')
                    client=Client(server.port);self.addCleanup(client.close)
                    success(copy_cases.query(client,'BEGIN'))
                    success(copy_cases.query(client,'INSERT INTO docs(id) VALUES(4)'))
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM docs ORDER BY id'),expected)
                    self.ok(server,'INSERT INTO docs(id) VALUES(4)')
                    self.assertEqual(self.ok(server,'SELECT v FROM docs WHERE id=4'),"'cat':2,3A\n")
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT v FROM docs WHERE id=4'),"'cat':2,3A\n")
                    server.kill()

    def test_corrupt_rows_and_defaults_fail_before_serving(self):
        for checkpoint in [1,1000]:
            root=self.path/f'source-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,"CREATE TABLE docs(v tsvector DEFAULT 'cat:1A'::tsvector)")
            self.ok(server,'INSERT INTO docs DEFAULT VALUES')
            server.kill()
            for target in ['row','default']:
                for index,value in enumerate(["'cat':0", "'cat':2,1", "'b' 'a'", "'x' '*" , 'x'*65537, {'word':'cat'}]):
                    corrupt=self.path/f'corrupt-{checkpoint}-{target}-{index}'
                    shutil.copytree(root,corrupt)
                    def mutate(catalog):
                        table=catalog['tables'].get('docs')
                        if not table:return
                        if target=='default':table['defaults']['0']['value']={'TsVector':value}
                        else:
                            for row in table['rows']:row[0]={'TsVector':value}
                    self.rewrite_catalog_records(corrupt,'checkpoint' if checkpoint==1 else 'wal',mutate)
                    self.fails_startup(corrupt,'recover database')


if __name__=='__main__':unittest.main()
