"""Compare recovered DATE btree positions with PostgreSQL ORDER BY."""
import unittest

import storage
from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from transaction_timeout_reference import reference


class DateBtreeTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    catalog_records = storage.StorageTest.catalog_records
    latest_catalog = storage.StorageTest.latest_catalog

    def test_date_order_after_restart(self):
        keys = {
            'by_date': 'date',
            'by_board': 'leaderboard_id, date',
            'newest': 'date DESC, leaderboard_id',
            'known_first': 'date DESC NULLS LAST, leaderboard_id',
        }
        after_restart = "INSERT INTO scores VALUES (11,2,'epoch'),(12,1,'infinity')"

        def load(port):
            client = NamedClient(port)
            self.addCleanup(client.close)
            statements = [
                'CREATE TABLE scores (pos int, leaderboard_id int, date date)',
                "INSERT INTO scores VALUES (0,1,'2000-01-01'),(1,1,NULL),(2,2,'-infinity')",
                *(f'CREATE INDEX {name} ON scores USING btree ({order})' for name, order in keys.items()),
                "INSERT INTO scores VALUES (3,1,'0001-01-01 BC'),(4,1,'0001-01-01'),(5,1,'2000-01-01')",
            ]
            for sql in statements:
                self.assertIsNone(error_code(query(client, sql)), sql)
            data = (b'6\t1\t-infinity\n7\t2\tinfinity\n8\t2\t\\N\n'
                    b'9\t1\t5874897-12-31\n10\t2\t2000-02-29\n')
            self.assertIsNone(error_code(copy(client, 'scores', data, chunk=1)))
            return client

        pg = reference(self.path)
        self.addCleanup(pg.kill)
        client = load(pg.port)
        self.assertIsNone(error_code(query(client, after_restart)))
        expected = {}
        for name, order in keys.items():
            result = query(client, f'SELECT pos FROM scores ORDER BY {order}, pos')
            self.assertIsNone(error_code(result))
            expected[name] = [int(row[0]) for row in rows(result)]

        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    load(server.port)
                    oid = self.ok(server, "SELECT 'by_board'::regclass::oid")
                    server.kill()
                    server = self.start(root, layout=layout, checkpoint=1)
                    self.assertEqual(self.ok(server, "SELECT 'by_board'::regclass::oid"), oid)
                    self.ok(server, after_restart)
                    server.kill()
                    table = self.latest_catalog(root, 'checkpoint')['tables']['scores']
                    actual = {index['name']: index['positions'] for index in table['ordered_indexes']}
                    self.assertEqual(actual, expected)


if __name__ == '__main__':
    unittest.main()
