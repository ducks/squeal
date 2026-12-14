"""Canonical integer ranges, typed defaults and fail-closed recovery."""
import shutil
import unittest
import storage
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases


class Int4RangeStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    ok=storage.StorageTest.ok
    file=storage.StorageTest.file
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record

    def test_canonical_rows_defaults_copy_and_rollback_recover(self):
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,"CREATE TABLE spans(id int, value int4range DEFAULT '(1,5]'::int4range)")
                    self.ok(server,'INSERT INTO spans(id) VALUES(1)')
                    self.ok(server,"INSERT INTO spans VALUES(2,'[2,2)'),(3,NULL),(4,'(,)')")
                    self.ok(server,"ALTER TABLE spans ALTER value SET DEFAULT '[10,10]'::int4range")
                    client=Client(server.port);self.addCleanup(client.close)
                    success(copy_cases.copy(client,'spans',b'5\t(10,13]\n'))
                    self.assertEqual(copy_cases.error_code(copy_cases.copy(client,'spans',b'6\t[1,3)\n7\tbroken\n')),'22P02')
                    expected='1|[2,6)\n2|empty\n3|\n4|(,)\n5|[11,14)\n'
                    self.assertEqual(self.ok(server,'SELECT * FROM spans ORDER BY id'),expected)
                    success(copy_cases.query(client,'BEGIN'))
                    success(copy_cases.query(client,'INSERT INTO spans(id) VALUES(6)'))
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM spans ORDER BY id'),expected)
                    self.ok(server,'INSERT INTO spans(id) VALUES(6)')
                    self.ok(server,"INSERT INTO spans VALUES(7,'[-2147483648,-2147483648]'),(8,'[2147483647,)')")
                    expected+='6|[10,11)\n7|[-2147483648,-2147483647)\n8|[2147483647,)\n'
                    self.assertEqual(self.ok(server,'SELECT * FROM spans ORDER BY id'),expected)
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM spans ORDER BY id'),expected)
                    server.kill()

    def test_malformed_noncanonical_rows_defaults_fail_before_serving(self):
        bad_values=[
            'broken','[1,3]','(1,3)','[3,1)','[1,1)',' empty ',
            '[2147483648,)','[1,2147483647]','[1,3)\x00',
            {'lower':1,'upper':3},[1,3],
        ]
        for checkpoint in [1,1000]:
            root=self.path/f'source-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,"CREATE TABLE spans(value int4range DEFAULT '[1,3)'::int4range)")
            self.ok(server,'INSERT INTO spans DEFAULT VALUES')
            server.kill()
            for target in ['row','default']:
                for index,value in enumerate(bad_values):
                    with self.subTest(checkpoint=checkpoint,target=target,value=value):
                        corrupt=self.path/f'corrupt-{checkpoint}-{target}-{index}'
                        shutil.copytree(root,corrupt)
                        def mutate(catalog):
                            table=catalog['tables'].get('spans')
                            if not table:return
                            if target=='default':table['defaults']['0']['value']={'Int4Range':value}
                            else:
                                for row in table['rows']:row[0]={'Int4Range':value}
                        self.rewrite_catalog_records(corrupt,'checkpoint' if checkpoint==1 else 'wal',mutate)
                        self.fails_startup(corrupt,'recover database')


if __name__=='__main__':unittest.main()
