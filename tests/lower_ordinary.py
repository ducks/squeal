"""Compare ordinary lower key positions against PostgreSQL in the C locale."""
import shutil
import tempfile
import unittest
from pathlib import Path

import storage
from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from transaction_timeout_reference import reference


class LowerOrdinaryTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix='squeal-lower-')
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name)
        self.records = storage.StorageTest()

    def start(self, root, layout, checkpoint):
        server = storage.Server(root, self.path, layout=layout, checkpoint=checkpoint)
        self.addCleanup(server.kill)
        return server

    def client(self, port):
        client = NamedClient(port)
        self.addCleanup(client.close)
        return client

    def sql(self, client, sql, code=None):
        events = query(client, sql)
        self.assertEqual(error_code(events), code, (sql, events))
        return rows(events)

    def test_persisted_positions(self):
        pg = reference(self.path)
        self.addCleanup(pg.kill)
        reference_client = self.client(pg.port)
        orders = {
            'labels_lower_idx': 'lower((name)::text)',
            'labels_lower_idx1': 'lower(name) DESC NULLS LAST',
            'labels_lower_lower1_name_idx': 'lower(name), lower(note) DESC, name',
            'labels_team_lower_name_idx': 'team, lower(note) ASC NULLS FIRST',
        }
        after = "INSERT INTO labels VALUES (9,'b','Z',1,true),(10,NULL,'z',1,true)"
        configurations = [('append', 1000), ('preallocated', 1)]
        for layout, checkpoint in configurations:
            root = self.path / layout
            server = self.start(root, layout, checkpoint)
            client = self.client(server.port)
            clients = [client]
            if layout == 'append':
                clients.append(reference_client)
            for c in clients:
                self.sql(c, 'CREATE TABLE labels (pos int, name varchar(16), note text, team int, keep bool)')
                self.sql(c, "INSERT INTO labels VALUES (0,'Z','BB',1,true),(1,'a','Bb',1,true),"
                            "(2,'A','BB',1,true),(3,NULL,'á',1,false),(4,'a','AA',NULL,true)")
                self.sql(c, 'CREATE INDEX invalid ON labels (lower(team))', '42883')
                self.sql(c, 'CREATE INDEX invalid ON labels (lower(missing))', '42703')
                for name, order in orders.items():
                    suffix = ' INCLUDE (name) WHERE keep' if name == 'labels_team_lower_name_idx' else ''
                    sql = f'CREATE INDEX ON labels USING btree ({order}){suffix}'
                    self.assertIsNone(error_code(c.named_parse(sql, name)))
                    self.assertIsNone(error_code(c.named_bind(name)))
                    self.assertIsNone(error_code(c.named_execute()))
                    c.sync()
                    self.assertEqual(self.sql(c, f"SELECT '{name}'::regclass"), [[name]])
                data = "5\tÄ\tBB\t1\tt\n6\tä\t\\N\t1\tt\n7\tA\tBB\t1\tt\n8\tab\txy\t2\t\\N\n"
                self.assertIsNone(error_code(copy(c, 'labels', data.encode(), chunk=1)))
            server.kill()
            server = self.start(root, layout, checkpoint)
            client = self.client(server.port)
            self.sql(client, after)
            if layout == 'append':
                self.sql(reference_client, after)
            original = 'SELECT * FROM labels ORDER BY pos'
            self.assertEqual(self.sql(client, original), self.sql(reference_client, original))
            server.kill()
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            table = self.records.latest_catalog(root, filename)['tables']['labels']
            self.assertEqual(len(table['ordered_indexes']), len(orders))
            for index in table['ordered_indexes']:
                order = orders[index['name']]
                where = 'WHERE keep' if index['name'] == 'labels_team_lower_name_idx' else ''
                expected = self.sql(reference_client, f'SELECT pos,name FROM labels {where} ORDER BY {order},pos')
                self.assertEqual(index['positions'], [int(pos) for pos, _ in expected])
                if where:
                    self.assertEqual(index['include']['payloads'],
                                     [['Null' if name is None else {'Text': name}] for _, name in expected])

    def test_corrupt_definition_and_order(self):
        for checkpoint in [1, 1000]:
            base = self.path / f'base-{checkpoint}'
            server = self.start(base, 'append', checkpoint)
            client = self.client(server.port)
            self.sql(client, 'CREATE TABLE labels (name text, id int)')
            self.sql(client, "INSERT INTO labels VALUES ('Z',0)")
            self.sql(client, 'CREATE INDEX ON labels (lower(name),id)')
            self.sql(client, "INSERT INTO labels VALUES ('a',1)")
            server.kill()
            for case in ['wrong_type', 'missing_fold', 'wrong_order']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'bad-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        index = catalog['tables']['labels']['ordered_indexes'][0]
                        self.assertEqual(index['positions'], [1, 0])
                        if case == 'wrong_type':
                            index['order'][1]['lower'] = True
                        elif case == 'missing_fold':
                            del index['order'][0]['lower']
                        else:
                            index['positions'].reverse()

                    if checkpoint == 1:
                        self.records.rewrite_catalog_records(root, 'checkpoint', mutate)
                    else:
                        self.records.rewrite_last_delta(root, mutate)
                    self.records.fails_startup(root, '')


if __name__ == '__main__':
    unittest.main()
