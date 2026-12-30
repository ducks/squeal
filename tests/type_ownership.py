"""Compare type ownership through restart."""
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

        procedure = "SELECT pg_get_userbyid(proowner) FROM pg_proc WHERE proname='idle'"
        types = ("SELECT typname, pg_get_userbyid(typowner) FROM pg_type "
                 "WHERE typname IN ('paint','span','coords') ORDER BY typname")
        composite = ("SELECT typowner = relowner,relkind,typrelid <> t.oid "
                     "FROM pg_type t JOIN pg_class c ON typrelid = c.oid WHERE typname='coords'")
        if not restarted:
            check("CREATE ROLE maker")
            check("CREATE ROLE successor")
            check("GRANT CREATE ON SCHEMA public TO PUBLIC")
            check("SET ROLE maker")
            check("CREATE TYPE paint AS ENUM ('red', 'blue')")
            check("CREATE TYPE span AS RANGE (subtype=int4)")
            check("CREATE TYPE coords AS (x int, y int)")
            check("CREATE FUNCTION idle() RETURNS void LANGUAGE plpgsql AS $$ BEGIN END; $$")
            check("RESET ROLE")
            check(types)
            check(procedure)
            check(composite)
            check("SELECT '(1,4]'::span::text")
            check("SELECT idle()")
        else:
            check(types)
            check(procedure)
            check(composite)
            check("BEGIN")
            check("REASSIGN OWNED BY maker TO successor")
            check(types)
            check(procedure)
            check("ROLLBACK")
            check(types)
            check(procedure)
            check("REASSIGN OWNED BY maker TO successor")
            check("DROP ROLE maker")
            check("DROP ROLE successor", "2BP01")
            check(types)
            check(procedure)
            check(composite)
            check("DROP OWNED BY successor")
            check(types)
            check(procedure)
            check(composite)
            check("SELECT idle()", "42883")
            check("DROP ROLE successor")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-type-ownership-') as tmp:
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
        print(len(expected), 'type ownership observations matched PostgreSQL')


if __name__ == '__main__':
    main()
