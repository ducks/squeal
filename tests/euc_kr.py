"""Check character positions, conversions and all EUC_KR pairs against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def record(label, events, code=None):
            assert error_code(events) == code, (label, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            results.append((label, fields if not code else [], rows(events), params, code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SELECT getdatabaseencoding(), getdatabaseencoding() NOT IN ('EUC_KR','UTF8')")
        check("SELECT 1039::regproc, 1714::regproc, 849::regproc")
        check("SELECT 'position'::regproc", '42725')
        check("SELECT POSITION('b' IN 'a雪bc'), POSITION('猫' IN '猫猫'), POSITION('x' IN '')")
        check("SELECT position('' IN '한글'), position('' IN ''), position('a' IN NULL), position(NULL IN 'b')")
        check("SELECT pg_catalog.position('abc', 'bc'), position('aba' IN 'aababa')")
        check("SELECT position('bc'::varchar IN 'abc'::text)")
        check(r"SELECT convert_from('\xbcf6c7d0','euc-kr'), convert_from('\xefbbbf61','UTF-8')")
        check(r"SELECT convert_from('\xe99baa','unicode'), convert_from(NULL,'EUC_KR'), convert_from('a',NULL)")
        check(r"SELECT POSITION(convert_from('\xbcf6c7d0','EUC_KR') IN "
              r"convert_from('\xb0fac7d02c20bcf6c7d02c20b1e2bcfa2c20bbee','EUC_KR'))")
        check(r"SELECT convert_from('\xa2e8bcf6a2e8a2e8','EUC_KR')")
        for value in ('00', '8000', '8141', 'a0a1', 'b0', 'a1ff', 'fea0', 'fffe', 'feff', 'a1a100'):
            check(f"SELECT convert_from('\\x{value}','EUC_KR')", '22021')
        for value in ('00', '80', 'c080', 'eda080', 'f080'):
            check(f"SELECT convert_from('\\x{value}','UTF8')", '22021')
        check("SELECT getdatabaseencoding(1)", '42883')
        check("SELECT convert_from('abc'::text,'UTF8')", '42883')
        check("SELECT POSITION(1 IN 'a')", '42883')
        check("CREATE TABLE encoded (id int, data bytea, source text)")
        check(r"INSERT INTO encoded VALUES (1,'\xbcf6c7d0','EUC_KR'), (2,'\xe99baa','UTF-8'), (3,NULL,NULL)")
        check("CREATE VIEW decoded AS SELECT id, convert_from(data,source) AS value FROM encoded")
        check("SELECT id,position('학' IN value),value FROM decoded ORDER BY id")
        for stmt, values, formats in [
            ('SELECT position($1 IN $2)', ['수'.encode(), '서울 수학'.encode()], [0]),
            ('SELECT convert_from($1,$2)', [bytes.fromhex('bcf6c7d0'), b'EUC_KR'], [1, 0]),
        ]:
            record(stmt, client.parse(stmt) + client.describe('S'))
            record('bind', client.bind(values, formats=formats, results=[1]))
            record('execute', client.execute() + client.sync())
    return results


def pairs(pg, native):
    with closing(Client(pg)) as reference_client, closing(Client(native)) as server:
        clients = [reference_client, server]
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            assert error_code(client.parse("SELECT convert_from($1, 'EUC_KR')", [17])) is None
        valid = 0
        for a in range(0xa1, 0xff):
            for b in range(0xa1, 0xff):
                raw = bytes([a, b])
                observations = []
                for client in clients:
                    assert error_code(client.bind([raw], formats=[1])) is None
                    events = client.execute()
                    client.sync()
                    observations.append((error_code(events), rows(events)))
                    client.events.clear()
                assert observations[0] == observations[1], (raw.hex(), observations)
                assert observations[0][0] in (None, '22P05')
                valid += observations[0][0] is None
        print(valid, 'mapped and', 94 * 94 - valid, 'unmapped EUC_KR pairs matched PostgreSQL')


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-euc-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            server = Server(base / 'store', base)
            try:
                expected, actual = observe(pg.port), observe(server.port)
                for a, b in zip(expected, actual, strict=True):
                    assert a == b, (a, b)
                print(len(expected), 'encoding observations matched PostgreSQL')
                pairs(pg.port, server.port)
            finally:
                server.kill()
        finally:
            pg.kill()


if __name__ == '__main__':
    main()
