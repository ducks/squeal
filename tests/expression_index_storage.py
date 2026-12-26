"""Checksummed expression btree corruption in checkpoints and both WAL layouts."""
import shutil
import tempfile
import unittest
from pathlib import Path

import preallocated_storage
import storage


class ExpressionIndexStorageTest(unittest.TestCase):
    def test_expression_index_recovery(self):
        for layout, records in [('append', storage.StorageTest()),
                                ('preallocated', preallocated_storage.PreallocatedTest())]:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint), tempfile.TemporaryDirectory() as path:
                    self.check_recovery(records, Path(path), layout, checkpoint)

    def check_recovery(self, records, path, layout, checkpoint):
        base = path / 'base'
        server = storage.Server(base, path, layout=layout, checkpoint=checkpoint)
        try:
            records.ok(server, 'CREATE TABLE events (id int, active bool, hidden bool)')
            records.ok(server, 'INSERT INTO events VALUES (4,true,false),(6,false,false),(1,NULL,false)')
            records.ok(server, 'CREATE INDEX by_active ON events ((active AND NOT hidden) DESC, id)')
            records.ok(server, 'INSERT INTO events VALUES (3,true,false),(5,true,true)')
        finally:
            server.kill()

        # Sorting on active alone gives the same order, so an orphaned expression
        # must be caught by definition validation independently of row order.
        cases = {
            'control': {},
            'syntax': {'expressions': ['active AND']},
            'missing_column': {'expressions': ['active AND NOT archived']},
            'volatile': {'expressions': ['CURRENT_TIMESTAMP IS NULL']},
            'out_of_bounds': {'columns': [4, 0]},
            'unreferenced': {'columns': [1, 0]},
            'empty': {'expressions': []},
            'removed': {},
            'changed_expression': {'expressions': ['active AND hidden']},
            'wrong_order': {'positions': [2, 3, 4, 0, 1]},
            'wrong_tie_order': {'positions': [2, 0, 3, 4, 1]},
        }
        for case, changes in cases.items():
            with self.subTest(case=case):
                root = path / case
                shutil.copytree(base, root)

                def mutate(catalog):
                    index = catalog['tables']['events']['ordered_indexes'][0]
                    self.assertEqual(index['columns'], [3, 0])
                    self.assertEqual(index['expressions'], ['active AND NOT hidden'])
                    self.assertEqual(index['positions'], [2, 3, 0, 4, 1])
                    if case == 'removed':
                        del index['expressions']
                    else:
                        index.update(changes)

                if checkpoint == 1:
                    records.rewrite_catalog_records(root, 'checkpoint', mutate)
                else:
                    records.rewrite_last_delta(root, mutate)
                if case == 'control':
                    server = storage.Server(root, path, layout=layout, checkpoint=checkpoint)
                    try:
                        self.assertEqual(records.ok(server, "SELECT 'by_active'::regclass"), 'by_active\n')
                    finally:
                        server.kill()
                else:
                    records.fails_startup(root, 'recover database')


if __name__ == '__main__':
    unittest.main()
