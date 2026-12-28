"""Compare replica identity through restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields, rows(events), code))

        mode = "SELECT relreplident FROM pg_class WHERE relname='docs'"
        count = ("SELECT count(*) FROM pg_index WHERE indrelid='docs'::regclass "
                 "AND indisreplident")
        alter = "ALTER TABLE docs REPLICA IDENTITY "
        if not restarted:
            check("CREATE TABLE docs(id int primary key, n int not null, v int)")
            check("CREATE UNIQUE INDEX docs_n ON docs(n)")
            check("CREATE INDEX docs_n2 ON docs(n)")
            check("CREATE UNIQUE INDEX docs_nv ON docs(n,v)")
            check(mode)
            check(count)
            check(alter + "USING INDEX absent", "42704")
            check(alter + "USING INDEX docs_n2", "42809")
            check(alter + "USING INDEX docs_nv", "42809")
            check(alter + "USING INDEX docs_pkey")
            check(mode)
            check(count)
            check(alter + "USING INDEX docs_n")
            check("ALTER TABLE docs ALTER n DROP NOT NULL","42P16")
            check("BEGIN")
            check(alter + "DEFAULT")
            check(count)
            check("ROLLBACK")
        else:
            check(mode)
            check(count)
            for option in ("FULL","NOTHING","DEFAULT","USING INDEX docs_n"):
                check(alter + option)
                check(mode)
                check(count)
            check("DROP INDEX docs_n")
            check(mode)
            check(count)
            check("CREATE UNIQUE INDEX docs_n ON docs(n)")
            check(count)
            check("ALTER TABLE docs ALTER n DROP NOT NULL")
            check("CREATE TABLE versions(id int NOT NULL UNIQUE)")
            check("ALTER TABLE versions REPLICA IDENTITY USING INDEX versions_id_key")
            check("ALTER TABLE versions ALTER COLUMN id TYPE bigint")
            check("ALTER TABLE versions ALTER id DROP NOT NULL","42P16")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-replica-identity-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in [False, True]:
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart))
            finally:
                db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'replica identity observations matched PostgreSQL')


if __name__ == '__main__':
    main()
