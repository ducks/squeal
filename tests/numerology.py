"""Compare radix literals, integer casts and grouped arithmetic with PostgreSQL."""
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
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T'
                      for c in e['columns']]
            messages = [(e['tag'], e['fields']['M'], e['fields'].get('P')) for e in events
                        if e['tag'] in ('E', 'N')]
            results.append((sql, fields, rows(events), messages))

        for value in (0, 123, 2**31 - 1, 2**31, 2**63 - 1, 2**63, 2**63 + 1, 2**320):
            for literal in (bin(value), oct(value), hex(value)):
                check(f'SELECT {literal}, -{literal}')
        check('SELECT 0X_FF_00, 0B10_10, 0O_7_1, .003_8, 1.0e1_2')
        for token in ('0x', '0o', '0b', '0b1x', '0x0y', '0o2_', '1__2', '1.0e+', '1e_1',
                      '$1z', '$2147483648', '$0_1'):
            check(f'SELECT {token}', '42601')
        check("DO $$ DECLARE n int; BEGIN FOR n IN 1_000..1_003 LOOP "
              "RAISE NOTICE '%% % + %', n, n; END LOOP; END $$")
        check('SELECT int2(3.5::float8), int4(2.5::float8), int4(7::int2), int2(NULL::int)')
        check('CREATE TABLE scores (k int, n int, v float8)')
        check('INSERT INTO scores VALUES (1,3,1.25), (1,7,9), (2,NULL,NULL)')
        check('SELECT k, min(n)+max(n), max(v)-1, min(v)+1 FROM scores GROUP BY k ORDER BY k')
        check('SELECT max(n)-min(n), max(v)+min(n) FROM scores')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-numerology-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'numerology observations matched PostgreSQL')
