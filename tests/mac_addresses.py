"""Check MAC conversions, operators and index maintenance against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((sql, code))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events)))

        for text in ['aabb.ccdd.eeff', '  0011223344556677 ', '0011223344556',
                     '01-02-03-04-05-06-07-08', '0102:03040506']:
            check(f"SELECT '{text}'::macaddr8")
        for text in ['01:02-03:04:05:06', 'zz1122334455', 'aa', '00112233445566', '']:
            check(f"SELECT '{text}'::macaddr8", '22P02')
        check("SELECT '0011223344556677'::macaddr8::macaddr", '22003')
        check("SELECT '08002b010203'::macaddr::macaddr8::macaddr, macaddr8_set7bit('08002b010203')")
        check("SELECT 4110::regproc")
        for ty in ['macaddr', 'macaddr8']:
            a = f"'001122334455'::{ty}"
            check(f"SELECT trunc({a}), ~{a}, {a} & 'ff00ff00ff00', '0000000000ff' | {a}")
            check(f"SELECT ~NULL::{ty}, {a} & NULL, NULL | {a}, trunc(NULL::{ty})")
            check(f"SELECT {a} = '00:11:22:33:44:55', {a} > '000000000000'")
        check("CREATE TABLE devices (id int, a macaddr, b macaddr8)")
        check("INSERT INTO devices VALUES (1, 'aabbccddeeff', '001122334455'),(2,NULL,NULL)")
        check("CREATE INDEX devices_a ON devices USING btree (a)")
        check("CREATE INDEX devices_b ON devices USING hash (b)")
        check("INSERT INTO devices VALUES (3, '000000000000', '001122334455')")
        check("UPDATE devices SET b='0102030405060708' WHERE id=1")
        check("DELETE FROM devices WHERE id=2")
        check("INSERT INTO devices VALUES (4,NULL,NULL)")
        for sql in AFTER:
            check(sql)
    return results


AFTER = ["SELECT id,a,b FROM devices ORDER BY a,id",
         "SELECT pg_get_indexdef('devices_b'::regclass)"]


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-mac-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            sq = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
            try:
                actual = observe(sq.port)
            finally:
                sq.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            sq = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
            try:
                with closing(Client(sq.port)) as client:
                    for sql, _, values in expected[-len(AFTER):]:
                        events = query(client, sql)
                        assert not error_code(events) and rows(events) == values, events
            finally:
                sq.kill()
        print(len(expected), 'MAC observations matched PostgreSQL, including recovery')
