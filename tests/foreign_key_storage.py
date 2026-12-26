"""Check foreign-key validation on checksummed checkpoints and WAL deltas."""
import shutil
import tempfile
import unittest
from pathlib import Path

import preallocated_storage
import storage


class ForeignKeyStorageTest(unittest.TestCase):
    def test_foreign_key_recovery(self):
        for layout, records in [('append', storage.StorageTest()),
                                ('preallocated', preallocated_storage.PreallocatedTest())]:
            for checkpoint in [1, 1000]:
                with self.subTest(layout=layout, checkpoint=checkpoint), tempfile.TemporaryDirectory() as path:
                    self.check_recovery(records, Path(path), layout, checkpoint)

    def check_recovery(self, records, path, layout, checkpoint):
        base = path / 'base'
        server = storage.Server(base, path, layout=layout, checkpoint=checkpoint)
        try:
            records.ok(server, 'CREATE TABLE parent (id int, other int)')
            records.ok(server, 'ALTER TABLE parent ADD CONSTRAINT parent_pk PRIMARY KEY (id)')
            records.ok(server, 'CREATE UNIQUE INDEX other_key ON parent (other)')
            records.ok(server, 'CREATE UNIQUE INDEX partial_key ON parent (id) WHERE id IS NOT NULL')
            records.ok(server, 'CREATE TABLE child (pid bigint, orphan bigint, label text)')
            records.ok(server, 'INSERT INTO parent VALUES (5, 5)')
            records.ok(server, 'ALTER TABLE child ADD CONSTRAINT fk FOREIGN KEY (pid) '
                               'REFERENCES parent(id) ON DELETE CASCADE')
            records.ok(server, "INSERT INTO child VALUES (5, 6, 'x'), (NULL, 7, 'y')")
        finally:
            server.kill()

        for case in ['control', 'missing_parent', 'wrong_parent', 'missing_key', 'wrong_key',
                     'partial_key', 'wrong_parent_column', 'bad_parent_column', 'bad_column',
                     'wrong_type', 'orphan', 'duplicate', 'empty_name', 'bad_action']:
            with self.subTest(case=case):
                root = path / case
                shutil.copytree(base, root)

                def mutate(catalog):
                    oids = catalog['relation_oids']
                    keys = catalog['tables']['child']['foreign_keys']
                    self.assertEqual(keys, [dict(name='fk', column=0, parent=oids['parent'],
                                                 parent_column=0, key=oids['parent_pk'], on_delete='Cascade')])
                    # Both parent columns contain 5. A mismatched key must fail
                    # independently of whether a matching parent row exists.
                    changes = {
                        'control': {},
                        'missing_parent': {'parent': 0},
                        'wrong_parent': {'parent': oids['child']},
                        'missing_key': {'key': 0},
                        'wrong_key': {'key': oids['other_key']},
                        'partial_key': {'key': oids['partial_key']},
                        'wrong_parent_column': {'parent_column': 1},
                        'bad_parent_column': {'parent_column': 2},
                        'bad_column': {'column': 3},
                        'wrong_type': {'column': 2},
                        # Valid column and types, but the recovered rows have no parent.
                        'orphan': {'column': 1},
                        'empty_name': {'name': ''},
                        'bad_action': {'on_delete': 'Unknown'},
                    }
                    if case == 'duplicate':
                        keys.append(keys[0].copy())
                    else:
                        keys[0].update(changes[case])

                if checkpoint == 1:
                    records.rewrite_catalog_records(root, 'checkpoint', mutate)
                else:
                    records.rewrite_last_delta(root, mutate)
                if case == 'control':
                    server = storage.Server(root, path, layout=layout, checkpoint=checkpoint)
                    try:
                        self.assertEqual(records.ok(server, 'SELECT label FROM child ORDER BY label'), 'x\ny\n')
                        self.assertNotEqual(server.query('INSERT INTO child (pid) VALUES (6)').returncode, 0)
                    finally:
                        server.kill()
                else:
                    records.fails_startup(root, 'recover database')


if __name__ == '__main__':
    unittest.main()
