"""Check pg_proc implementation and argument metadata by OID against PostgreSQL."""
from pathlib import Path
import re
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


FIELDS = """proname, prolang, provariadic, pronargdefaults, proargdefaults IS NULL,
            probin, prosqlbody IS NOT NULL, proallargtypes, proargmodes, proargnames,
            proowner, procost, prorows, prosupport, prosupport::oid"""


def sanity(port):
    source = (Path(__file__).resolve().parents[1] /
              '.cache/core-reference/postgresql-18.7/src/test/regress/sql/opr_sanity.sql').read_text()
    checks = [q for q in re.findall(r"^SELECT p1.oid, p1.proname\nFROM pg_proc as p1\n[^;]*;", source, re.M | re.I)
              if any(field in q for field in ('procost', 'prosqlbody', 'proargdefaults', 'probin', 'array_length(proarg'))]
    checks.append(source.split('-- Check for prosupport functions with the wrong signature\n', 1)[1].split(';', 1)[0])
    assert len(checks) == 12, checks
    for q in checks:
        assert run(port, q) == [], q


def inventory(port):
    rows = run(port, f"SELECT oid, {FIELDS} FROM pg_proc WHERE pronamespace=11")
    links = run(port, """SELECT p.oid, s.oid, s.proname, s.prorettype, s.proargtypes
                        FROM pg_proc p JOIN pg_proc s ON p.prosupport=s.oid
                        WHERE p.oid IN (2147,2803,6179) ORDER BY p.oid""")
    assert len(links) == 3, links
    metadata = {oid: fields for oid, *fields in (row.split('|') for row in rows)}
    assert len(metadata) == len(rows), 'duplicate pg_proc OID'
    return links, metadata


def routines(port, create):
    if create:
        run(port, "CREATE FUNCTION sum_one(int) RETURNS int LANGUAGE sql AS $$SELECT $1 + 1$$")
        run(port, """CREATE FUNCTION sum_two(int) RETURNS int LANGUAGE plpgsql
                    AS $$BEGIN RETURN $1 + 2; END$$""")
        run(port, """CREATE FUNCTION row_trigger() RETURNS trigger LANGUAGE plpgsql
                    AS $$BEGIN RETURN NEW; END$$""")
        run(port, "CREATE FUNCTION mixed_out(a int, OUT c int, INOUT b int) LANGUAGE sql AS 'SELECT $2,$1'")
        run(port, "CREATE FUNCTION fixed_out() RETURNS TABLE(x int,y text) LANGUAGE sql AS $$SELECT 1,'foo'::text$$")
        run(port, "CREATE FUNCTION return_one(a int) RETURNS int LANGUAGE sql RETURN a + 1")
        run(port, "CREATE TYPE sample")
        run(port, """CREATE FUNCTION sample_in(cstring) RETURNS sample
                    STRICT IMMUTABLE LANGUAGE internal AS 'int4in'""")
    return run(port, f"""SELECT {FIELDS} FROM pg_proc
        WHERE proname IN ('sum_one','sum_two','row_trigger','sample_in','fixed_out','mixed_out','return_one')
        ORDER BY proname""")


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='routine-languages-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            sanity(pg.port)
            links, expected = inventory(pg.port)
            user = routines(pg.port, True)
            assert len(user) == 7
        finally:
            pg.kill()
        for create in (True, False):
            sq = Server(root / 'native', root)
            try:
                actual_links, actual = inventory(sq.port)
                assert actual_links == links, actual_links
                assert len(actual) >= 688
                for oid, row in actual.items():
                    assert row == expected[oid], (oid, row, expected[oid])
                sanity(sq.port)
                got = routines(sq.port, create)
                assert got == user, (got, user)
            finally:
                sq.kill()
        print(len(actual), 'builtins and', len(user), 'user routines matched including restart')
