"""Compare stored prefix index positions and INCLUDE payloads with PostgreSQL."""
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

import storage
from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from transaction_timeout_reference import reference


# Generated name, ordering, and whether to include value and filter on active.
INDEXES = [
    ('fields_name_left_idx', 'name, "left"(value, 200)', False),
    ('fields_left_idx', 'left(value, 2) DESC NULLS LAST', False),
    ('fields_left_idx1', 'left(name, -1) NULLS FIRST', False),
    ('fields_left_idx2', 'left(value, 0)', False),
    ('fields_left_left1_idx', 'left(name, 1), left(value, -2) DESC', False),
    ('fields_left_lower_expr_value_idx', 'left(value, 2), lower(name), (active AND NOT hidden) DESC', True),
]


def sql(client, statement):
    events = query(client, statement)
    assert error_code(events) is None, (statement, events)
    return rows(events)


def populate(client):
    sql(client, 'CREATE TABLE fields (pos int, name varchar(64), value text, active bool, hidden bool)')
    # Reverse the suffixes so comparing beyond the 200th character breaks the tie.
    prefix = '雪' * 200
    sql(client, f"""INSERT INTO fields VALUES
        (0,'A','{prefix}z',true,true),(1,'A','{prefix}a',true,false),
        (2,'Äβ','é雪z',true,false),(3,NULL,'é雪a',false,true),
        (4,'ÄÁ',NULL,true,true),(5,'','',NULL,NULL)""")
    for name, order, filtered in INDEXES:
        suffix = ' INCLUDE (value) WHERE active' if filtered else ''
        sql(client, f'CREATE INDEX ON public.fields USING btree ({order}){suffix}')
        assert sql(client, f"SELECT '{name}'::regclass") == [[name]]
    sql(client, "INSERT INTO fields VALUES (6,'a','雪雪',true,NULL),(7,'b','Z',true,true)")
    data = '8\té\téa\tt\tf\n9\t\\N\t\\N\tf\tf\n10\tÄa\t雪雪a\tt\tf\n'
    assert error_code(copy(client, 'fields', data.encode(), chunk=1)) is None


def append(client):
    sql(client, "INSERT INTO fields VALUES (11,'A','雪雪',true,false),(12,'b','aé',true,false)")


def expected_indexes(client):
    expected = {}
    for name, order, filtered in INDEXES:
        where = 'WHERE active' if filtered else ''
        ordered = sql(client, f'SELECT pos,value FROM fields {where} ORDER BY {order},pos')
        positions = [int(pos) for pos, _ in ordered]
        payloads = None
        if filtered:
            payloads = [['Null' if value is None else {'Text': value}] for _, value in ordered]
        expected[name] = (positions, payloads)
    return expected


class LeftBtreeTest(unittest.TestCase):
    def test_stored_prefix_order(self):
        with tempfile.TemporaryDirectory(prefix='squeal-left-') as temporary:
            base = Path(temporary)
            pg = reference(base)
            try:
                with closing(NamedClient(pg.port)) as client:
                    populate(client)
                    before = expected_indexes(client)
                    append(client)
                    after = expected_indexes(client)
                    originals = sql(client, 'SELECT * FROM fields ORDER BY pos')
            finally:
                pg.kill()

            for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
                root = base / layout
                for write, expected in [(populate, before), (append, after)]:
                    with self.subTest(layout=layout, phase=write.__name__):
                        server = storage.Server(root, base, layout=layout, checkpoint=checkpoint)
                        try:
                            with closing(NamedClient(server.port)) as client:
                                write(client)
                                if write == append:
                                    self.assertEqual(sql(client, 'SELECT * FROM fields ORDER BY pos'), originals)
                        finally:
                            server.kill()
                        filename = 'checkpoint' if checkpoint == 1 else 'wal'
                        table = storage.StorageTest().latest_catalog(root, filename)['tables']['fields']
                        actual = {index['name']: (index['positions'], index.get('include', {}).get('payloads'))
                                  for index in table['ordered_indexes']}
                        self.assertEqual(actual, expected)


if __name__ == '__main__':
    unittest.main()
