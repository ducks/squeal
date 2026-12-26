"""Compare recovered date and floating-point btree positions with PostgreSQL ORDER BY."""
import unittest

import storage
from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from transaction_timeout_reference import reference


class OrderedBtreeTest(unittest.TestCase):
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
        self.check_order(
            keys, 'leaderboard_id int, date date',
            "(0,1,'2000-01-01'),(1,1,NULL),(2,2,'-infinity')",
            "(3,1,'0001-01-01 BC'),(4,1,'0001-01-01'),(5,1,'2000-01-01')",
            b'6\t1\t-infinity\n7\t2\tinfinity\n8\t2\t\\N\n9\t1\t5874897-12-31\n10\t2\t2000-02-29\n',
            "(11,2,'epoch'),(12,1,'infinity')",
        )

    def test_float_order_after_restart(self):
        keys = {
            'by_score': 'score',
            'by_score_time': 'score DESC, created_at DESC',
            'by_weight': 'weight',
            'weight_first': 'weight DESC NULLS LAST, score',
        }
        self.check_order(
            keys, 'score double precision, weight real, created_at timestamp',
            "(0,'0','-0','2000-01-01'),(1,'-0','0','2000-01-02'),(2,NULL,NULL,NULL)",
            "(3,'NaN','NaN',NULL),(4,'-Infinity','Infinity',NULL),(5,'Infinity','-Infinity',NULL)",
            b'6\t-2.5\t3.5\t2001-01-01\n7\tNaN\tNaN\t2001-01-02\n8\t1.25\t-2.5\t\\N\n',
            "(9,'-0','0','2000-01-03'),(10,'NaN','-Infinity','2000-01-01')",
        )

    def check_order(self, keys, schema, initial, added, data, restarted):
        after_restart = f'INSERT INTO scores VALUES {restarted}'

        def load(port):
            client = NamedClient(port)
            self.addCleanup(client.close)
            statements = [
                f'CREATE TABLE scores (pos int, {schema})',
                f'INSERT INTO scores VALUES {initial}',
                *(f'CREATE INDEX {name} ON scores USING btree ({order})' for name, order in keys.items()),
                f'INSERT INTO scores VALUES {added}',
            ]
            for sql in statements:
                self.assertIsNone(error_code(query(client, sql)), sql)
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

        identity = f"SELECT '{next(iter(keys))}'::regclass::oid"
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint):
                    root = self.path / f'{layout}-{checkpoint}'
                    server = self.start(root, layout=layout, checkpoint=checkpoint)
                    load(server.port)
                    oid = self.ok(server, identity)
                    server.kill()
                    server = self.start(root, layout=layout, checkpoint=1)
                    self.assertEqual(self.ok(server, identity), oid)
                    self.ok(server, after_restart)
                    server.kill()
                    table = self.latest_catalog(root, 'checkpoint')['tables']['scores']
                    actual = {index['name']: index['positions'] for index in table['ordered_indexes']}
                    self.assertEqual(actual, expected)


if __name__ == '__main__':
    unittest.main()
