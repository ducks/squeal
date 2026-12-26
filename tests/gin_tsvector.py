"""Live tsvector GIN comparisons, restart and checksummed corruption cases."""
import unittest
import storage
from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from transaction_timeout_reference import reference


class GinTsVectorTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    record = storage.StorageTest.record
    catalog_records = storage.StorageTest.catalog_records
    last_delta = storage.StorageTest.last_delta
    rewrite_catalog_records = storage.StorageTest.rewrite_catalog_records
    fails_startup = storage.StorageTest.fails_startup

    def test_reference(self):
        pg = reference(self.path)
        self.addCleanup(pg.kill)
        sq = self.start(self.path / 'native')
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        for client in clients:
            self.addCleanup(client.close)

        def compare(sql, code=None):
            events = [query(client, sql) for client in clients]
            self.assertEqual([error_code(result) for result in events], [code, code], sql)
            self.assertEqual(rows(events[0]), rows(events[1]), sql)

        compare('CREATE TABLE docs (id int, v tsvector)')
        compare("INSERT INTO docs VALUES (1,'hi:2A hi:3C'),(2,''),(3,NULL)")
        compare('CREATE INDEX ON public.docs USING gin (v)')
        compare("SELECT 'docs_v_idx'::regclass")
        compare('CREATE INDEX docs_v_idx ON docs USING gin (v)', '42P07')
        compare('CREATE UNIQUE INDEX ON docs USING gin (v)', '0A000')
        compare("INSERT INTO docs VALUES (4,'hi:2A hi:3C')")
        for client in clients:
            self.assertIsNone(error_code(copy(client, 'docs', '5\tété:1A hello été:2B\n'.encode(), chunk=1)))
            self.assertEqual(error_code(copy(client, 'docs', b'6\tfine\n7\tbad:0\n', chunk=1)), '42601')
        compare('SELECT * FROM docs ORDER BY id')
        compare('BEGIN')
        compare('DROP INDEX docs_v_idx')
        compare("INSERT INTO docs VALUES (8,'aborted')")
        compare('ROLLBACK')
        compare("SELECT 'docs_v_idx'::regclass")
        compare('SELECT * FROM docs ORDER BY id')
        compare('DROP TABLE docs')
        compare("SELECT 'docs_v_idx'::regclass", '42P01')

    def test_recovery(self):
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.ok(server, 'CREATE TABLE docs (id int, v tsvector)')
                    self.ok(server, "INSERT INTO docs VALUES (1,'cat:1A cat:3'),(2,NULL),(3,'')")
                    self.ok(server, 'CREATE INDEX words ON docs USING gin (v)')
                    oid = self.ok(server, "SELECT 'words'::regclass::oid")
                    server.kill()
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.assertEqual(self.ok(server, "SELECT 'words'::regclass::oid"), oid)
                    self.ok(server, "INSERT INTO docs VALUES (4,'cat:5B dog')")
                    server.kill()
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.assertEqual(self.ok(server, 'SELECT v FROM docs ORDER BY id'),
                                     "'cat':1A,3\n\n\n'cat':5B 'dog'\n")
                    self.ok(server, 'DROP INDEX words')
                    server.kill()
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    self.ok(server, 'CREATE TABLE words (id int)')
                    server.kill()

    def test_corrupt_postings(self):
        for checkpoint in [1, 1000]:
            for case in ['old', 'new', 'missing', 'empty', 'duplicate']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'corrupt-{case}-{checkpoint}'
                    server = self.start(root, checkpoint=checkpoint)
                    self.ok(server, 'CREATE TABLE docs (v tsvector)')
                    self.ok(server, "INSERT INTO docs VALUES ('cat:1A cat:3'),(NULL),('')")
                    self.ok(server, 'CREATE INDEX words ON docs USING gin (v)')
                    self.ok(server, "INSERT INTO docs VALUES ('dog cat:5B')")
                    server.kill()

                    def mutate(catalog):
                        postings = catalog['tables']['docs']['gin_indexes'][0]['postings']
                        self.assertEqual(postings, [[{'Lexeme': 'cat'}, 0], [{'Lexeme': 'cat'}, 3],
                                                    [{'Lexeme': 'dog'}, 3], ['EmptyArray', 2], ['NullArray', 1]])
                        if case == 'old':
                            postings[0][0]['Lexeme'] = 'ant'
                        elif case == 'new':
                            postings[2][0]['Lexeme'] = 'fox'
                        elif case == 'missing':
                            postings.pop(1)
                        elif case == 'empty':
                            postings[3][1], postings[4][1] = 1, 2
                        else:
                            postings.insert(0, postings[0])

                    if checkpoint == 1:
                        self.rewrite_catalog_records(root, 'checkpoint', mutate)
                    else:
                        data, last, sequence, delta = self.last_delta(root)
                        mutate(delta['catalog'])
                        self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))
                    self.fails_startup(root, 'GIN')


if __name__ == '__main__':
    unittest.main()
