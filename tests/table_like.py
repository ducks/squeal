"""Check CREATE TABLE LIKE column metadata, constraints and recovery against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                error = next(e['fields'] for e in events if e['tag'] == 'E')
                results.append((sql, code, error['M'], error.get('D') if code == '23514' else None, error.get('P')))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events)))

        check("CREATE TABLE inhx (xx text DEFAULT 'text')")
        check("CREATE TABLE ctla (aa TEXT)")
        check("CREATE TABLE ctlb (bb TEXT) INHERITS (ctla)")
        check("CREATE TABLE foo (LIKE nonexistent)", "42P01")
        check("CREATE TABLE inhe (ee text, LIKE inhx) inherits (ctlb)")
        check("INSERT INTO inhe VALUES ('ee-col1', 'ee-col2', DEFAULT, 'ee-col4')")
        for table in ['inhe', 'inhx', 'ctlb', 'ctla']:
            check(f"SELECT * FROM {table}")
        check("CREATE TABLE inhf (LIKE inhx, LIKE inhx)", "42701")
        check("CREATE TABLE inhf (LIKE inhx INCLUDING DEFAULTS INCLUDING CONSTRAINTS)")
        check("INSERT INTO inhf DEFAULT VALUES")
        check("SELECT * FROM inhf")
        check("ALTER TABLE inhx ADD CONSTRAINT foo CHECK (xx = 'text')")
        check("ALTER TABLE inhx ADD PRIMARY KEY (xx)")
        check("CREATE TABLE inhg (LIKE inhx)")
        check("INSERT INTO inhg VALUES ('foo')")
        check("INSERT INTO inhg VALUES (NULL)", "23502")
        check("ALTER TABLE inhg ADD CONSTRAINT foo CHECK (xx='abc')", "23514")
        check("ALTER TABLE inhg ADD CONSTRAINT foo CHECK (xx='foo')")
        check("DROP TABLE inhg")
        check("CREATE TABLE inhg (x text, LIKE inhx INCLUDING CONSTRAINTS, y text)")
        for _ in range(2):
            check("INSERT INTO inhg VALUES ('x', 'text', 'y')")
        check("INSERT INTO inhg VALUES ('x', 'foo', 'y')", "23514")
        check("SELECT * FROM inhg")
        check("COMMENT ON COLUMN inhx.xx IS 'copied'")
        check("INSERT INTO inhx DEFAULT VALUES")
        check("CREATE TABLE ix (n int, LIKE public.inhx INCLUDING ALL)")
        check("SELECT * FROM ix")
        check("INSERT INTO ix (n) VALUES (1)")
        check("INSERT INTO ix (n) VALUES (2)", "23505")
        check("CREATE TABLE misc (n varchar(7) DEFAULT 'ok')")
        check("CREATE TABLE mix (LIKE misc INCLUDING DEFAULTS, y int, "
              "LIKE inhx INCLUDING ALL EXCLUDING INDEXES EXCLUDING CONSTRAINTS)")
        check("INSERT INTO mix (y,xx) VALUES (1,'a'),(2,'a')")
        check("COMMENT ON COLUMN inhx.xx IS 'changed'")
        check("ALTER TABLE inhx ALTER COLUMN xx SET DEFAULT 'changed'")
        check("DROP TABLE inhx")
        check("INSERT INTO inhf DEFAULT VALUES")
        check("INSERT INTO ix VALUES (3, 'bad')", "23514")
        check("BEGIN")
        check("CREATE TABLE ephemeral (LIKE ix INCLUDING ALL)")
        check("ROLLBACK")
        check("CREATE TABLE ephemeral (LIKE misc)")
        check("INSERT INTO ephemeral DEFAULT VALUES")
        check("SELECT * FROM ephemeral")
        check("CREATE TABLE seq_source (id serial)")
        check("CREATE TABLE seq_copy (LIKE seq_source INCLUDING DEFAULTS)")
        check("INSERT INTO seq_source DEFAULT VALUES")
        check("INSERT INTO seq_copy DEFAULT VALUES")
        check("CREATE TEMP TABLE scratch (n int)")
        check("CREATE TEMP TABLE working (LIKE scratch)")
        check("INSERT INTO working VALUES (42)")
        check("SELECT * FROM working")
        for sql in AFTER:
            check(sql)
    return results


AFTER = ["SELECT * FROM ix", "SELECT * FROM inhf", "SELECT * FROM mix ORDER BY y",
         "SELECT col_description('ix'::regclass,2)", "SELECT col_description('mix'::regclass,3)",
         "SELECT * FROM seq_source", "SELECT * FROM seq_copy"]


def unsupported(port):
    with closing(Client(port)) as client:
        assert not error_code(query(client, 'CREATE INDEX misc_n ON misc (n)'))
        for option in ('STATISTICS', 'COMPRESSION', 'STORAGE', 'INDEXES', 'ALL'):
            events = query(client, f'CREATE TABLE denied (LIKE misc INCLUDING {option})')
            assert error_code(events) == '0A000', events
        assert not error_code(query(client, 'CREATE TABLE denied (LIKE misc INCLUDING ALL EXCLUDING INDEXES)'))


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-table-like-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            sq = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
            try:
                actual = observe(sq.port)
                unsupported(sq.port)
            finally:
                sq.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            sq = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
            try:
                with closing(Client(sq.port)) as client:
                    for sql, _, values in expected[-len(AFTER):]:
                        events = query(client, sql)
                        assert not error_code(events) and rows(events) == values, events
            finally:
                sq.kill()
        print(len(expected), 'CREATE TABLE LIKE observations matched PostgreSQL, including recovery')
