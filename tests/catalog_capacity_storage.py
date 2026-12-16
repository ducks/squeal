"""Mixed relation-count bounds, crash recovery and rejected-DDL atomicity."""
import copy
import socket
import unittest

import copy_cases
from extended_protocol_reference import Client
from sequence_default_cases import success
import storage


class CatalogCapacityStorageTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    fails_startup = storage.StorageTest.fails_startup
    rewrite_catalog_records = storage.StorageTest.rewrite_catalog_records
    catalog_records = storage.StorageTest.catalog_records
    record = storage.StorageTest.record

    def populate(self, server):
        client = Client(server.port)
        self.addCleanup(client.close)
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        success(copy_cases.query(client, 'BEGIN'))
        for index in range(512):
            success(copy_cases.query(client, f'CREATE TABLE cap_t{index}(id int)'))
            success(copy_cases.query(client, f'CREATE SEQUENCE cap_s{index} START {index + 1}'))
        success(copy_cases.query(client, 'INSERT INTO cap_t511 VALUES(42)'))
        success(copy_cases.query(client, 'COMMIT'))
        client.close()

    def test_mixed_limit_rejections_rollback_and_replacement_recover(self):
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.populate(server)
                    last_oid = int(self.ok(server, "SELECT 'cap_s511'::regclass::oid"))
                    for sql in ['CREATE TABLE overflow_table(id int)', 'CREATE SEQUENCE overflow_sequence']:
                        client = Client(server.port)
                        try:
                            self.assertEqual(copy_cases.error_code(copy_cases.query(client, sql)), '54000')
                        finally:
                            client.close()
                    client = Client(server.port)
                    try:
                        success(copy_cases.query(client, 'BEGIN'))
                        success(copy_cases.query(client, 'DROP TABLE cap_t0'))
                        success(copy_cases.query(client, 'ROLLBACK'))
                    finally:
                        client.close()
                    server.kill()
                    server = self.start(root, checkpoint=checkpoint)
                    self.assertEqual(self.ok(server, 'SELECT * FROM cap_t0'), '')
                    self.assertEqual(self.ok(server, 'SELECT * FROM cap_t511'), '42\n')
                    self.assertEqual(self.ok(server, "SELECT nextval('cap_s511')"), '512\n')
                    self.ok(server, 'DROP TABLE cap_t0')
                    self.ok(server, 'CREATE TABLE cap_replacement(id int)')
                    self.assertEqual(int(self.ok(server, "SELECT 'cap_replacement'::regclass::oid")), last_oid + 1)
                    server.kill()
                    server = self.start(root)
                    self.assertEqual(self.ok(server, 'SELECT * FROM cap_replacement'), '')
                    self.assertEqual(self.ok(server, "SELECT nextval('cap_s511')"), '513\n')
                    self.assertEqual(int(self.ok(server, "SELECT 'cap_replacement'::regclass::oid")), last_oid + 1)
                    server.kill()

    def test_checksum_valid_over_limit_checkpoint_fails_before_serving(self):
        root = self.path / 'over-limit'
        server = self.start(root, checkpoint=1)
        self.ok(server, 'CREATE TABLE original(id int)')
        self.ok(server, 'INSERT INTO original VALUES(7)')
        server.kill()
        def mutate(catalog):
            original = catalog['tables']['original']
            for index in range(1024):
                name = f'excess_{index}'
                catalog['tables'][name] = copy.deepcopy(original)
                # Fresh identities keep this corruption focused on the count bound.
                catalog['relation_oids'][name] = catalog['next_relation_oid']
                catalog['next_relation_oid'] += 1
        self.rewrite_catalog_records(root, 'checkpoint', mutate)
        self.fails_startup(root, 'too many stored relations')


if __name__ == '__main__':
    unittest.main(verbosity=2)
