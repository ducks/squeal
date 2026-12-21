"""Identity-bound descriptions through WAL/checkpoint recovery."""
import shutil
import unittest
import storage
from copy_cases import query, error_code
from search_path_reference import NamedClient


class CommentStorageTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    record = storage.StorageTest.record
    catalog_records = storage.StorageTest.catalog_records
    rewrite_catalog_records = storage.StorageTest.rewrite_catalog_records
    fails_startup = storage.StorageTest.fails_startup

    def test_committed_comments_survive_and_uncommitted_changes_disappear(self):
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.ok(server, 'CREATE TABLE notes (id int)')
                    self.ok(server, "COMMENT ON TABLE notes IS 'table'")
                    self.ok(server, "COMMENT ON COLUMN notes.id IS 'column'")
                    read = "SELECT description FROM pg_description WHERE classoid=1259::oid AND objoid='notes'::regclass ORDER BY objsubid"
                    client = NamedClient(server.port)
                    for sql in ['BEGIN', "COMMENT ON TABLE notes IS 'abandoned'", 'COMMENT ON COLUMN notes.id IS NULL']:
                        self.assertIsNone(error_code(query(client, sql)))
                    server.kill()
                    client.close()
                    server = self.start(root)
                    self.assertEqual(self.ok(server, read), 'table\ncolumn\n')
                    self.ok(server, "COMMENT ON TABLE notes IS 'replaced'")
                    self.ok(server, 'COMMENT ON COLUMN notes.id IS NULL')
                    server.kill()
                    server = self.start(root)
                    self.assertEqual(self.ok(server, read), 'replaced\n')
                    self.ok(server, 'DROP TABLE notes')
                    self.ok(server, 'CREATE TABLE notes (id int)')
                    server.kill()
                    server = self.start(root)
                    self.assertEqual(self.ok(server, read), '')
                    server.kill()

    def test_checksum_valid_corruption_rejected(self):
        for checkpoint in [1, 1000]:
            root = self.path / f'base-{checkpoint}'
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE notes (id int)')
            self.ok(server, "COMMENT ON TABLE notes IS 'kept'")
            server.kill()
            for case in ['orphan', 'attribute', 'empty', 'nul', 'oversize']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    broken = self.path / f'{checkpoint}-{case}'
                    shutil.copytree(root, broken)
                    def mutate(catalog):
                        comments = catalog.get('relation_comments', {})
                        if not comments: return
                        oid = next(iter(comments))
                        if case == 'orphan': comments['4294967295'] = comments.pop(oid)
                        elif case == 'attribute': comments[oid] = {'2': 'bad'}
                        elif case == 'empty': comments[oid] = {'0': ''}
                        elif case == 'nul': comments[oid] = {'0': 'bad\0text'}
                        else: comments[oid] = {'0': 'x' * 65537}
                    self.rewrite_catalog_records(broken, 'checkpoint' if checkpoint == 1 else 'wal', mutate)
                    self.fails_startup(broken, 'recover database')


if __name__ == '__main__':
    unittest.main()
