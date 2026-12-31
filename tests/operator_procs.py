"""Compare operator descriptions and aggregate signatures against PostgreSQL."""
from pathlib import Path
import tempfile

from operator_sanity import SOURCE
from routine_languages import run
from storage import Server
from transaction_timeout_reference import reference


def queries():
    source = SOURCE.read_text().splitlines()
    for line in (769, 790, 1142):
        sql = '\n'.join(source[line - 1:]).split(';', 1)[0]
        assert sql.startswith(('WITH funcdescs', 'SELECT p1.oid::regprocedure')), line
        yield sql
    yield """SELECT oid, proname, proargtypes, prorettype, prosrc, provariadic,
                    proargmodes, proargnames, proallargtypes, prosupport::oid
             FROM pg_proc WHERE oid IN (125,131,134,378,379,1035,1036,1037,
             3217,3634,3635,3940,3951,3953,6378,6379) ORDER BY oid"""
    yield """SELECT 'count("any")'::regprocedure::oid, 'count()'::regprocedure::oid,
                    'sum(integer)'::regprocedure::oid, 2108::regprocedure"""


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='operator-procs-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = [(sql, run(pg.port, sql)) for sql in queries()]
        finally:
            pg.kill()
        sq = Server(root / 'native', root)
        try:
            for sql, rows in expected:
                actual = run(sq.port, sql)
                assert actual == rows, (sql, set(actual) - set(rows), set(rows) - set(actual))
            print(len(expected), 'built-in catalog comparisons matched PostgreSQL')
        finally:
            sq.kill()
