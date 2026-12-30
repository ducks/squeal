"""Compare POSITION over bytea and binary parameters with pinned PostgreSQL."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    script = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    block = script.read_text().split('-- E021-11 position expression')[1].split('-- T312 character overlay')[0]
    upstream = [s for s in block.splitlines() if s.startswith('SELECT ')]
    assert len(upstream) == 7
    yield from upstream
    yield "SELECT 2014::regproc,1698::regproc,849::regproc"
    yield r"SELECT position('\x00ff' IN '\x1100ff00ff'::bytea)"
    yield r"SELECT position('\xff'::bytea IN '\x0001ff')"
    yield r"SELECT position(''::bytea IN ''::bytea),position(NULL IN 'x'::bytea)"
    yield r"SELECT position('\x01010102'::bytea IN '\x010101010102'::bytea)"
    yield r"SELECT pg_catalog.position('\x001122'::bytea,'\x1122'::bytea)"
    yield r"SELECT position('a'::text IN 'xyz'::bytea)"
    yield r"SELECT position('a'::bytea IN 'xyz'::text)"
    yield r"SELECT position(1 IN 'xyz'::bytea)"
    yield "CREATE TABLE searches(id int,needle bytea,data bytea)"
    yield (r"INSERT INTO searches VALUES (1,'\x80','\x008080'),(2,NULL,'\xdead'),"
           r"(3,'\x00',NULL),(4,'\x0123','\x2301'),(5,'\x','\xdead')")
    yield "SELECT id,position(needle IN data) FROM searches ORDER BY id"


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
            results.append((label, columns, rows, diagnostics, params))

        for sql in statements():
            record(sql, query(client, sql))
        for sql, oids in [
            ('SELECT position($1 IN $2::bytea)', []),
            ('SELECT position($1::bytea IN $2)', []),
            ('SELECT position($1 IN $2)', [17, 17]),
        ]:
            events = client.parse(sql, oids)
            assert not error_code(events), events
            record(sql, events + client.describe('S'))
            data = bytes(range(256)) * 2
            for i, needle in enumerate([bytes([b]) for b in range(256)] +
                                       [b'', None, b'\xff\x00', b'\xff\xff', data, data+b'x']):
                events = client.bind([needle, data], formats=[1], results=[1])
                assert not error_code(events), events
                record((sql, i), events + client.execute() + client.sync())
                client.events.clear()
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-bytea-position-') as tmp:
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
        print(len(actual), 'POSITION observations matched PostgreSQL')
