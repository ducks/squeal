"""Exercise pg_lsn against PostgreSQL including binary Bind and restart."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        def record(label, events, code=None):
            assert error_code(events) == code, (label, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            data = [e['value_hex'] for e in events if e['tag'] == 'D']
            results.append((label, fields if not code else [], data, code,
                            [e['command'] for e in events if e['tag'] == 'C'],
                            [e['body_hex'] for e in events if e['tag'] == 't']))
            return data

        def check(sql, code=None):
            return record(sql, query(client, sql), code)

        if not restart:
            check("SELECT oid, typname, typinput, typelem FROM pg_type WHERE oid IN (3220,3221) ORDER BY oid")
            check("SELECT pg_lsn_in('FF/AB'), NULL::pg_lsn, '000b/f'::text::pg_lsn::varchar(4)")
            check("SELECT ARRAY['0/1'::pg_lsn,NULL,'f/f'::pg_lsn]")
            check("SELECT pg_input_is_valid('16AE7F7', 'pg_lsn')")
            check("SELECT * FROM pg_input_error_info('16AE7F7', 'pg_lsn')")
            check("CREATE TABLE positions (id int, l pg_lsn, n numeric)")
            check("INSERT INTO positions VALUES (1,'0/0',NULL),(2,'FFFFFFFF/FFFFFFFF','NaN'),"
                  "(3,'80000000/0',1),(4,'0/0',2),(5,NULL,3)")
            check("SELECT min(l),max(l) FROM positions")
            check("SELECT DISTINCT l FROM positions ORDER BY l")
            check("SELECT DISTINCT (id || '/' || id)::pg_lsn f FROM positions ORDER BY f")
            check("SELECT (-4)::smallint || 'MiB', 'val'::text || 9223372036854775807::bigint")
            check("SELECT NULL::int || '/'::text, '/'::text || NULL::int")
            check("SELECT '0/1'::pg_lsn > '0/0', '0/1' <> pg_lsn '0/2', '0/0' = '0/0'::pg_lsn")
            check("SELECT 'FFFFFFFF/FFFFFFFF'::pg_lsn - '0/0'::pg_lsn,"
                  " '0/0'::pg_lsn - 'FFFFFFFF/FFFFFFFF'::pg_lsn")
            check("SELECT '0/0'::pg_lsn + ('FFFFFFFF/FFFFFFFF'::pg_lsn - '0/0'::pg_lsn)")
            check("SELECT '0/FFFFFFFF'::pg_lsn + 1, 1::numeric + 'FFFFFFFF/FFFFFFFE'::pg_lsn")
            check("SELECT '0/1'::pg_lsn - 0.5, '0/1'::pg_lsn - 0.5001, '0/1'::pg_lsn + 0.5")
            check("SELECT '0/0'::pg_lsn - 0.499, '0/0'::pg_lsn + 1e-100, '0/0'::pg_lsn + NULL::numeric")
            check("SELECT '0/1'::pg_lsn + (-0.5), '0/1'::pg_lsn - (-0.5)")
            for value in ['', '0/', '000000000/0', '0/000000000', '0', '/f', ' 0/0', '+1/0', 'f/g', '0/0/1']:
                check(f"SELECT '{value}'::pg_lsn", '22P02')
            for expr in ["'0/0'::pg_lsn - 0.5", "'0/0'::pg_lsn + 1e25",
                         "'FFFFFFFF/FFFFFFFF'::pg_lsn + 1", "'FFFFFFFF/FFFFFFFF'::pg_lsn + 0.5"]:
                check(f"SELECT {expr}", '22023')
            for op in ['+', '-']:
                check(f"SELECT '0/0'::pg_lsn {op} 'NaN'::numeric", '0A000')
            check("SELECT 'NaN'::numeric(3,1), 'NaN'::numeric * 2, 'NaN'::numeric / 2")
            record('parse', client.parse("SELECT $1::pg_lsn, $1::pg_lsn - zero.l, 'NaN'::numeric, "
                                         "ARRAY[zero.l,$1::pg_lsn] FROM positions zero WHERE id=1", [3220]))
            record('describe', client.describe('S'))
            for value in ['0/0', 'a/b', 'ffffffff/ffffffff', '80000000/0', None]:
                raw = value.encode() if value is not None else None
                for fmt in [0, 1]:
                    record((value, fmt), client.bind([raw], formats=[fmt], results=[1 - fmt]))
                    record('portal', client.describe('P'))
                    data = record('execute', client.execute())
                    record('sync', client.sync())
                    raw = bytes.fromhex(data[0][0]) if data[0][0] is not None else None
        check("SELECT id,l,l::text AS rendered,n FROM positions ORDER BY l,id")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-lsn-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                db = Server(base / layout, base, layout=layout)
                try:
                    actual.extend(observe(db.port, restart))
                finally:
                    db.kill()
            for a, b in zip(expected, actual, strict=True):
                assert a == b, (a, b)
            print(layout, len(expected), 'pg_lsn observations matched PostgreSQL')


if __name__ == '__main__':
    main()
