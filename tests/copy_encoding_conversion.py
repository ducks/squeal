"""Compare every LATIN1 byte and valid EUC_JP character against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def result(events):
    return error_code(events), rows(events), [e['fields']['M'] for e in events if e['tag'] == 'E']


def characters():
    for b in range(1, 128):
        yield bytes([b])
    for b in range(0xa1, 0xe0):
        yield bytes([0x8e, b])
    for a in range(0xa1, 0xff):
        for b in range(0xa1, 0xff):
            yield bytes([a, b])
            yield bytes([0x8f, a, b])


def compare(pg, native):
    clients = [pg, native]
    for client in clients:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

    def check(sql, code=None):
        expected, actual = (result(query(c, sql)) for c in clients)
        assert expected == actual and expected[0] == code, (sql, expected, actual)

    check(r"SELECT convert_from('\xe38182','LATIN1'), convert_from('\x809fff','ISO-8859-1')")
    check(r"SELECT convert_from('\xa4a2','euc-jp'), convert_from('\x418eb18fa2c38ff4fea4a2','EUC_JP')")
    check("SELECT convert_from('','latin-1'), convert_from(NULL,'EUC_JP'), convert_from('abc',NULL)")
    check(r"SELECT convert_from('\x610062','LATIN1')", '22021')
    for value in ('e38182', '61e38182', '00', '80', 'ff61', '8e', '8e80', '8ee0', '8f',
                  '8fa1', '8fa0a1', '8fa1ff', 'a1', 'a100', 'a180', 'feff', 'f9a1e381'):
        check(f"SELECT convert_from('\\x{value}','EUC_JP')", '22021')
    for value in ('8fa2b7', 'f9a1', '61a4a2fefe'):
        check(f"SELECT convert_from('\\x{value}','EUC_JP')", '22P05')

    for name, values in [('LATIN1', (bytes([b]) for b in range(256))), ('EUC_JP', characters())]:
        for c in clients:
            assert error_code(c.parse(f"SELECT convert_from($1,'{name}')", [17])) is None
        mapped = 0
        for total, raw in enumerate(values, 1):
            observations = []
            for c in clients:
                assert error_code(c.bind([raw], formats=[1], results=[1])) is None
                observations.append(result(c.execute()))
                c.sync()
                c.events.clear()
            assert observations[0] == observations[1], (name, raw.hex(), observations)
            assert observations[0][0] in (None, '22P05' if name == 'EUC_JP' else '22021')
            mapped += observations[0][0] is None
        print(name, mapped, 'mapped and', total - mapped, 'rejected characters matched PostgreSQL')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-conversion-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            server = Server(root / 'store', root)
            try:
                with closing(Client(pg.port)) as a, closing(Client(server.port)) as b:
                    compare(a, b)
            finally:
                server.kill()
        finally:
            pg.kill()
