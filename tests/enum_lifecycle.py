"""Compare enum renames, dropped identities, defaults, rollback and stored ordering."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def inspect(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            errors = [tuple(e['fields'].get(k) for k in 'CMDHP') for e in events if e['tag'] in 'EN']
            records.append((sql, rows(events), errors))

        def ids(name='feeling'):
            events = query(client, f"SELECT enumlabel, oid FROM pg_enum WHERE enumtypid='{name}'::regtype")
            assert not error_code(events), events
            return dict(rows(events))

        if not restart:
            check("CREATE TYPE mood AS ENUM ('ok','great')")
            check("CREATE TABLE feelings (x mood DEFAULT 'great', y mood[])")
            check("INSERT INTO feelings VALUES ('great','{ok,great}'),('ok',NULL)")
            check("CREATE INDEX status_hash ON feelings USING hash (x)")
            check("ALTER TYPE mood ADD VALUE 'fine' BEFORE 'great'")
            check("INSERT INTO feelings VALUES ('fine','{fine,great}')")
            before = ids('mood')
            check("BEGIN")
            check("ALTER TYPE mood RENAME TO feeling")
            check("ALTER TYPE feeling ADD VALUE 'new'")
            check("SELECT 'new'::feeling")
            check("ROLLBACK")
            check("BEGIN")
            check("ALTER TYPE mood RENAME VALUE 'great' TO 'wonderful'")
            check("SELECT x,y FROM feelings ORDER BY x")
            check("ROLLBACK")
            check("SELECT x,y FROM feelings ORDER BY x")
            check("ALTER TYPE public.mood RENAME TO feeling")
            check("ALTER TYPE feeling RENAME VALUE 'great' TO 'excellent'")
            check("ALTER TYPE feeling RENAME VALUE 'fine' TO 'fair'")
            check("ALTER TYPE feeling RENAME VALUE 'great' TO 'ok'")
            check("ALTER TYPE feeling RENAME VALUE 'ok' TO 'fair'")
            check("INSERT INTO feelings DEFAULT VALUES")
            after = ids()
            assert after == {'ok': before['ok'], 'fair': before['fine'], 'excellent': before['great']}
            check("CREATE TYPE scratch AS ENUM ('x')")
            check("BEGIN")
            check("DROP TYPE scratch")
            check("ROLLBACK")
            check("SELECT enum_range(NULL::scratch)")
            check("DROP TYPE scratch RESTRICT")
            check("BEGIN")
            check("CREATE TYPE scratch AS ENUM ('good')")
            check("ALTER TYPE scratch RENAME TO other")
            check("ALTER TYPE other ADD VALUE 'bad'")
            check("SELECT enum_range(NULL::other)")
            check("ROLLBACK")
            check("CREATE TYPE kept AS ENUM ('blue')")
            check("CREATE TABLE kept_rows (color kept)")
            check("DROP TYPE kept")
            check("DROP TABLE kept_rows")
            check("DROP TYPE kept")
        check("SELECT count(*) FROM pg_type WHERE typname IN ('scratch','kept','mood','other')")
        check("SELECT enumlabel, enumsortorder FROM pg_enum WHERE enumtypid='feeling'::regtype ORDER BY 2")
        check("SELECT enum_range(NULL::feeling)")
        check("SELECT x FROM feelings WHERE x='excellent'")
        check("SELECT x,y FROM feelings ORDER BY x,y")
        check("SELECT pg_get_expr(adbin,adrelid) FROM pg_attrdef WHERE adrelid='feelings'::regclass")
        return records, ids()


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-enum-lifecycle-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected, _ = inspect(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual, identities = inspect(db.port)
        finally:
            db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        db = Server(base / 'native', base)
        try:
            restored, persistent = inspect(db.port, True)
            assert persistent == identities
            assert restored == expected[-len(restored):]
        finally:
            db.kill()
        print(len(actual), 'enum lifecycle comparisons and restart checks passed')


if __name__ == '__main__':
    main()
