"""Compare Bytea accessors, checksums, encodings and binary parameters with pinned PostgreSQL."""
from contextlib import closing
from pathlib import Path
import re
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    script = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    source = script.read_text()
    block = source.split('-- SHA-2')[1].split('-- conversions between bytea')[0]
    upstream = re.findall(r'^(?:SET|SELECT)\b[^;]*;', block, re.M)
    upstream += re.findall(r'^SELECT bit_count\([^;]+;', source, re.M)
    assert len(upstream) == 32
    yield from upstream
    yield "SELECT 3032::regproc,3033::regproc,6162::regproc,721::regproc,722::regproc,723::regproc,724::regproc,6163::regproc,6365::regproc"
    yield "SELECT bit_count(B'110'),get_bit(B'100',0),set_bit(B'101',2,0)"
    yield r"SELECT get_bit('\x81'::bytea,0),get_bit('\x81'::bytea,7::bigint),get_bit('\x81'::bytea,1)"
    yield r"SELECT set_byte('xy',0,-1),set_byte('xy',1,256),set_bit('\x00ff'::bytea,15,0)"
    yield "SELECT get_bit('x'::bytea,9223372036854775807)"
    yield "SELECT get_bit('10',0),set_bit('11',0,0)"
    yield "SELECT get_bit(NULL,NULL)"
    yield "SELECT set_bit('01',0::smallint,1)"
    yield "SELECT bit_count('01')"
    yield "SELECT get_byte('',-1)"
    yield "SELECT set_byte('',0,256)"
    yield "SELECT set_bit('a'::bytea,7,2)"
    yield "SELECT set_bit('a'::bytea,-1,2)"
    yield "SELECT bit_count(''::bytea),bit_count(NULL::bytea),set_byte(NULL,-1,2),crc32(NULL)"
    yield "SELECT encode('foo','unknown')"
    yield "SELECT decode('foo','unknown')"
    yield "SELECT crc32('123456789'),crc32c('123456789')"
    yield "SET bytea_output TO escape"
    yield r"SELECT get_bit('\x0123',8::bigint),sha224('\x00ff'),crc32c('\x00ff')"
    for n in (0, 1, 2, 55, 56, 57, 58, 113, 114, 115):
        yield f"SELECT encode(repeat('x',{n})::bytea,'Base64')"
    for text in ('Z g= =', 'Zg==Zg==', 'Zg==AAAA', 'ZH==', 'Zm8=', 'Zm9v', '==', 'Z=AA',
                 'Zg', 'Zm8*', 'Z雪', 'Zg=A', 'Zg==\n\t\r'):
        yield f"SELECT decode('{text}', 'base64')"


def observe(port):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def record(label, events):
            columns = [(c['name'], c['oid']) for e in events
                       if e['tag'] == 'T' for c in e['columns']]
            rows = [e['value_hex'] for e in events if e['tag'] == 'D']
            diagnostics = [tuple(e['fields'].get(k) for k in 'CMDHPW')
                           for e in events if e['tag'] == 'E']
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            # Execution errors can arrive after RowDescription in Squeal.
            results.append((label, [] if diagnostics else columns, rows, diagnostics, params))

        for sql in statements():
            record(sql, query(client, sql))
        data = bytes(range(256))
        for sql, oids, inputs in [
            ("SELECT get_bit($1::bytea,$2),set_bit($1::bytea,$2,1)", [],
             [[data, (n * 8 + n % 8).to_bytes(8, 'big')] for n in range(256)]),
            ("SELECT get_byte($1,$2),set_byte($1,$2,-2)", [],
             [[data, n.to_bytes(4, 'big')] for n in range(256)]),
            ("SELECT sha224($1),sha256($1),sha384($1),sha512($1),crc32($1),crc32c($1),"
             "bit_count($1),decode(encode($1,'base64'),'base64')", [17],
             [[value] for value in (data, b'', None, data * 100)]),
        ]:
            events = client.parse(sql, oids)
            assert not error_code(events), events
            record(sql, events + client.describe('S'))
            for i, values in enumerate(inputs):
                events = client.bind(values, formats=[1], results=[1])
                assert not error_code(events), events
                record((sql, i), events + client.execute() + client.sync())
                client.events.clear()
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-byte-functions-') as tmp:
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
        diff = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for pair in diff[:5]:
            print(pair)
        assert not diff, len(diff)
        print(len(actual), 'byte function observations matched PostgreSQL')
