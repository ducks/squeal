"""Compare PostgreSQL integer range probes with incremental, rebuilt and recovered indexes."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events)))

        for method in ('gist', 'spgist'):
            table = 'intervals_' + method
            index = 'by_range_' + method
            create = f'CREATE INDEX {index} ON {table} USING {method} (r)'
            if not restart:
                check(f'CREATE TABLE {table} (id integer, r int4range)')
                check(create)
                check(f'INSERT INTO {table} SELECT n, int4range(n,n+5) FROM generate_series(-35,35) n')
                check(f"INSERT INTO {table} VALUES (201,NULL),(202,'empty'),(203,'(,0)'),"
                      "(204,'[2,)'),(205,'(,)'),(206,'[-2147483648,-2147483647)'),"
                      "(207,'[2147483647,)'),(208,'[0,5)')")
            check(f"SELECT pg_get_indexdef('{index}'::regclass)")
            check(f"SELECT indclass,indkey FROM pg_index WHERE indexrelid='{index}'::regclass")
            check("SET enable_seqscan=off")
            check("SET enable_bitmapscan=off")
            check("SET enable_indexscan=on")
            check("SET enable_indexonlyscan=off")
            check(f"EXPLAIN (costs off) SELECT id FROM {table} WHERE r && '[1,6)'::int4range")

            def scan():
                for val in ("'empty'::int4range", "'(,)'::int4range", "'(,0)'::int4range",
                            "'[3,)'::int4range", "int4range(-2,4)", "'{}'::int4multirange",
                            "int4multirange(int4range(1,4),int4range(8,13))"):
                    for op in ('@>', '<@', '&&', '<<', '>>', '&<', '&>', '-|-'):
                        check(f'SELECT id FROM {table} WHERE r {op} {val} ORDER BY id')
                for test in ('@> 2147483647', '@> 0', '= int4range(0,5)', "= 'empty'::int4range",
                             '&& NULL::int4range'):
                    check(f'SELECT id FROM {table} WHERE r {test} ORDER BY id')

            scan()
            sql = f'SELECT count(*) FROM {table} WHERE r && $1::int4range'
            assert error_code(client.named_parse(sql, method)) is None
            for bound in (b'[0,1)', b'empty', b'(,)', None):
                assert error_code(client.named_bind(method, values=[bound])) is None
                events = client.named_execute()
                assert error_code(events) is None, events
                results.append((sql, bound, rows(events)))
                client.sync()
            if not restart:
                check('SET enable_seqscan=on')
                check('SET enable_indexscan=off')
                scan()
                check('SET enable_seqscan=off')
                check(f"UPDATE {table} SET r='empty' WHERE id=4")
                check(f"DELETE FROM {table} WHERE id=3")
                check(f"INSERT INTO {table} VALUES (209,'[4,6)')")
                check('SET enable_bitmapscan=on')
                scan()
                check(f'DROP INDEX {index}')
                check(create)
                check('SET enable_indexscan=on')
                check('SET enable_bitmapscan=off')
                scan()
        if not restart:
            check('CREATE TABLE spans (r int4range)')
            check('INSERT INTO spans SELECT r FROM intervals_spgist')
            check('CREATE INDEX spans_idx ON spans USING spgist (r)')
        check('SET enable_indexonlyscan=on')
        statement = 'SELECT r FROM spans WHERE r -|- int4range(1,4) ORDER BY r'
        check('EXPLAIN (costs off) ' + statement)
        check(statement)
        check("SELECT r FROM spans WHERE r @> 'empty'::int4range ORDER BY r")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            server = Server(root / 'store', root)
            try:
                actual.extend(observe(server.port, restart))
            finally:
                server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'integer range index observations matched PostgreSQL')
