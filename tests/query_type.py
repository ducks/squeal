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
            check("SELECT 'cat<->dog'::tsquery = 'cat<1>dog'::tsquery, "
                  "'cat:*<2>dog:B'::tsquery = 'cat<2>dog'::tsquery, "
                  "'cat<0>dog'::tsquery = 'cat<->dog'::tsquery, "
                  "'cat & dog'::tsquery = 'cat<->dog'::tsquery")
            check("SELECT ARRAY['a<2>b'::tsquery, 'a<->b<0>c'::tsquery]")
            check(r"SELECT regexp_replace('red:* <2> pepper <-> oil'::tsquery::text, '<->|<\d+>', '&', 'g')::tsquery")
            check("CREATE TABLE queries (id int, q tsquery DEFAULT 'basil:*BCA')")
            check("INSERT INTO queries(id) VALUES (1)")
            check("INSERT INTO queries VALUES (2,NULL),(3,'b & a'),(4,'a & b'),(5,'dog'),(6,'cat'),(7,'bat')")
            check("INSERT INTO queries VALUES (8,'a<0>b'),(9,'a<->b'),(10,'a<2>b'),(11,'a<16384>b'),"
                  "(12,'a<2>b<->c'),(13,'a<->b<2>c'),(14,'b<->a'),(15,'a<->c<2>b'),"
                  "(16,'a & b & c'),(17,'a<2>b<0>c'),(18,'a<->b<0>c')")
            check("INSERT INTO queries VALUES (19,'alpha | (beta | gamma)'), (20,'!dark & white')")
            check("UPDATE queries SET q='a<4>b' WHERE id=10 RETURNING q")
            check("UPDATE queries SET q='basil:D' WHERE id=1 RETURNING q")
            check("BEGIN")
            check("UPDATE queries SET q='basil:* & cat:A' WHERE id=1 RETURNING q")
            check("ROLLBACK")
            for invalid in ['bad:z', 'word word', 'a &', ':a', "'open", 'a&&b']:
                check("SELECT '" + invalid.replace("'", "''") + "'::tsquery", '42601')
            for invalid in ['a<>b', 'a<-1>b', 'a<+1>b', 'a< 1>b', 'a<1 >b', 'a<2', 'a<->']:
                check(f"SELECT '{invalid}'::tsquery", '42601')
            for gap in ['16385', '99999999999999999999999999999']:
                check(f"SELECT 'a<{gap}>b'::tsquery", '22023')
            check("SELECT 1::tsquery", '42846')
            for value in ['cat | dog', '!dog', 'a <-> b & c', 'a & b <2> c', '(a & b)', '!(a&b)|c:*']:
                check(f"SELECT '{value}'::tsquery")
            check("SELECT 'red & fox'::tsquery || !!'grey <-> fox'::tsquery, numnode('!(red|fox)')")
            if native:
                assert error_code(query(client, "SELECT '" + '&'.join(['x'] * 257) + "'::tsquery")) == '54001'
            record('parse', client.parse('SELECT $1::tsquery', [3615]))
            record('describe', client.describe('S'))
            for value in ['', '   ', 'basil:*abcd', 'cats:daA*', 'x:', 'cat&dog&a:*', 'a:A & b:D & c:C & d:B',
                          "!(a | b) <-> (c & d)", "a <-> b & c", "a<->b", "a:A<00001>b:D<2>c:*C<0>d:B", "a<16384>b", "猫 <12> café:*",
                          "'a<->b' <0> 'b''c'", " <-> ".join(['x'] * 256),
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
                # Malformed distance, truncated phrase and missing operand.
                for raw, code in [
                    (bytes.fromhex('00000003 0204 4001 0100006200 0100006100'), 'XX000'),
                    (bytes.fromhex('00000003 0204 00'), '22P03'),
                    (bytes.fromhex('00000004 0202 0100006300 0204 0001 0100006200'), '22P03'),
                ]:
                    assert error_code(client.bind([raw], formats=[1])) == code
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
