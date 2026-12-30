"""Check every advertised built-in type and its input routine on both engines."""
import json
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def execute(client, sql):
    events = query(client, sql)
    assert error_code(events) is None, (sql, events)
    return rows(events)


def compare(reference_client, native):
    def check(sql):
        expected = execute(reference_client, sql)
        actual = execute(native, sql)
        assert actual == expected, (sql, actual, expected)
        return actual

    identities = execute(native, 'SELECT oid FROM pg_type WHERE oid < 16384 AND oid <> 8000 ORDER BY oid')
    assert len(identities) == len({oid for oid, in identities}) >= 34
    # Compare every identity within the parser's 128-element IN limit.
    types, inputs = [], []
    for i in range(0, len(identities), 128):
        ids = ','.join(str(int(oid)) for oid, in identities[i:i+128])
        types.extend(check('SELECT t.oid,t.typname,t.typelem,t.typdelim,t.typinput,r.rngsubtype,t.typtype,t.typbasetype '
                      f'FROM pg_type t LEFT JOIN pg_range r ON t.oid=r.rngtypid WHERE t.oid IN ({ids}) ORDER BY t.oid'))
        inputs.extend(check('SELECT t.oid,t.typname,p.oid,p.proname,p.pronamespace,p.prorettype,p.pronargs,p.prosrc,'
                       'p.provolatile,p.proisstrict,p.prosecdef,p.proparallel,p.prokind,p.proretset '
                       f'FROM pg_type t JOIN pg_proc p ON p.oid=t.typinput WHERE t.oid IN ({ids}) ORDER BY t.oid'))
    assert len(identities) == len(types) == len(inputs)
    for sql in ["CREATE TYPE public.mood AS ENUM ('happy','sad')", 'BEGIN', 'CREATE EXTENSION hstore']:
        check(sql)
    dynamic = ('SELECT t.typname,p.proname,p.pronargs,p.provolatile,p.proisstrict,p.proparallel '
               "FROM pg_type t JOIN pg_proc p ON p.oid=t.typinput WHERE t.typname IN ('mood','hstore') "
               'ORDER BY t.typname')
    assert len(check(dynamic)) == 2
    check('ROLLBACK')
    assert len(check(dynamic)) == 1
    check('CREATE EXTENSION hstore')
    assert len(check(dynamic)) == 2
    check("SELECT t.typname FROM pg_type t JOIN pg_proc p ON t.typinput=p.oid "
          "WHERE p.prorettype=t.oid AND p.proname='hstore_in'")
    return len(inputs)


def qualify():
    with tempfile.TemporaryDirectory(prefix='squeal-discovery-') as directory:
        base = Path(directory)
        pg = reference(base)
        try:
            sq = Server(base / 'store', base)
            try:
                with closing(NamedClient(pg.port)) as ref, closing(NamedClient(sq.port)) as native:
                    count = compare(ref, native)
            finally:
                sq.kill()
        finally:
            pg.kill()
        sq = Server(base / 'store', base)
        try:
            with closing(NamedClient(sq.port)) as client:
                join = ('SELECT t.typname,p.proname FROM pg_type t JOIN pg_proc p ON p.oid=t.typinput '
                        "WHERE t.typname IN ('hstore','mood','vector','halfvec') ORDER BY t.typname")
                restored = [['hstore', 'hstore_in'], ['mood', 'enum_in']]
                assert execute(client, join) == restored
                execute(client, 'CREATE EXTENSION vector')
                assert execute(client, join) == [['halfvec', 'halfvec_in'], *restored, ['vector', 'vector_in']]
        finally:
            sq.kill()
    return {'builtin_types_compared': count, 'upstream_pass_credit': 0}


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
