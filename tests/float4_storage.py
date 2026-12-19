"""Float4 IEEE payloads, defaults and invalid stored values across real recovery."""
import shutil
import struct
import unittest
import storage
from extended_protocol_reference import Client
from copy_cases import query, error_code


class Float4StorageTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    record = storage.StorageTest.record
    catalog_records = storage.StorageTest.catalog_records
    rewrite_catalog_records = storage.StorageTest.rewrite_catalog_records
    fails_startup = storage.StorageTest.fails_startup

    def test_binary_payloads_and_defaults_recover(self):
        bits = [0x80000000, 0x7fc00001, 0xffc00042, 1, 0x7f800000]
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.ok(server, "CREATE TABLE floats (id int, value real DEFAULT '-0')")
                    client = Client(server.port)
                    try:
                        for i, value in enumerate(bits):
                            self.assertNotEqual(client.parse(f'INSERT INTO floats VALUES ({i}, $1)', [700])[-1]['tag'], 'E')
                            self.assertNotEqual(client.bind([struct.pack('!I', value)], [1])[-1]['tag'], 'E')
                            self.assertNotEqual(client.execute()[-1]['tag'], 'E')
                            client.sync()
                        self.assertIsNone(error_code(query(client, 'BEGIN')))
                        self.assertIsNone(error_code(query(client, 'INSERT INTO floats VALUES (99, 3)')))
                        server.kill()
                    finally:
                        client.close()
                    server = self.start(root)
                    client = Client(server.port)
                    try:
                        client.parse('SELECT value FROM floats ORDER BY id')
                        client.bind([], [], [1])
                        events = client.execute()
                        client.sync()
                        actual = [int(e['value_hex'][0], 16) for e in events if e['tag'] == 'D']
                        self.assertEqual(actual, bits)
                    finally:
                        client.close()
                    self.ok(server, 'INSERT INTO floats(id) VALUES (10)')
                    self.assertEqual(self.ok(server, 'SELECT value::text FROM floats WHERE id=10'), '-0\n')
                    server.kill()

    def test_valid_checksum_wrong_value_type_rejected(self):
        for checkpoint in [1, 1000]:
            root = self.path / f'base-{checkpoint}'
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE floats (value real)')
            self.ok(server, "INSERT INTO floats VALUES ('1.25')")
            server.kill()
            broken = self.path / f'broken-{checkpoint}'
            shutil.copytree(root, broken)
            def mutate(catalog):
                table = catalog['tables'].get('floats')
                if table is not None:
                    table['columns'][0]['ty'] = 'Float8'
            self.rewrite_catalog_records(broken, 'checkpoint' if checkpoint == 1 else 'wal', mutate)
            self.fails_startup(broken, 'recover database')


if __name__ == '__main__':
    unittest.main()
