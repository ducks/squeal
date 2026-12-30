"""Exercise range ownership, USAGE and temporary columns across role switches."""
from contextlib import closing
from pathlib import Path
import argparse
import tempfile

from copy_cases import query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements(restart, arrays):
    catalog = ("SELECT typname,pg_get_userbyid(typowner),typacl FROM pg_type "
               "WHERE typname IN ('span','parts') ORDER BY typname")
    if not restart:
        path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
        lines = path.read_text().splitlines()
        yield from [line for line in lines[705:713] if line]
        yield ("SELECT typname,pg_get_userbyid(typowner),typacl FROM pg_type "
               "WHERE typname IN ('textrange1','multitextrange1') ORDER BY typname")
        yield lines[714] if arrays else "CREATE TEMP TABLE test1(f1 multitextrange1)"
        yield "drop type textrange1"
        yield lines[715]
        yield lines[716] if arrays else "CREATE TEMP TABLE test2(f1 multitextrange1)"
        yield "CREATE TEMP TABLE forbidden(f1 textrange1)"
        yield from lines[718:722]
        yield 'CREATE ROLE maker'
        yield 'CREATE ROLE other'
        yield 'GRANT CREATE ON SCHEMA public TO other'
        yield 'CREATE TYPE span AS RANGE(subtype=int4,multirange_type_name=parts)'
        yield 'ALTER TYPE span OWNER TO maker'
        yield catalog
        yield 'SET ROLE maker'
        yield 'BEGIN'
        yield 'REVOKE USAGE ON TYPE span FROM public'
        yield catalog
        yield 'ROLLBACK'
        yield catalog
        yield 'REVOKE USAGE ON TYPE span FROM public'
        yield catalog
        yield 'RESET ROLE'
    else:
        yield catalog
        yield 'BEGIN'
        yield 'ALTER TYPE span OWNER TO other'
        yield catalog
        yield 'ROLLBACK'
        yield 'BEGIN'
        yield 'REASSIGN OWNED BY maker TO other'
        yield catalog
        yield 'ROLLBACK'
        yield catalog
        yield 'SET ROLE other'
        yield 'ALTER TYPE span OWNER TO other'
        yield 'DROP TYPE span'
        yield 'CREATE TEMP TABLE denied(f parts)'
        yield 'CREATE TABLE persistent_denied(f parts)'
        yield 'GRANT USAGE ON TYPE span TO other'
        yield 'RESET ROLE'
        yield 'SET ROLE maker'
        yield 'GRANT USAGE ON TYPE span TO other'
        yield 'RESET ROLE'
        yield catalog
        yield 'SET ROLE other'
        yield 'CREATE TABLE persistent_permitted(f parts)'
        yield 'DROP TABLE persistent_permitted'
        yield 'CREATE TEMP TABLE permitted(f parts)'
        yield 'DROP TABLE permitted'
        yield 'RESET ROLE'
        yield 'CREATE ROLE reader'
        yield 'GRANT other TO reader'
        yield 'SET ROLE reader'
        yield 'CREATE TEMP TABLE inherited(f parts)'
        yield 'DROP TABLE inherited'
        yield 'RESET ROLE'
        yield 'DROP ROLE reader'
        yield 'SET ROLE maker'
        yield 'REVOKE USAGE ON TYPE span FROM other'
        yield 'REVOKE USAGE ON TYPE span FROM maker'
        yield catalog
        yield 'CREATE TEMP TABLE denied(f parts)'
        yield 'GRANT USAGE ON TYPE span TO maker'
        yield 'CREATE TEMP TABLE restored(f span)'
        yield 'DROP TABLE restored'
        yield 'DROP TYPE span'
        yield 'RESET ROLE'
        yield 'REVOKE CREATE ON SCHEMA public FROM other'
        yield 'DROP ROLE other'
        yield 'DROP ROLE maker'


def observe(port, restart, arrays):
    results = []
    with closing(Client(port)) as client:
        for sql in statements(restart, arrays):
            events = query(client, sql)
            columns = [(c['name'], c['oid']) for e in events
                       if e['tag'] == 'T' for c in e['columns']]
            errors = [tuple(e['fields'].get(k) for k in 'CMDHPW')
                      for e in events if e['tag'] == 'E']
            commands = [e['command'] for e in events if e['tag'] == 'C']
            results.append((sql, columns, rows(events), commands, errors))
    return results


def main(arrays):
    with tempfile.TemporaryDirectory(prefix='squeal-range-owner-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, False, arrays) + observe(pg.port, True, arrays)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart, arrays))
            finally:
                db.kill()
        diff = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for pair in diff:
            print(pair)
        assert not diff, len(diff)
        print(len(actual), 'range privilege observations matched PostgreSQL')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--arrays', action='store_true')
    main(parser.parse_args().arrays)
