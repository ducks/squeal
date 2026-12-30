"""Validate installed unaccent metadata during real WAL/checkpoint recovery."""
import shutil
import unittest
import storage


class UnaccentStorageTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    record = storage.StorageTest.record
    catalog_records = storage.StorageTest.catalog_records
    rewrite_catalog_records = storage.StorageTest.rewrite_catalog_records
    fails_startup = storage.StorageTest.fails_startup

    def test_checksum_valid_extension_corruption_fails_closed(self):
        for checkpoint in [1, 1000]:
            root = self.path / f'base-{checkpoint}'
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE EXTENSION hstore')
            self.ok(server, 'CREATE EXTENSION unaccent')
            self.ok(server, 'CREATE TABLE words (word text)')
            self.ok(server, "INSERT INTO words VALUES ('cat')")
            server.kill()
            for case in ['format', 'function', 'collision', 'comment', 'allocator']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    broken = self.path / f'{checkpoint}-{case}'
                    shutil.copytree(root, broken)
                    def mutate(catalog):
                        registry = catalog.get('enums') or {}
                        unaccent = registry.get('unaccent')
                        if unaccent is None: return
                        if case == 'format': unaccent['format'] = 2
                        elif case == 'function': unaccent['functions'].pop('unaccent', None)
                        elif case == 'collision': unaccent['extension_oid'] = registry['hstore']['extension_oid']
                        elif case == 'comment': unaccent['comment'] = 'bad\0comment'
                        else: unaccent['extension_oid'] = 4294967295
                    self.rewrite_catalog_records(broken, 'checkpoint' if checkpoint == 1 else 'wal', mutate)
                    self.fails_startup(broken, 'recover database')

    def test_both_layouts_keep_extension_identity_and_comment_deletion(self):
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.ok(server, 'CREATE EXTENSION unaccent')
                    identity = self.ok(server, "SELECT oid FROM pg_extension WHERE extname='unaccent'")
                    self.ok(server, 'COMMENT ON EXTENSION unaccent IS NULL')
                    server.kill()
                    server = self.start(root)
                    self.assertEqual(self.ok(server, "SELECT oid FROM pg_extension WHERE extname='unaccent'"), identity)
                    self.assertEqual(self.ok(server, "SELECT unaccent('Hôtel Æsir')"), 'Hotel AEsir\n')
                    self.assertEqual(self.ok(server, 'SELECT description FROM pg_description WHERE classoid=3079::oid'), '')
                    server.kill()


if __name__ == '__main__':
    unittest.main()
