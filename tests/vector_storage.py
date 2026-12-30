"""Validate vector ownership metadata during real WAL/checkpoint recovery."""
import shutil
import unittest
import storage
from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from sequence_value_cases import named_parse, named_bind


class VectorStorageTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    record = storage.StorageTest.record
    catalog_records = storage.StorageTest.catalog_records
    rewrite_catalog_records = storage.StorageTest.rewrite_catalog_records
    fails_startup = storage.StorageTest.fails_startup

    def test_checksum_valid_ownership_corruption_fails_closed(self):
        for checkpoint in [1, 1000]:
            root = self.path / f'base-{checkpoint}'
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE EXTENSION hstore')
            self.ok(server, 'CREATE EXTENSION vector')
            self.ok(server, 'CREATE TABLE words (word text)')
            self.ok(server, "INSERT INTO words VALUES ('cat')")
            server.kill()
            for case in ['unknown', 'null', 'format', 'duplicate', 'builtin', 'comment', 'allocator']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    broken = self.path / f'{checkpoint}-{case}'
                    shutil.copytree(root, broken)

                    def mutate(catalog):
                        vector = catalog['enums']['vector']
                        if not isinstance(vector, dict):
                            return
                        installation = vector['Installed']
                        if case == 'format':
                            installation['format'] = 2
                        elif case == 'duplicate':
                            installation['vector_oid'] = installation['halfvec_oid']
                        elif case == 'builtin':
                            installation['vector_oid'] = 25
                        elif case == 'comment':
                            installation['comment'] = 'bad\0comment'
                        elif case == 'allocator':
                            installation['extension_oid'] = 4294967295
                        state = {'Installed': installation}
                        if case == 'unknown':
                            state = 'Unknown'
                        elif case == 'null':
                            state = None
                        catalog['enums']['vector'] = state

                    self.rewrite_catalog_records(
                        broken, 'checkpoint' if checkpoint == 1 else 'wal', mutate
                    )
                    self.fails_startup(broken, 'recover database')

    def test_rollback_stale_functions_and_both_layouts_recover(self):
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'live-{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    client = NamedClient(server.port)
                    self.addCleanup(client.close)

                    def ok(sql):
                        events = query(client, sql)
                        self.assertIsNone(error_code(events), (sql, events))
                        return events

                    identity = "SELECT oid,typinput::oid FROM pg_type WHERE typname IN ('vector','halfvec') ORDER BY typname"
                    ok('CREATE TABLE sink (value text)')
                    ok('BEGIN')
                    ok('CREATE EXTENSION vector')
                    old = rows(ok(identity))
                    for ty in ['vector', 'halfvec']:
                        self.assertIsNone(error_code(named_parse(client, ty, f"INSERT INTO sink VALUES ({ty}_in('[1]',0,-1)::text)")))
                        client.sync()
                    ok('ROLLBACK')
                    self.assertEqual(rows(ok(identity)), [])
                    ok('CREATE EXTENSION vector')
                    installed = rows(ok(identity))
                    self.assertTrue(set(v for row in old for v in row).isdisjoint(v for row in installed for v in row))
                    for ty in ['vector', 'halfvec']:
                        events = named_bind(client, ty)
                        if error_code(events) is None:
                            events = client.execute()
                        self.assertEqual(error_code(events), '42704', events)
                        client.sync()
                    self.assertEqual(rows(ok('SELECT value FROM sink')), [])
                    ok("CREATE TABLE vectors (id int, dense vector(2) DEFAULT '[0,-0]', half halfvec(2) DEFAULT '[0,-0]')")
                    ok('INSERT INTO vectors(id) VALUES(1)')
                    ok("INSERT INTO vectors VALUES(2,'[1e-100,-1e-100]','[1e-100,-1e-100]')")
                    ok("COMMENT ON EXTENSION vector IS 'durable'")
                    ok('BEGIN')
                    ok('INSERT INTO vectors(id) VALUES(3)')
                    ok('COMMENT ON EXTENSION vector IS NULL')
                    server.kill()
                    client.close()
                    server = self.start(root)
                    client = NamedClient(server.port)
                    self.addCleanup(client.close)
                    self.assertEqual(rows(ok(identity)), installed)
                    self.assertEqual(rows(ok('SELECT description FROM pg_description WHERE classoid=3079::oid')), [['durable']])
                    self.assertEqual(rows(ok('SELECT id,dense::text,half::text FROM vectors ORDER BY id')),
                                     [['1', '[0,-0]', '[0,-0]'], ['2', '[0,-0]', '[0,-0]']])
                    ok('INSERT INTO vectors(id) VALUES(3)')
                    ok('COMMENT ON EXTENSION vector IS NULL')
                    server.kill()
                    client.close()
                    server = self.start(root)
                    client = NamedClient(server.port)
                    self.addCleanup(client.close)
                    self.assertEqual(rows(ok(identity)), installed)
                    self.assertEqual(rows(ok('SELECT description FROM pg_description WHERE classoid=3079::oid')), [])
                    self.assertEqual(rows(ok('SELECT id FROM vectors ORDER BY id')), [['1'], ['2'], ['3']])
                    server.kill()


if __name__ == '__main__':
    unittest.main()
