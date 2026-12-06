"""Deterministic PostgreSQL comparisons for typed array text and binary codecs."""
import random
import socket
import struct

from extended_protocol_reference import Client


SEED = 1871007
SAMPLES_PER_TYPE = 60
TYPES = [
    ('int[]', 1007, 23),
    ('bigint[]', 1016, 20),
    ('text[]', 1009, 25),
    ('varchar[]', 1015, 1043),
    ('inet[]', 1041, 869),
]
TEXT_PARTS = ['a', 'Z', ' ', '\n', '\t', 'é', '東京', '😀', '"', '\\', ',', '{', '}', 'NULL']


def int32(value):
    return struct.pack('!i', value)


def element_value(rng, element_oid):
    if rng.randrange(5) == 0:
        return None
    if element_oid == 23:
        return int32(rng.randrange(-2**31, 2**31))
    if element_oid == 20:
        return struct.pack('!q', rng.randrange(-2**63, 2**63))
    if element_oid in (25, 1043):
        return ''.join(rng.choice(TEXT_PARTS) for _ in range(rng.randrange(12))).encode()
    size = rng.choice([4, 16])
    family = 2 if size == 4 else 3
    mask = rng.randrange(size * 8 + 1)
    return bytes([family, mask, 0, size]) + rng.randbytes(size)


def array_payload(rng, element_oid):
    ndim = rng.randrange(4)
    dimensions = [(rng.randrange(1, 4), rng.randrange(-2, 3)) for _ in range(ndim)]
    count = 1 if ndim else 0
    for length, _ in dimensions:
        count *= length
    values = [element_value(rng, element_oid) for _ in range(count)]
    header = int32(ndim) + int32(int(None in values)) + int32(element_oid)
    bounds = b''.join(int32(length) + int32(lower) for length, lower in dimensions)
    payload = b''.join(
        int32(-1) if value is None else int32(len(value)) + value
        for value in values
    )
    return header + bounds + payload


def conversation(client, sql_type, array_oid, raw, input_format, output_format):
    client.events.clear()
    for step in [
        lambda: client.parse(f'SELECT $1::{sql_type}', [array_oid]),
        lambda: client.describe('S'),
        lambda: client.bind([raw], [input_format], [output_format]),
        lambda: client.describe('P'),
        lambda: client.execute(),
    ]:
        reply = step()
        assert reply[-1]['tag'] != 'E', (sql_type, raw, input_format, output_format, reply)
    client.sync()
    backend = [event for event in client.events if event['direction'] == 'backend']
    frames = [(event['tag'], event['body_hex']) for event in backend]
    rows = [event['value_hex'] for event in backend if event['tag'] == 'D']
    assert len(rows) == 1 and len(rows[0]) == 1 and rows[0][0] is not None, rows
    return frames, bytes.fromhex(rows[0][0])


def check_protocol(reference_port, squeal_port):
    rng = random.Random(SEED)
    clients = []
    count = 0
    try:
        for port in [reference_port, squeal_port]:
            client = Client(port)
            clients.append(client)
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for sql_type, array_oid, element_oid in TYPES:
            for trial in range(SAMPLES_PER_TYPE):
                raw = array_payload(rng, element_oid)
                text = None
                for output_format in [0, 1]:
                    expected = conversation(clients[0], sql_type, array_oid, raw, 1, output_format)
                    actual = conversation(clients[1], sql_type, array_oid, raw, 1, output_format)
                    assert expected == actual, (sql_type, trial, raw.hex(), output_format, expected, actual)
                    if output_format == 0:
                        text = expected[1]
                    count += 1
                # Round-trip PostgreSQL's canonical text with allowed outer whitespace.
                text = b' \t' + text + b'\n '
                expected = conversation(clients[0], sql_type, array_oid, text, 0, 1)
                actual = conversation(clients[1], sql_type, array_oid, text, 0, 1)
                assert expected == actual, (sql_type, trial, text, expected, actual)
                count += 1
    finally:
        for client in clients:
            client.close()
    samples = len(TYPES) * SAMPLES_PER_TYPE
    assert count == samples * 3 == 900, count
    print(f'{count} randomized array conversations matched metadata and values exactly '
          f'({samples} arrays, seed {SEED}).')
