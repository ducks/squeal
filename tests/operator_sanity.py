"""Compare the pinned built-in alias, leakproof and large object catalog queries."""
from pathlib import Path
import tempfile

from routine_languages import run
from storage import ROOT, Server
from transaction_timeout_reference import reference

SOURCE = ROOT / '.cache/core-reference/postgresql-18.7/src/test/regress/sql/opr_sanity.sql'


def queries():
    source = SOURCE.read_text().splitlines()
    for line in (78, 93, 120, 133, 146, 159, 168, 177, 186, 195, 204, 374, 381, 396, 403, 417, 437):
        sql = '\n'.join(source[line - 1:]).split(';', 1)[0]
        assert sql.lower().startswith('select'), line
        yield sql
    yield """SELECT oid, proname, proargtypes, prorettype, prosrc, proleakproof,
                    provolatile, proparallel, proisstrict, prosupport::oid
             FROM pg_proc WHERE pronamespace = 11 AND proleakproof ORDER BY oid"""
    yield """SELECT 'int4eq'::regproc::oid, 'lo_get(oid)'::regprocedure::oid,
                    'lo_get(oid, bigint, integer)'::regprocedure::oid,
                    'btequalimage'::regproc::oid, 3458::regproc, 3459::regproc"""


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='operator-sanity-') as tmp:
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
