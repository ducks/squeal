"""Exercise the flat tsquery type against PostgreSQL including binary Bind and restart."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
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
            check("SELECT oid, typname, typinput, typelem FROM pg_type WHERE oid IN (3615,3645) ORDER BY oid")
            check("SELECT tsqueryin('tree:*C'), NULL::tsquery, 'cat'::text::tsquery::varchar(4)")
            check("SELECT ARRAY['c'::tsquery, NULL, 'dog & cat'::tsquery]")
            check("SELECT 'cat:A'::tsquery = 'cat:*D'::tsquery")
            check("CREATE TABLE queries (id int, q tsquery DEFAULT 'basil:*BCA')")
            check("INSERT INTO queries(id) VALUES (1)")
            check("INSERT INTO queries VALUES (2,NULL),(3,'b & a'),(4,'a & b'),(5,'dog'),(6,'cat'),(7,'bat')")
            check("UPDATE queries SET q='basil:D' WHERE id=1 RETURNING q")
            check("BEGIN")
            check("UPDATE queries SET q='basil:* & cat:A' WHERE id=1 RETURNING q")
            check("ROLLBACK")
            for invalid in ['bad:z', 'word word', 'a &', ':a', "'open", 'a&&b']:
                check("SELECT '" + invalid.replace("'", "''") + "'::tsquery", '42601')
            check("SELECT 1::tsquery", '42846')
            if native:
                for value in ['cat | dog', '!dog', 'a <-> b', '(a & b)']:
                    assert error_code(query(client, f"SELECT '{value}'::tsquery")) == '0A000'
                assert error_code(query(client, "SELECT '" + '&'.join(['x'] * 257) + "'::tsquery")) == '54001'
            record('parse', client.parse('SELECT $1::tsquery', [3615]))
            record('describe', client.describe('S'))
            for value in ['', '   ', 'basil:*abcd', 'cats:daA*', 'x:', 'cat&dog&a:*', 'a:A & b:D & c:C & d:B',
                          "'a b' & 'c''d' & 'cat\\\\dog'", '猫:* & café:B', r'a\&b', None]:
                raw = value.encode() if value is not None else None
                for fmt in [0, 1]:
                    record((value, fmt), client.bind([raw], formats=[fmt], results=[1 - fmt]))
                    record('portal', client.describe('P'))
                    data = record('execute', client.execute())
                    record('sync', client.sync())
                    raw = bytes.fromhex(data[0][0]) if data[0][0] is not None else None
            if native:
                for raw in [b'', bytes(3), bytes(5), b'\x00\x00\x00\x01\x01\x00\x00abc']:
                    assert error_code(client.bind([raw], formats=[1])) == '22P03'
                    client.sync()
        check("SELECT id,q,q::text AS rendered FROM queries ORDER BY q,id")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-query-') as temp:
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
                    actual.extend(observe(db.port, restart, True))
                finally:
                    db.kill()
            for a, b in zip(expected, actual, strict=True):
                assert a == b, (a, b)
            print(layout, len(expected), 'tsquery observations matched PostgreSQL')


if __name__ == '__main__':
    main()
