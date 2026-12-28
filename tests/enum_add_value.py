"""Compare enum placement, unsafe use, durable identities and stored ordering."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def inspect(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            errors = [tuple(e['fields'].get(k) for k in 'CMDHP') for e in events if e['tag'] in 'EN']
            records.append((sql, rows(events), errors))

        def ids():
            events = query(client, "SELECT enumlabel, oid FROM pg_enum WHERE enumtypid='mood'::regtype")
            assert not error_code(events), events
            return dict(rows(events))

        if not restart:
            source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/enum.sql'
            script = source.read_text()
            section = script[script.index('CREATE TYPE planets'):script.index('-- Basic table creation')]
            for sql in re.sub('--[^\n]*', '', section).split(';'):
                if sql.strip():
                    check(sql.strip())
            check("CREATE TYPE mood AS ENUM ('ok','great')")
            check("CREATE TABLE feelings (x mood DEFAULT 'great', y mood[])")
            check("INSERT INTO feelings VALUES ('great','{ok,great}'),('ok',NULL)")
            before = ids()
            check("ALTER TYPE public.mood ADD VALUE 'sad' BEFORE 'ok'")
            check("ALTER TYPE mood ADD VALUE 'good' BEFORE 'great'")
            check("INSERT INTO feelings VALUES ('good','{good}'),('sad',NULL)")
            check("ALTER TYPE mood ADD VALUE 'fine' AFTER 'ok'")
            check("INSERT INTO feelings VALUES ('fine',NULL),(DEFAULT,'{great}')")
            check("BEGIN")
            check("ALTER TYPE mood ADD VALUE 'new'")
            check("SAVEPOINT x")
            for expr in ["'new'::mood", "enum_last(NULL::mood)", "enum_range(NULL::mood)"]:
                check(f"SELECT {expr}")
                check("ROLLBACK TO x")
            check("COMMIT")
            check("BEGIN")
            check("CREATE TYPE scratch AS ENUM ()")
            check("ALTER TYPE scratch ADD VALUE 'b'")
            check("SELECT enum_range(NULL::scratch)")
            check("ROLLBACK")
            check("BEGIN")
            check("ALTER TYPE mood ADD VALUE 'temp'")
            aborted = ids()['temp']
            check("ROLLBACK")
            assert 'temp' not in ids()
            check("ALTER TYPE mood ADD VALUE 'temp'")
            assert aborted != ids()['temp']
            assert len(before) == 2 and before.items() <= ids().items()
        check("SELECT enumlabel, enumsortorder FROM pg_enum WHERE enumtypid='insenum'::regtype ORDER BY 2")
        check("SELECT enum_range(NULL::insenum)")
        check("SELECT enum_range(NULL::mood)")
        check("SELECT enum_range('ok'::mood, 'great'::mood)")
        check("SELECT x,y FROM feelings ORDER BY x,y")
        check("SELECT 'new'::mood, 'good'::mood > 'fine'::mood")
        return records, ids()


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-add-enum-') as tmp:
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
        print(len(actual), 'enum insertion comparisons and restart checks passed')


if __name__ == '__main__':
    main()
