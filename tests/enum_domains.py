"""Compare enum domains with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        base_oid = None
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], 'shade' if c['oid']==base_oid else c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields if not code else [], rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TYPE shade AS ENUM ('orange','rust','sky')")
        base_oid = int(rows(query(client, "SELECT 'shade'::regtype::oid"))[0][0])
        assert base_oid >= 16384
        check("CREATE DOMAIN warm AS shade CHECK (VALUE IN ('orange','rust'))")
        check("SELECT 'rust'::warm, NULL::warm, 'orange'::shade::warm")
        check("SELECT 'sky'::warm", '23514')
        check("SELECT 'sky'::shade::warm", '23514')
        check("SELECT 'invalid'::warm", '22P02')
        check("CREATE TABLE swatch (c warm)")
        check("INSERT INTO swatch VALUES ('rust')")
        check("INSERT INTO swatch VALUES ('sky')", '23514')
        check("SELECT c FROM swatch")
        check("DROP TABLE swatch")
        check("DROP TYPE shade", '2BP01')
        check("BEGIN")
        check("ALTER TYPE shade RENAME VALUE 'rust' TO 'red'")
        check("SELECT 'red'::warm")
        check("ROLLBACK")
        check("SELECT 'rust'::warm")
        check("DROP DOMAIN warm")
        check("DROP TYPE shade")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-advisory-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'enum domains observations matched PostgreSQL')


if __name__ == '__main__':
    main()
