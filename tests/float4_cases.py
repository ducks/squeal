"""Real PostgreSQL float4 SQL, wire, formatter and process-recovery comparisons."""
import json
import random
import socket
import struct
import tempfile
from pathlib import Path
from copy_cases import query, error_code, copy
from disabled_timeout import normalized
from float8_cases import observe
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference
from wire_server import packet
import extended_wire as wire


def qualify():
    report = {'sql': [], 'wire_cases': 0, 'formatter_samples': 0, 'recovery_modes': [], 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [Client(pg.port), Client(sq.port)]
        try:
            def check(sql):
                result = [query(c, sql) for c in clients]
                assert normalized(result[0]) == normalized(result[1]), (sql, result)
                report['sql'].append({'sql': sql, 'events': result})
            values = ['0', '-0', '.5', '1.', '  -1.25  ', 'NaN', '+NaN', '-NaN', 'Infinity', '-Infinity',
                      '0x1.8p+1', '1e-45', '1.17549435e-38', '3.4028235e38', '16777217',
                      '', ' ', 'abc', '1e', '1_000', '1e39', '-1e39', '1e-46', '-1e-46']
            for value in values:
                check(f"SELECT '{value}'::real")
            for sql in [
                "SELECT real '1.25', float4 '-0', NULL::real, float4in('2.5')",
                "SELECT 'NaN'::real = 'NaN'::real, 'NaN'::real > 'Infinity'::real, '-0'::real = '0'::real",
                "SELECT '1.25'::real::float8, '1.25'::float8::real, 16777217::int8::real",
                "SELECT '1e39'::float8::real", "SELECT '1e-46'::float8::real",
                "SELECT '2.5'::real::int, '3.5'::real::int, '-3.5'::real::int",
                "SELECT COALESCE(NULL::real, 2), GREATEST('2.5'::real, 3), CASE WHEN true THEN 1 ELSE '2.5'::real END",
                "SELECT COALESCE(NULL::real, 2::float8), NULLIF('2.5'::real, 2::float8), NULLIF('2.5'::float8, 2::real)",
                "SELECT NULLIF(2, '2.5'::real), NULLIF('2.5'::real, 2), '2.5'::real IN (2, 3), '2.5'::real < 3",
                "SELECT '16777216'::real = 16777217, '16777216'::real IN (16777217), NULLIF(16777217, '16777216'::real), NULLIF('16777216'::real, 16777217)",
                "SELECT '1.25'::real::text, '-2.5'::real::varchar(3), 'NaN'::real::name",
                "SELECT NULL::real::bool", "SELECT NULL::bool::real",
                "SELECT '1.25'::numeric::real, '1.25'::real < '1.26'::numeric",
                "SELECT pg_input_is_valid('1e39', 'real'), pg_input_is_valid('1.25', 'float4')",
                "SELECT typname::text, typinput::regproc::text FROM pg_type WHERE oid=700",
                "CREATE TABLE float4_rows (id int, value real DEFAULT '-0', CONSTRAINT value_floor CHECK (value >= '-Infinity'::real))",
                "INSERT INTO float4_rows (id) VALUES (1)",
                "INSERT INTO float4_rows VALUES (2, 'NaN'), (3, '1.25'), (4, 'Infinity'), (5, NULL)",
                "SELECT coalesce(id,NULL) AS id, value::real::text AS rendered FROM float4_rows ORDER BY value,id",
                "INSERT INTO float4_rows VALUES (6, '1.25'), (7, '1e39')",
                "SELECT coalesce(id,NULL) AS id, value::text FROM float4_rows ORDER BY id",
            ]:
                check(sql)
            for c in clients:
                events = copy(c, 'float4_rows', b'8\t-0\n9\t1e-45\n')
                assert error_code(events) is None, events
            check('SELECT coalesce(id,NULL) AS id, value::text FROM float4_rows ORDER BY id')
            for bits in [0, 1, 0x80000000, 0x3fa00000, 0x7f7fffff, 0x7f800000, 0xff800000, 0x7fc00001, 0xffc00042, 0x7f800001]:
                for result in [0, 1]:
                    case = ('SELECT $1', [700], [struct.pack('!I', bits)], [1], [result])
                    assert observe(pg.port, *case) == observe(sq.port, *case), case
                    report['wire_cases'] += 1
            for data in [b'', b'\0'*3, b'\0'*5]:
                case = ('SELECT $1', [700], [data], [1], [1])
                assert observe(pg.port, *case) == observe(sq.port, *case), case
                report['wire_cases'] += 1
            for value in values:
                case = ('SELECT $1::real', [], [value.encode()], [], [])
                assert observe(pg.port, *case) == observe(sq.port, *case), case
                report['wire_cases'] += 1
            rng = random.Random(700)
            shortest = [(e << 23) | m for e in range(256) for m in [0, 1, 1 << 22, (1 << 23)-1]]
            shortest += [rng.getrandbits(32) for _ in range(5000)]
            legacy = shortest[:32] + [rng.getrandbits(32) for _ in range(256)]
            for c in clients:
                c.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            for digits in [1, *range(-15, 1)]:
                check(f'SET extra_float_digits = {digits}')
                for c in clients:
                    c.sock.sendall(wire.parse('SELECT $1, $1::text', [700]) + packet(b'S'))
                    messages = wire.until_ready(c.sock)
                    assert not any(tag == b'E' for tag, _ in messages), messages
                for bits in shortest if digits > 0 else legacy:
                    request = wire.bind([struct.pack('!I', bits)], [1]) + wire.execute() + packet(b'S')
                    replies = []
                    for c in clients:
                        c.sock.sendall(request)
                        replies.append(wire.until_ready(c.sock))
                    assert replies[0] == replies[1], (digits, hex(bits), replies)
                    report['formatter_samples'] += 1
        finally:
            for c in clients:
                c.close()
            sq.kill()
            pg.kill()
        for checkpoint in [1, 10000]:
            root = base / f'recovery-{checkpoint}'
            server = Server(root, base, checkpoint=checkpoint)
            c = Client(server.port)
            try:
                for sql in ['CREATE TABLE floats (value real DEFAULT \'-0\')',
                            "INSERT INTO floats VALUES ('-0'), ('NaN'), ('1e-45'), ('Infinity')"]:
                    assert error_code(query(c, sql)) is None
                before = rows(query(c, 'SELECT value::text FROM floats ORDER BY value'))
                assert error_code(query(c, 'BEGIN')) is None
                assert error_code(query(c, "INSERT INTO floats VALUES ('3')")) is None
                server.kill()
                c.close()
                server = Server(root, base, checkpoint=checkpoint)
                c = Client(server.port)
                assert rows(query(c, 'SELECT value::text FROM floats ORDER BY value')) == before
                assert error_code(query(c, 'INSERT INTO floats DEFAULT VALUES')) is None
                after = rows(query(c, 'SELECT value::text FROM floats ORDER BY value'))
                assert after.count(['-0']) == 2, after
                report['recovery_modes'].append({'checkpoint': checkpoint, 'rows': after})
            finally:
                c.close()
                server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
