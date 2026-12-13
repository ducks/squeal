"""Wide rows survive checkpoints and both WAL layouts without truncation."""
import shutil
import unittest
import storage
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases


class WideStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    ok=storage.StorageTest.ok
    file=storage.StorageTest.file
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record

    def test_wide_recovery_and_atomic_constraints(self):
        cols=','.join(f'c{i} int DEFAULT {i+1}'+(' NOT NULL' if i==127 else '') for i in range(128))
        expected='|'.join(str(i+1) for i in range(128))+'\n'
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,f'CREATE TABLE wide ({cols}, CONSTRAINT positive CHECK(c127>0))')
                    self.ok(server,'INSERT INTO wide DEFAULT VALUES')
                    client=Client(server.port);self.addCleanup(client.close)
                    success(copy_cases.query(client,'BEGIN'))
                    success(copy_cases.query(client,'INSERT INTO wide DEFAULT VALUES'))
                    server.kill()
                    server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM wide'),expected)
                    self.assertNotEqual(server.query('INSERT INTO wide(c127) VALUES(1),(-1)').returncode,0)
                    self.assertEqual(self.ok(server,'SELECT * FROM wide'),expected)
                    self.ok(server,'INSERT INTO wide DEFAULT VALUES')
                    server.kill()
                    server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM wide'),expected*2)
                    server.kill()

    def test_valid_checksum_invalid_width_and_last_field_fail_closed(self):
        cols=','.join(f'c{i} int' for i in range(128))
        for checkpoint in [1,1000]:
            root=self.path/f'source-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,f'CREATE TABLE wide ({cols})')
            self.ok(server,'INSERT INTO wide(c127) VALUES(128)')
            server.kill()
            for change in ['width','short_row','wrong_type']:
                corrupt=self.path/f'corrupt-{checkpoint}-{change}'
                shutil.copytree(root,corrupt)
                def mutate(catalog):
                    table=catalog['tables'].get('wide')
                    if not table:return
                    if change=='width':
                        table['columns'].append({**table['columns'][-1],'name':'extra'})
                        for row in table['rows']:row.append('Null')
                    elif change=='short_row':
                        for row in table['rows']:row.pop()
                    else:
                        for row in table['rows']:row[-1]={'Text':'bad'}
                self.rewrite_catalog_records(corrupt,'checkpoint' if checkpoint==1 else 'wal',mutate)
                self.fails_startup(corrupt,'recover database')


if __name__=='__main__':unittest.main()
