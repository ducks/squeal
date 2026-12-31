"""Compare atomic PL/pgSQL INSERT blocks with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not restart:
            check("""CREATE FUNCTION populate() RETURNS void LANGUAGE plpgsql AS $$
                     BEGIN
                       INSERT INTO parent VALUES (1), (100), (150);
                       INSERT INTO child VALUES (1), (100), (150);
                     END $$""")
            check("CREATE TABLE parent (id int PRIMARY KEY)")
            check("CREATE TABLE child (id int REFERENCES parent)")
            check("BEGIN")
            check("SELECT populate()")
            check("SELECT * FROM child ORDER BY id")
            check("ROLLBACK")
            check("SELECT count(*) FROM parent")
            check("SELECT count(*) FROM child")
            check("CREATE TABLE audit_table (id serial, msg text)")
            check("""CREATE FUNCTION duplicate() RETURNS void LANGUAGE plpgsql AS $$
                     BEGIN
                       INSERT INTO audit_table(msg) VALUES ('ok; still one string');
                       INSERT INTO parent VALUES (12), (12);
                     END; $$""")
            check("SELECT duplicate()", "23505")
            check("SELECT count(*) FROM audit_table")
            check("SELECT count(*) FROM parent")
            check("SELECT nextval('audit_table_id_seq')")
        else:
            check("SELECT populate() AS populated")
            check("SELECT * FROM parent ORDER BY id")
            check("SELECT * FROM child ORDER BY id")
            check("BEGIN")
            check("SAVEPOINT retry")
            check("SELECT populate()", "23505")
            check("ROLLBACK TO retry")
            check("TRUNCATE parent, child")
            check("SELECT populate()")
            check("COMMIT")
            check("SELECT * FROM child ORDER BY id")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-routine-inserts-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'routine INSERT observations matched PostgreSQL')


if __name__ == '__main__':
    main()
