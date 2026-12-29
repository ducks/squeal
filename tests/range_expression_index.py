"""Check same-column int4range expression indexes, mutation and recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, error=None):
            events = query(client, sql)
            assert error_code(events) == error, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events)))

        source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/rangetypes.sql'
        section = source.read_text().split('-- test elem <@ range operator')[1].split('RESET enable_seqscan')[0]
        sql = [s.strip() for s in section.split(';') if s.strip()]
        assert len(sql) == 8
        if not restart:
            for statement in sql:
                check(statement)
            check('INSERT INTO test_range_elem VALUES (null), (0), (-15), (12)')
            check('INSERT INTO test_range_elem VALUES (6), (2147483647)', '22003')
            check('UPDATE test_range_elem SET i=2147483640 WHERE i=5', '22003')
            check('UPDATE test_range_elem SET i=7 WHERE i=15')
            check('DELETE FROM test_range_elem WHERE i=12')
            check('CREATE INDEX narrower ON test_range_elem USING spgist (int4range(i,i+3))')
            check('CREATE INDEX empty_key ON test_range_elem USING spgist (int4range(i,i+0))')
            check('CREATE TABLE too_large (x int)')
            check('INSERT INTO too_large VALUES (2147483647)')
            check('CREATE INDEX overflow_idx ON too_large USING spgist(int4range(x,x+1))', '22003')
            check('DROP TABLE too_large')
        check('SET enable_seqscan=off')
        for index in ('test_range_elem_int4range_idx', 'narrower'):
            check(f"SELECT pg_get_indexdef('{index}'::regclass)")
            check(f"SELECT pg_get_indexdef('{index}'::regclass,1,false)")
            check(f"SELECT pg_get_indexdef('{index}'::regclass,1,true)")
            check(f"SELECT indkey, indclass FROM pg_index WHERE indexrelid='{index}'::regclass")
            check(f"SELECT attname, atttypid FROM pg_attribute WHERE attrelid='{index}'::regclass AND attnum>0")
        for width in (3, 10, 0, 4):
            for condition in ("<@ int4range(10,30)", "&& int4range(-5,9)",
                              "@> 16", "= 'empty'::int4range", "@> '(,)'::int4range"):
                where = f'FROM test_range_elem WHERE int4range(i, i+{width}) {condition}'
                check('SELECT i ' + where + ' ORDER BY i')
                check('SELECT count(*) ' + where)
        if restart:
            check('DROP INDEX narrower')
            check('DROP INDEX empty_key')
            for statement in sql[-2:]:
                check(statement)
            check('DROP INDEX test_range_elem_int4range_idx')
            check('INSERT INTO test_range_elem VALUES (2147483647)')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for checkpoint in (1, 1000):
            actual = []
            for restart in (False, True):
                server = Server(root / f'store-{checkpoint}', root, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            errors = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
            for a, b in errors:
                print(a, b)
            assert not errors, len(errors)
        print(len(expected), 'range expression index observations matched PostgreSQL for checkpoint and WAL')
