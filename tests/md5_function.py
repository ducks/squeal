"""Compare PostgreSQL md5 overload resolution, values and wire formats."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def record(label, events, code=None):
            assert error_code(events) == code, (label, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            data = [e['value_hex'] for e in events if e['tag'] == 'D']
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            results.append((label, fields if not code else [], data, params, code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SELECT md5(NULL), md5(NULL::bytea), md5(NULL::text)")
        check("SELECT md5('café雪'), pg_catalog.md5('猫'::varchar), md5('garden'::name)")
        check("SELECT md5('x'::\"char\"), md5('cat  '::bpchar)")
        check(r"SELECT md5('\x00ff00'::bytea), md5('\000\377\000'::bytea)")
        check("SELECT md5(1)", '42883')
        check("SELECT md5()", '42883')
        check("SELECT md5('x','y')", '42883')
        check("SELECT 'md5'::regproc", '42725')
        check("SELECT 2311::regproc, 2321::regproc")
        check("CREATE TABLE media (id int, path varchar, payload bytea)")
        check(r"INSERT INTO media VALUES (1,'a','\x6100'), (2,'猫','\xe78cab'), (3,NULL,NULL)")
        check("CREATE VIEW digests AS SELECT id, md5(path) AS p, md5(payload) AS b FROM media")
        check("SELECT id, p, b FROM digests WHERE p=b ORDER BY id")
        check("SELECT id, p, b FROM digests ORDER BY p,id")
        for stmt, oids, fmt, inputs in [
            ('SELECT md5($1)', [], 0, [None, b'', 'é'.encode()]),
            ('SELECT md5($1::bytea)', [], 1, [None, b'', bytes(range(256))]),
            ('SELECT md5($1)', [17], 0, [br'\x00ff', br'\123\321']),
        ]:
            record(stmt, client.parse(stmt, oids) + client.describe('S'))
            for value in inputs:
                record('bind', client.bind([value], formats=[fmt], results=[fmt]))
                record('execute', client.describe('P') + client.execute() + client.sync())
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-md5-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'md5 observations matched PostgreSQL')


if __name__ == '__main__':
    main()
