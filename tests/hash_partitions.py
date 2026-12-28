"""Compare hash partitions with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields if code is None else [], rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE hp(a int, b text) PARTITION BY HASH (a,b)")
        check("CREATE TABLE hp_1 PARTITION OF hp FOR VALUES WITH (MODULUS 4, REMAINDER 1)")
        check("SELECT relispartition FROM pg_class WHERE relname='hp_1'")
        for x in ("NULL::int", "0", "-17", "123456"):
            for y in ("NULL::text", "''::text", "'abc'::text", "'é01234567890123456789'::text"):
                check("SELECT satisfies_hash_partition('hp'::regclass, 17, i, "
                      f"{x},{y}) FROM generate_series(0,16) i")
        for values in ("0,0,NULL", "2,3,NULL", "3,1,1", "2,0,1,2", "2,1,variadic array[1,2]"):
            check(f"SELECT satisfies_hash_partition('hp'::regclass,{values})", "22023")
        check("SELECT satisfies_hash_partition('hp_1'::regclass,2,1,1)", "22023")
        check("SELECT satisfies_hash_partition('hp'::regclass,NULL,0,NULL)")
        check("DROP TABLE hp")
        check("SELECT * FROM hp_1", "42P01")
        check("CREATE TABLE hp(a int,b int) PARTITION BY HASH (a,b)")
        check("SELECT satisfies_hash_partition('hp'::regclass, 4, i, variadic array[0,1]) FROM generate_series(0,3) i")
        check("DROP TABLE hp")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-advisory-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'hash partitions observations matched PostgreSQL')


if __name__ == '__main__':
    main()
