"""Compare UTF-8 char_length and the captured partial index with PostgreSQL."""
import json
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import copy, error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server, StorageTest
from transaction_timeout_reference import reference


PREDICATE = '((value IS NOT NULL) AND (char_length(value) < 400))'
TABLE = 'topic_custom_fields'
INDEX = 'topic_custom_fields_value_key_idx'


def observe(port):
    statements = []
    protocols = []
    with closing(Client(port)) as client:
        def sql(statement, code=None):
            events = query(client, statement)
            assert error_code(events) == code, (statement, events)
            statements.append((statement, code, rows(events)))

        sql("SELECT char_length(''), char_length(NULL), char_length('  x  ')")
        sql("SELECT char_length('aé雪𐐀'::text), char_length('a\u0301'::varchar(3))")
        sql("""SELECT "char_length"('abc'::varchar), pg_catalog.char_length('a雪')""")
        sql("SELECT char_length(left('é雪xy',-1))")
        sql("""SELECT char_length('a雪'::name), char_length('z'::"char")""")
        sql("SELECT 1381::regproc")
        sql("SELECT 'char_length'::regproc", '42725')
        sql("SELECT 'pg_catalog.char_length'::regproc", '42725')
        for args in ['', '1', 'false', "'a',1"]:
            sql(f'SELECT char_length({args})', '42883')
        sql(f'CREATE TABLE {TABLE} (pos int, value text, name varchar(50))')
        sql(f"INSERT INTO {TABLE} VALUES (0,NULL,'same'),(1,'{'雪' * 399}','same'),"
            f"(2,'{'é' * 400}','same'),(3,'{'x' * 401}','same')")
        sql(f'CREATE INDEX {INDEX} ON public.{TABLE} USING btree (value, name) WHERE {PREDICATE}')
        sql(f'CREATE UNIQUE INDEX short_names ON {TABLE} (name) WHERE {PREDICATE}')
        sql(f'CREATE INDEX short_tags ON {TABLE} (pos) WHERE char_length(name) < 4')
        sql(f"INSERT INTO {TABLE} VALUES (4,'','same')", '23505')
        sql(f"INSERT INTO {TABLE} VALUES (4,'','new')")
        data = f"5\t{'𐐀' * 400}\tsame\n6\t{'𐐀' * 399}\tabc\n7\t\\N\tz\n"
        events = copy(client, TABLE, data.encode(), chunk=31)
        assert error_code(events) is None, events
        sql(f'CREATE VIEW lengths AS SELECT pos,char_length(value) AS n FROM {TABLE}')
        sql('SELECT * FROM lengths ORDER BY pos')
        for binary in [False, True]:
            events = client.parse('SELECT char_length($1)')
            assert error_code(events) is None, events
            events = client.describe('S')
            assert events[0]['parameter_oids'] == [25] and events[1]['columns'][0]['oid'] == 23, events
            fmt = [int(binary)]
            events += client.bind(['雪é𐐀'.encode()], fmt, fmt)
            events += client.describe('P')
            events += client.execute()
            assert error_code(events) is None, events
            protocols.append(frames(events))
            client.sync()
    return statements, protocols


def after_restart(port):
    with closing(Client(port)) as client:
        for value, code in [('é' * 399, '23505'), ('é' * 400, None)]:
            events = query(client, f"INSERT INTO {TABLE} VALUES (8,'{value}','same')")
            assert error_code(events) == code, events
        events = query(client, 'SELECT * FROM lengths ORDER BY pos')
        assert error_code(events) is None, events
        return rows(events)


def check():
    with tempfile.TemporaryDirectory(prefix='squeal-char-length-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
            lengths = after_restart(pg.port)
            positions = {}
            with closing(Client(pg.port)) as client:
                for name, condition, order in [(INDEX, PREDICATE, 'value,name,pos'),
                                               ('short_tags', 'char_length(name) < 4', 'pos')]:
                    events = query(client, f'SELECT pos FROM {TABLE} WHERE {condition} ORDER BY {order}')
                    assert error_code(events) is None, events
                    positions[name] = [int(row[0]) for row in rows(events)]
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            root = base / layout
            server = Server(root, base, layout=layout, checkpoint=checkpoint)
            try:
                actual = observe(server.port)
                assert actual == expected, (actual, expected)
            finally:
                server.kill()
            server = Server(root, base, layout=layout, checkpoint=checkpoint)
            try:
                assert after_restart(server.port) == lengths
            finally:
                server.kill()
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            table = StorageTest().latest_catalog(root, filename)['tables'][TABLE]
            stored = {idx['name']: idx['positions'] for idx in table['ordered_indexes']}
            assert stored == positions, (stored, positions)
    return dict(statements=len(expected[0]) + 3, prepared=len(expected[1]), copies=1,
                restarts=2, positions=positions, upstream_pass_credit=0)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
