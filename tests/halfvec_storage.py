"""Halfvec bit preservation, typmod enforcement and fail-closed recovery."""
import shutil
import unittest

import copy_cases
from extended_protocol_reference import Client
from sequence_default_cases import success
import storage


class HalfvecStorageTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    fails_startup = storage.StorageTest.fails_startup
    rewrite_catalog_records = storage.StorageTest.rewrite_catalog_records
    catalog_records = storage.StorageTest.catalog_records
    record = storage.StorageTest.record

    def test_explicit_type_identity_corruption_fails_before_serving(self):
        for checkpoint in [1, 1000]:
            root = self.path / f'identity-{checkpoint}'
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE EXTENSION vector')
            self.ok(server, "CREATE TABLE vectors(value halfvec(2) DEFAULT '[1,2]'::halfvec)")
            self.ok(server, 'INSERT INTO vectors DEFAULT VALUES')
            server.kill()
            for target in ['column', 'default']:
                with self.subTest(checkpoint=checkpoint, target=target):
                    corrupt = self.path / f'bad-identity-{checkpoint}-{target}'
                    shutil.copytree(root, corrupt)
                    changed = []
                    def mutate(catalog):
                        table = catalog['tables'].get('vectors')
                        if not table: return
                        ty = table['columns'][0]['ty'] if target == 'column' else table['defaults']['0']['ty']
                        self.assertEqual(ty['Halfvec']['oid'], catalog['enums']['vector']['Installed']['halfvec_oid'])
                        ty['Halfvec']['oid'] = 4294967295
                        changed.append(True)
                    self.rewrite_catalog_records(corrupt, 'checkpoint' if checkpoint == 1 else 'wal', mutate)
                    self.assertTrue(changed)
                    self.fails_startup(corrupt, 'recover database')

    def test_rows_typed_defaults_copy_and_rollback_recover(self):
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.ok(server, 'CREATE EXTENSION vector')
                    self.ok(server, "CREATE TABLE vectors(id int,value halfvec(2) DEFAULT '[1.23456,-0]'::halfvec)")
                    self.ok(server, 'INSERT INTO vectors(id) VALUES(1)')
                    self.ok(server, "INSERT INTO vectors VALUES(2,'[65519,-65519]'),(3,NULL)")
                    self.ok(server, "ALTER TABLE vectors ALTER value SET DEFAULT '[4,5]'::halfvec")
                    client = Client(server.port)
                    self.addCleanup(client.close)
                    success(copy_cases.copy(client, 'vectors', b'4\t[1e-100,-1e-100]\n'))
                    self.assertEqual(copy_cases.error_code(copy_cases.copy(client, 'vectors', b'5\t[1,2]\n6\t[1]\n')), '22000')
                    expected = '1|[1.234375,-0]\n2|[65504,-65504]\n3|\n4|[0,-0]\n'
                    self.assertEqual(self.ok(server, 'SELECT * FROM vectors ORDER BY id'), expected)
                    success(copy_cases.query(client, 'BEGIN'))
                    success(copy_cases.query(client, 'INSERT INTO vectors(id) VALUES(5)'))
                    server.kill()
                    server = self.start(root)
                    self.assertEqual(self.ok(server, 'SELECT * FROM vectors ORDER BY id'), expected)
                    self.ok(server, 'INSERT INTO vectors(id) VALUES(5)')
                    expected += '5|[4,5]\n'
                    self.assertEqual(self.ok(server, 'SELECT * FROM vectors ORDER BY id'), expected)
                    invalid = server.query("INSERT INTO vectors VALUES(6,'[1]')")
                    self.assertNotEqual(invalid.returncode, 0)
                    self.assertIn('expected 2 dimensions, not 1', invalid.stderr)
                    server.kill()
                    server = self.start(root)
                    self.assertEqual(self.ok(server, 'SELECT * FROM vectors ORDER BY id'), expected)
                    server.kill()

    def test_invalid_bits_dimensions_and_shape_fail_before_serving(self):
        bad_values = [[], [0x7c00], [0xfc00], [0x7e00], [0xffff],
                      [-1], [65536], [1.5], [False], [0] * 16001,
                      '[1,2]', {'bits': [0x3c00, 0x4000]}]
        for checkpoint in [1, 1000]:
            root = self.path / f'values-{checkpoint}'
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE EXTENSION vector')
            self.ok(server, "CREATE TABLE vectors(value halfvec DEFAULT '[1,2]'::halfvec)")
            self.ok(server, 'INSERT INTO vectors DEFAULT VALUES')
            server.kill()
            for target in ['row', 'default']:
                for index, value in enumerate(bad_values):
                    with self.subTest(checkpoint=checkpoint, target=target, index=index):
                        corrupt = self.path / f'bad-value-{checkpoint}-{target}-{index}'
                        shutil.copytree(root, corrupt)
                        def mutate(catalog):
                            table = catalog['tables'].get('vectors')
                            if not table:
                                return
                            if target == 'default':
                                table['defaults']['0']['value'] = {'Halfvec': value}
                            else:
                                for row in table['rows']:
                                    row[0] = {'Halfvec': value}
                        self.rewrite_catalog_records(corrupt, 'checkpoint' if checkpoint == 1 else 'wal', mutate)
                        self.fails_startup(corrupt, 'recover database')

    def test_signed_zero_default_change_is_durable(self):
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'signed-zero-{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.ok(server, 'CREATE EXTENSION vector')
                    self.ok(server, "CREATE TABLE vectors(id int,value halfvec DEFAULT '[0]'::halfvec)")
                    self.ok(server, 'INSERT INTO vectors(id) VALUES(1)')
                    self.ok(server, "ALTER TABLE vectors ALTER value SET DEFAULT '[-0]'::halfvec")
                    self.ok(server, 'INSERT INTO vectors(id) VALUES(2)')
                    self.assertEqual(self.ok(server, 'SELECT * FROM vectors ORDER BY id'), '1|[0]\n2|[-0]\n')
                    server.kill()
                    server = self.start(root)
                    self.ok(server, 'INSERT INTO vectors(id) VALUES(3)')
                    self.assertEqual(self.ok(server, 'SELECT * FROM vectors ORDER BY id'), '1|[0]\n2|[-0]\n3|[-0]\n')
                    server.kill()

    def test_column_dimension_corruption_fails_before_serving(self):
        for checkpoint in [1, 1000]:
            root = self.path / f'typmod-{checkpoint}'
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE EXTENSION vector')
            self.ok(server, 'CREATE TABLE vectors(value halfvec(2))')
            self.ok(server, "INSERT INTO vectors VALUES('[1,2]')")
            server.kill()
            for dimension in [0, 1, 3, 16001, 65536, -1]:
                with self.subTest(checkpoint=checkpoint, dimension=dimension):
                    corrupt = self.path / f'bad-typmod-{checkpoint}-{dimension}'
                    shutil.copytree(root, corrupt)
                    def mutate(catalog):
                        table = catalog['tables'].get('vectors')
                        if table:
                            table['columns'][0]['ty']['Halfvec']['dimensions'] = dimension
                    self.rewrite_catalog_records(corrupt, 'checkpoint' if checkpoint == 1 else 'wal', mutate)
                    self.fails_startup(corrupt, 'recover database')


if __name__ == '__main__':
    unittest.main()
