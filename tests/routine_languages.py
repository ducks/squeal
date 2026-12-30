"""Check pg_proc language and variadic metadata by OID against PostgreSQL."""
from pathlib import Path
import subprocess
import tempfile

from storage import PSQL, Server
from transaction_timeout_reference import reference


def run(port, sql):
    result = subprocess.run(
        [PSQL, '-XAtw', '-v', 'ON_ERROR_STOP=1', '-h', '127.0.0.1',
         '-p', str(port), '-U', 'tester', '-d', 'postgres', '-c', sql],
        capture_output=True, text=True, timeout=15)
    assert result.returncode == 0, (sql, result.stderr)
    return result.stdout.splitlines()


def inventory(port):
    rows = run(port, "SELECT oid, proname, prolang, provariadic FROM pg_proc WHERE pronamespace=11")
    return {oid: metadata for oid, *metadata in (row.split('|') for row in rows)}


def routines(port, create):
    if create:
        run(port, "CREATE FUNCTION sum_one(int) RETURNS int LANGUAGE sql AS $$SELECT $1 + 1$$")
        run(port, """CREATE FUNCTION sum_two(int) RETURNS int LANGUAGE plpgsql
                    AS $$BEGIN RETURN $1 + 2; END$$""")
        run(port, """CREATE FUNCTION row_trigger() RETURNS trigger LANGUAGE plpgsql
                    AS $$BEGIN RETURN NEW; END$$""")
        run(port, "CREATE TYPE sample")
        run(port, """CREATE FUNCTION sample_in(cstring) RETURNS sample
                    STRICT IMMUTABLE LANGUAGE internal AS 'int4in'""")
    return run(port, """SELECT proname,prolang,provariadic FROM pg_proc
        WHERE proname IN ('sum_one','sum_two','row_trigger','sample_in')
        ORDER BY proname""")


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='routine-languages-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = inventory(pg.port)
            user = routines(pg.port, True)
            assert len(user) == 4
        finally:
            pg.kill()
        for create in (True, False):
            sq = Server(root / 'native', root)
            try:
                actual = inventory(sq.port)
                assert len(actual) >= 407
                for oid, row in actual.items():
                    assert row == expected[oid], (oid, row, expected[oid])
                got = routines(sq.port, create)
                assert got == user, (got, user)
            finally:
                sq.kill()
        print(len(actual), 'builtins and', len(user), 'user routines matched including restart')
