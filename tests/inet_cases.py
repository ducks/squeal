"""PostgreSQL inet codec, ordering, cast and wire comparisons."""
import ipaddress
import random
import socket
from extended_protocol_reference import Client
import copy_cases

VALUES = [
    '127.0.0.1', '0.0.0.0/0', '255.255.255.255/32', '10.255.255.255/8', '10.0.0.0/16',
    '10/8', '10/9', '10/15', '10/16', '10.2/16', '10.2.3/24', '010.002.003.004/008',
    '127.0.0.1.', '127./8', '127.1', '127.0.0.1/33', '127.0.0.256', '127.0.0.1/-1',
    '127.0.0.1/0', '', 'localhost', ' 127.0.0.1', '127.0.0.1 ', '0x7f000001',
    '::', '::1', '::2', '::ffff:192.0.2.1', '::192.0.2.1', '::0.0.0.2',
    '2001:DB8:0:0:1:0:0:1/64', 'ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff/128',
    '2001:db8::1/0', '::/128', '::/129', '::/00', '::/064', '::/64',
    '::ffff:192.0.2.1/96', '::ffff:192.0.2/96', '::ffff:192..2.1/96',
    '::ffff:192.0.2./96', '::ffff:192.0.2.', '1:2:3:4:5:6:7:8:/64', '1:2:3:4:5:6:7:8:', '::ffff:192.00.2.1/96', 'fe80::1%eth0', ':::1', '1:2:3:4:5:6:7:8',
    '1:2:3:4:5:6:7:8:9', '1:2:3:4:5:6:7::8', '1::2::3', '::ffff:999.1.1.1',
]
QUERIES = [f"SELECT '{value}'::inet" for value in VALUES] + [
    "SELECT inet '127.0.0.1', inet_in('::1'), inet_in(NULL)",
    "SELECT pg_input_is_valid('::1', 'inet'), pg_input_is_valid('::/129', 'inet')",
    "SELECT * FROM pg_input_error_info('::/129', 'inet')",
    "SELECT '127.0.0.1'::inet::text, '::1'::inet::text, '127.0.0.1'::inet::varchar(12)",
    "SELECT '127.0.0.1'::inet::name, '::1'::inet::name, '10.0.0.1/8'::inet::name",
    "SELECT '127.0.0.1'::text::inet, '::1'::varchar::inet, '::1'::name::inet",
    "SELECT NULL::inet::int, NULL::inet::bool", "SELECT NULL::int::inet",
    "SELECT COALESCE(NULL::inet, '::1'), NULLIF('::1'::inet, '0:0:0:0:0:0:0:1')",
    "SELECT GREATEST('10.255.255.255/8'::inet, '10.0.0.0/16'), LEAST('::'::inet, '255.255.255.255')",
    'CREATE TABLE inet_values (n int, ip inet)',
    "INSERT INTO inet_values VALUES (1, '10.255.255.255/8'), (2, '10.0.0.0/16'), (3, '::'), (4, NULL), (5, '10.0.0.0/8'), (6, '::ffff:192.0.2.1')",
    'SELECT * FROM inet_values ORDER BY ip',
    "SELECT n FROM inet_values WHERE ip < '10.0.0.0/16' ORDER BY n",
    'SELECT DISTINCT ip FROM inet_values ORDER BY ip DESC',
    "INSERT INTO inet_values VALUES (7, '::1'), (8, '127.0.0.256')",
    'SELECT * FROM inet_values ORDER BY n', 'DROP TABLE inet_values',
]
_rng = random.Random(1869)
_ordered = [f"{ipaddress.ip_address(_rng.randbytes(size))}/{_rng.randrange(size * 8 + 1)}"
            for size in [4, 16] for _ in range(40)]
QUERIES += ['CREATE TABLE inet_order (ip inet)',
            'INSERT INTO inet_order VALUES ' + ', '.join(f"('{value}')" for value in _ordered),
            'SELECT ip FROM inet_order ORDER BY ip',
            'SELECT ip FROM inet_order ORDER BY ip DESC',
            'DROP TABLE inet_order']
SCRIPTS = [
    "CREATE TABLE inet_copy (ip inet);\nCOPY public.inet_copy FROM stdin;\n"
    "127.0.0.1\n2001:db8::1/64\n::ffff:192.0.2.1\n10.255.255.255/8\n\\N\n\\.\n"
    "SELECT ip, ip::text FROM inet_copy ORDER BY ip;\nDROP TABLE inet_copy;\n",
]


def check_protocol(reference_port, squeal_port):
    rng = random.Random(869)
    values = [None]
    for family, size in [(2, 4), (3, 16)]:
        for bits in range(size * 8 + 1):
            raw = rng.randbytes(size)
            values.append(bytes([family, bits, 0, size]) + raw)
    values += [bytes([3, 128, 255, 16]) + ipaddress.ip_address('::ffff:192.0.2.1').packed]
    clients = [Client(reference_port), Client(squeal_port)]
    count = 0
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for raw in values:
            for formats in [[0, 0], [1, 0]]:
                results = []
                for client in clients:
                    client.events.clear()
                    for step in [lambda: client.parse('SELECT $1::inet, $1::inet::text', [869]),
                                 lambda: client.describe('S'), lambda: client.bind([raw], [1], formats),
                                 lambda: client.describe('P'), lambda: client.execute()]:
                        reply = step()
                        assert reply[-1]['tag'] != 'E', (raw, reply)
                    client.sync()
                    results.append([(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend'])
                assert results[0] == results[1], (raw, formats, results)
                count += 1
        invalid = [(b'', '08P01'), (b'\x04', '22P03'), (b'\x02', '08P01'),
                   (b'\x02\x21', '22P03'), (b'\x03\x81', '22P03'),
                   (b'\x02\x20\x00', '08P01'), (b'\x02\x20\x00\x10', '22P03'),
                   (b'\x02\x20\x00\x04\x7f', '08P01'),
                   (b'\x02\x20\x00\x04\x7f\x00\x00\x01\x00', '22P03')]
        for raw, code in invalid:
            for client in clients:
                client.parse('SELECT $1::inet', [869])
                result = client.bind([raw], [1])
                assert copy_cases.error_code(result) == code, (raw, result)
                client.sync()
        for raw in [b'\xff', b'\xc0\x80']:
            for client in clients:
                client.parse('SELECT $1::inet', [869])
                result = client.bind([raw], [0])
                assert copy_cases.error_code(result) == '22021', (raw, result)
                client.sync()
    finally:
        for client in clients:
            client.close()
    print(f'{count} inet protocol conversations matched metadata and values exactly; {len(invalid)} malformed binary values matched Bind-phase SQLSTATE; 2 malformed UTF8 values matched SQLSTATE.')
