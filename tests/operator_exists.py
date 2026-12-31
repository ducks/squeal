"""Compare operator family coverage and mixed EXISTS predicates to PostgreSQL."""
from pathlib import Path
import tempfile

from regress_module import MODULE
from routine_languages import run
from storage import ROOT, Server
from transaction_timeout_reference import reference

SOURCE = ROOT / '.cache/core-reference/postgresql-18.7/src/test/regress/sql/opr_sanity.sql'


def queries():
    yield (f"CREATE FUNCTION binary_coercible(oid,oid) RETURNS bool AS '{MODULE}', "
           "'binary_coercible' LANGUAGE C STRICT STABLE PARALLEL SAFE")
    source = SOURCE.read_text().splitlines()
    for line in (1280, 1293):
        sql = '\n'.join(source[line - 1:]).split(';', 1)[0]
        assert sql.startswith('SELECT'), line
        yield sql
    yield 'CREATE TABLE probes(id integer, family integer, cutoff integer)'
    yield 'CREATE TABLE candidates(family integer, tag integer, score integer)'
    yield 'INSERT INTO probes VALUES (1,1,5),(2,1,10),(3,2,2),(4,NULL,1),(5,2,NULL)'
    yield 'INSERT INTO candidates VALUES (1,1,2),(1,1,7),(3,3,20),(NULL,4,9)'
    for predicate in ('c.family = p.family AND c.score > p.cutoff',
                      'c.family = p.family AND c.tag = p.id AND score > cutoff',
                      'c.family = p.family AND family = 1'):
        for op in ('EXISTS', 'NOT EXISTS'):
            yield (f'SELECT p.id FROM probes p WHERE {op} '
                   f'(SELECT 1 FROM candidates c WHERE {predicate}) ORDER BY p.id')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='operator-exists-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = [(sql, run(pg.port, sql)) for sql in queries()]
        finally:
            pg.kill()
        sq = Server(root / 'native', root, extra=['--regress-module', str(MODULE)])
        try:
            for sql, rows in expected:
                actual = run(sq.port, sql)
                assert actual == rows, (sql, actual, rows)
            print(len(expected), 'statements matched PostgreSQL')
        finally:
            sq.kill()
