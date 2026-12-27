"""Compare interval epoch extraction and numeric division with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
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
                # Constant errors can precede RowDescription when PostgreSQL folds the expression.
                results.append((sql, code))
                return
            fields = [(c['name'], c['oid'], c['length'], c['modifier']) for event in events
                      if event['tag'] == 'T' for c in event['columns']]
            results.append((sql, fields, rows(events), code))

        check("SET TimeZone='UTC'")
        check("SELECT CURRENT_TIMESTAMP - now(), extract(epoch FROM current_timestamp - now())")
        check("SELECT timestamp '2000-01-01' - timestamp '2000-01-02 01:02:03.000001'")
        check("SELECT extract(epoch FROM timestamp '2000-01-01' - timestamp '2000-01-02 01:02:03.000001')")
        check("SELECT extract(epoch FROM NULL::interval), NULL::timestamp - now(), NULL::numeric / 0")
        check("SELECT 'infinity'::timestamp - timestamp '2025-01-01'")
        check("SELECT 'infinity'::timestamp - 'infinity'::timestamp", '22008')
        check("SELECT 1::numeric / 0", '22012')
        for interval in ('0 seconds', '-0.000001 seconds', '1 year 2 mons 3 days 00:01:02.3',
                         '11:59:59.999999', '12:00:00', '-12:00:00', '2 days 12:00:00'):
            epoch = f"EXTRACT(EPOCH FROM '{interval}'::interval)"
            check(f'SELECT {epoch}, {epoch} / 86400, ({epoch} / 86400)::int')
        for n, d in [('1', 3), ('2', -3), ('0.00000000000000000001', 9),
                     ('9999999999999999.999999999', 1), ('1.8', 7),
                     ('123456789123456789123456789.0', -9223372036854775808)]:
            check(f'SELECT {n}::numeric / {d}')
        check("SET TimeZone='America/Los_Angeles'")
        check("SELECT '2025-03-09 03:30:00-07'::timestamptz - '2025-03-09 01:30:00'::timestamp")
        check("SELECT timestamp '2025-03-09 01:30:00' - '2025-03-09 03:30:00-07'::timestamptz")
        check('BEGIN')
        check('CREATE TABLE posts(id int, created_at timestamp, sort_order int)')
        check('INSERT INTO posts VALUES (1, CURRENT_TIMESTAMP::timestamp, 2), (2, NULL, 1)')
        check('SELECT id, (EXTRACT(EPOCH FROM CURRENT_TIMESTAMP - posts.created_at) / 86400)::INT '
              'AS days_ago FROM posts ORDER BY sort_order')
        check('ROLLBACK')
        sql = "SELECT extract(epoch FROM $1::timestamp - timestamp '2026-01-01') / 86400"
        results.append((sql, _conversation(client, sql, 0, b'2025-12-31 23:59:59.123456', 0, 1)))
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-epoch-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'epoch and division comparisons matched PostgreSQL')


if __name__ == '__main__':
    main()
