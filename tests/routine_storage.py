"""Native routine identities and bodies through actual crash recovery."""
import shutil
import unittest
import storage
from copy_cases import query, error_code
from search_path_reference import NamedClient, rows


class RoutineStorageTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    record = storage.StorageTest.record
    catalog_records = storage.StorageTest.catalog_records
    rewrite_catalog_records = storage.StorageTest.rewrite_catalog_records
    fails_startup = storage.StorageTest.fails_startup

    def test_layouts_keep_functions_deferred_bodies_and_rollback_safe_ids(self):
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.ok(server, 'CREATE SCHEMA routines')
                    self.ok(server, 'CREATE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$')
                    identity = self.ok(server, "SELECT oid FROM pg_proc WHERE proname='guard'")
                    client = NamedClient(server.port)
                    for sql in ['SET check_function_bodies=off', 'CREATE FUNCTION invalid() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN$$', 'BEGIN', 'CREATE FUNCTION abandoned() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$']:
                        self.assertIsNone(error_code(query(client, sql)))
                    abandoned = rows(query(client, "SELECT oid FROM pg_proc WHERE proname='abandoned'"))
                    server.kill()
                    client.close()
                    server = self.start(root)
                    self.assertEqual(self.ok(server, "SELECT oid FROM pg_proc WHERE proname='guard'"), identity)
                    self.assertEqual(self.ok(server, "SELECT prosrc FROM pg_proc WHERE proname='invalid'"), 'BEGIN\n')
                    self.assertEqual(self.ok(server, "SELECT proname FROM pg_proc WHERE proname='abandoned'"), '')
                    self.ok(server, 'CREATE FUNCTION abandoned() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$')
                    client = NamedClient(server.port)
                    self.assertNotEqual(rows(query(client, "SELECT oid FROM pg_proc WHERE proname='abandoned'")), abandoned)
                    client.close()
                    self.ok(server, "CREATE OR REPLACE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'blocked'; END$$")
                    self.ok(server, 'DROP FUNCTION invalid()')
                    server.kill()
                    server = self.start(root)
                    self.assertEqual(self.ok(server, "SELECT oid FROM pg_proc WHERE proname='guard'"), identity)
                    self.assertEqual(self.ok(server, "SELECT prosrc FROM pg_proc WHERE proname='guard'"), "BEGIN RAISE EXCEPTION 'blocked'; END\n")
                    self.assertEqual(self.ok(server, "SELECT proname FROM pg_proc WHERE proname='invalid'"), '')
                    server.kill()

    def test_checksum_valid_catalog_corruption_fails_closed(self):
        for checkpoint in [1, 1000]:
            root = self.path / f'base-{checkpoint}'
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE items (n int)')
            self.ok(server, 'CREATE FUNCTION guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$')
            server.kill()
            for case in ['version', 'namespace', 'body', 'collision', 'allocator']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    broken = self.path / f'{checkpoint}-{case}'
                    shutil.copytree(root, broken)
                    def mutate(catalog):
                        registry = catalog.get('routines', {})
                        definitions = registry.get('definitions', {})
                        if not definitions: return
                        oid = next(iter(definitions))
                        if case == 'version': registry['version'] = 2
                        elif case == 'namespace': definitions[oid]['namespace'] = 999
                        elif case == 'body': definitions[oid]['body'] = 'bad\0body'
                        elif case == 'collision': definitions[str(catalog['relation_oids']['items'])] = definitions.pop(oid)
                        else: definitions['4294967295'] = definitions.pop(oid)
                    self.rewrite_catalog_records(broken, 'checkpoint' if checkpoint == 1 else 'wal', mutate)
                    self.fails_startup(broken, 'recover database')


if __name__ == '__main__':
    unittest.main()
