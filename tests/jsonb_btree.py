"""Compare persisted JSONB and boolean btree positions with PostgreSQL ORDER BY."""
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

import storage
from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from transaction_timeout_reference import reference


USERNAME = "((data)::jsonb ->> 'username'::text)"
MENU = 'user_id, ((high_priority AND (NOT read))) DESC, '
# Index name, key list, predicate, included column.
INDEXES = {
    'notices': [
        ('notices_expr_idx', f'({USERNAME})', f'({USERNAME} IS NOT NULL)', None),
        ('notices_user_id_expr_note_idx', f'user_id, ({USERNAME}) DESC NULLS LAST', '', 'note'),
        ('notices_user_id_expr_expr1_created_at_idx',
         MENU + '((NOT read)) DESC, created_at DESC', '', None),
        ('notices_user_id_expr_expr1_created_at_idx1',
         MENU + '(((NOT read) AND (notification_type <> ALL (ARRAY[5, 19, 25])))) DESC, '
         'created_at DESC', '', None),
    ],
    'filtered': [
        ('filtered_expr_idx', f'({USERNAME}) NULLS FIRST', 'keep', None),
    ],
}


def sql(client, statement, code=None):
    events = query(client, statement)
    assert error_code(events) == code, (statement, events)
    return rows(events)


def populate(client):
    sql(client, 'CREATE TABLE notices (pos int, user_id int, data varchar(1000), high_priority bool, '
                'read bool, notification_type int, created_at timestamp, note text)')
    sql(client, """INSERT INTO notices VALUES
        (0,1,'{"username":"é"}',true,false,5,'2025-01-02','accent'),
        (1,1,'{"username":"a"}',true,false,4,'2025-01-01','plain'),
        (2,1,'{"username":null}',false,true,NULL,'2025-01-03',NULL),
        (3,1,'{}',NULL,false,19,NULL,'missing'),
        (4,2,NULL,true,NULL,25,'2025-01-04','null'),
        (5,1,'{"username":"z","username":"a"}',false,false,NULL,'2025-01-05','duplicate')""")
    sql(client, 'CREATE TABLE filtered (pos int, data text, keep bool)')
    sql(client, """INSERT INTO filtered VALUES
        (0,'invalid',false),(1,'{',NULL),(2,'{"username":"ok"}',true)""")
    sql(client, f'CREATE INDEX bad ON filtered (({USERNAME}))', '22P02')
    sql(client, "SELECT 'bad'::regclass", '42P01')
    for table, indexes in INDEXES.items():
        for name, keys, predicate, included in indexes:
            statement = f'CREATE INDEX ON public.{table} USING btree ({keys})'
            if included:
                statement += f' INCLUDE ({included})'
            if predicate:
                statement += f' WHERE {predicate}'
            sql(client, statement)
            assert sql(client, f"SELECT '{name}'::regclass") == [[name]]

    data = ('6\t1\t{"username":"雪"}\tt\tf\t25\t2025-01-07\t雪\n'
            '7\t1\t{"username":""}\tf\tf\t9\t2025-01-06\t\\N\n'
            '8\t1\t{"username":32}\tt\tf\t12\t2025-01-09\tnumber\n')
    assert error_code(copy(client, 'notices', data.encode(), chunk=1)) is None
    sql(client, 'BEGIN')
    sql(client, 'DROP INDEX notices_expr_idx')
    sql(client, "INSERT INTO notices VALUES (9,1,'{}',true,false,4,NULL,NULL)")
    sql(client, 'ROLLBACK')
    assert sql(client, "SELECT 'notices_expr_idx'::regclass") == [['notices_expr_idx']]
    sql(client, "INSERT INTO filtered VALUES (3,'bad',false),(4,'{}',true)")
    sql(client, "INSERT INTO filtered VALUES (5,'{}',true),(6,'bad',true)", '22P02')
    assert error_code(copy(client, 'filtered', b'5\t{}\tt\n6\tbad\tt\n', chunk=1)) == '22P02'
    assert sql(client, 'SELECT pos FROM filtered ORDER BY pos') == [[str(i)] for i in range(5)]


def append(client):
    sql(client, """INSERT INTO notices VALUES
        (9,1,'{"username":"A"}',true,false,19,'2025-01-10','after'),
        (10,2,'{"username":true}',false,NULL,NULL,NULL,'boolean')""")
    sql(client, """INSERT INTO filtered VALUES (5,'{"username":"a"}',true),(6,'bad',NULL)""")


def expected_indexes(client):
    expected = {}
    for table, indexes in INDEXES.items():
        for name, keys, predicate, included in indexes:
            fields = f'pos,{included}' if included else 'pos'
            where = f'WHERE {predicate}' if predicate else ''
            ordered = sql(client, f'SELECT {fields} FROM {table} {where} ORDER BY {keys},pos')
            payloads = None
            if included:
                payloads = [['Null' if note is None else {'Text': note}] for _, note in ordered]
            expected[name] = ([int(row[0]) for row in ordered], payloads)
    return expected


class ExpressionBtreeTest(unittest.TestCase):
    def test_persisted_keys(self):
        with tempfile.TemporaryDirectory(prefix='squeal-expr-') as temporary:
            base = Path(temporary)
            pg = reference(base)
            try:
                with closing(NamedClient(pg.port)) as client:
                    populate(client)
                    before = expected_indexes(client)
                    append(client)
                    after = expected_indexes(client)
                    originals = {t: sql(client, f'SELECT * FROM {t} ORDER BY pos') for t in INDEXES}
            finally:
                pg.kill()
            for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
                root = base / layout
                with self.subTest(layout=layout):
                    for write, expected in [(populate, before), (append, after)]:
                        server = storage.Server(root, base, layout=layout, checkpoint=checkpoint)
                        try:
                            with closing(NamedClient(server.port)) as client:
                                write(client)
                                if write == append:
                                    for table in INDEXES:
                                        self.assertEqual(sql(client, f'SELECT * FROM {table} ORDER BY pos'),
                                                         originals[table])
                        finally:
                            server.kill()
                        filename = 'checkpoint' if checkpoint == 1 else 'wal'
                        tables = storage.StorageTest().latest_catalog(root, filename)['tables']
                        actual = {}
                        for table in INDEXES:
                            for index in tables[table]['ordered_indexes']:
                                payloads = index.get('include', {}).get('payloads')
                                actual[index['name']] = (index['positions'], payloads)
                        self.assertEqual(actual, expected)


if __name__ == '__main__':
    unittest.main()
