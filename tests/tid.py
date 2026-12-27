"""Check tuple identifiers, operators, aggregates and binary I/O against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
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
                error = next(e['fields'] for e in events if e['tag'] == 'E')
                results.append((sql, code, error['M'], error.get('P')))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events)))

        for text in ['(0,0)', '(0,1)', '(-1,0)', '(4294967295,65535)', '(-2147483648,0)',
                     '( 1, +2)', '(0010,011)', 'prefix(1,2)tail', '(,)', ',1,2)', '(0,-0)',
                     '(18446744073709551615,1)', '(0,-18446744073709551615)']:
            check(f"SELECT '{text}'::tid, '{text}'::tid::text, tidin('{text}')")
        for text in ['(4294967296,1)', '(1,65536)', '(0)', '(0,-1)', '(+,-1)', '(1 ,2)',
                     '(1,2 )', '(-2147483649,1)', '(1,2,3)', '(1,2', '(18446744073709551616,0)']:
            check(f"SELECT '{text}'::tid", '22P02')
            check(f"SELECT pg_input_is_valid('{text}', 'tid')")
            check(f"SELECT * FROM pg_input_error_info('{text}', 'tid')")
        check("SELECT tidout('(42,1)'), tidsend('(0,2)'), tid '(2,3)', NULL::tid")
        check("SELECT '(2,11)'::tid < '(11,2)', '(0,65535)'::tid < '(1,0)', '(0,2)'::tid > '(0,11)'")
        check("SELECT '(1,2)'::tid = '(1,02)', '(1,2)'::tid != '(1,2)', '(1,2)'::tid >= NULL")
        for func in ['tideq','tidne','tidlt','tidle','tidgt','tidge','tidlarger','tidsmaller','bttidcmp']:
            check(f"SELECT {func}('(0,0)','(1,0)'), {func}('(-1,1)','(1,0)'), {func}(NULL,'(1,0)')")
        check(r'''SELECT '{"(1,2)","(3,4)",NULL}'::tid[]''')
        check("SELECT 48::regproc, 49::regproc, 2439::regproc")
        check("CREATE TABLE pointers (id int, t tid)")
        check("SELECT min(t),max(t) FROM pointers")
        check("INSERT INTO pointers VALUES (1,'(2,2)'),(2,'(10,1)'),(3,'(2,11)'),(4,NULL)")
        check("CREATE INDEX by_tid ON pointers (t)")
        check("INSERT INTO pointers VALUES (5,'(-1,0)'),(6,'(2,11)')")
        check("SELECT t,count(*) FROM pointers GROUP BY t ORDER BY t")
        for fmt, values in [(0, [b'(-1,65535)', None]), (1, [bytes.fromhex('12345678abcd'), None])]:
            events = client.parse('SELECT $1, $2', [27, 27]) + client.describe('S')
            events += client.bind(values, [fmt], [1])
            assert not error_code(events), events
            events += client.describe('P') + client.execute()
            assert not error_code(events), events
            results.append(('prepared', fmt, frames(events)))
            client.sync()
        for length, code in [(5, '08P01'), (7, '22P03')]:
            events = client.parse('SELECT $1', [27])
            events += client.bind([bytes(length)], [1], [1])
            assert error_code(events) == code, events
            error = next(e['fields'] for e in events if e['tag'] == 'E')
            results.append(('invalid binary', length, code, error['M']))
            client.sync()
        for sql in AFTER:
            check(sql)
    return results


AFTER = ["SELECT id,t FROM pointers ORDER BY t,id", "SELECT min(t),max(t) FROM pointers"]


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-tid-') as tmp:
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
        print(len(expected), 'TID observations matched PostgreSQL, including recovery')
