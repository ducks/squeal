"""Exercise CREATE TABLE AS against PostgreSQL and the unmodified setup fixtures."""
from contextlib import closing
import hashlib
from pathlib import Path
import socket
import tempfile

from copy_cases import copy, error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference

REGRESS = ROOT / '.cache/reference/postgresql-18.7/src/test/regress'


def observe(port, reload=False):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def record(label, events, code=None):
            assert error_code(events) == code, (label, events[:3])
            if code:
                results.append((label, code))
                return
            fields = [(f['name'], f['oid'], f['modifier'])
                      for e in events if e['tag'] == 'T' for f in e['columns']]
            frames = [(e['tag'], e['body_hex']) for e in events if e['tag'] not in ('T', 'D')]
            data = hashlib.sha256()
            count = 0
            for event in events:
                if event['tag'] == 'D':
                    data.update(bytes.fromhex(event['body_hex']))
                    count += 1
            results.append((label, fields, frames, count, data.hexdigest()))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not reload:
            check("CREATE TABLE src (i int NOT NULL, label varchar(8) DEFAULT 'new')")
            check("INSERT INTO src VALUES (1,'11'),(2,'22'),(3,'bad')")
            check("CREATE TABLE public.duplicate AS SELECT * FROM src")
            check("INSERT INTO duplicate (i) VALUES (NULL)")
            check("CREATE TABLE partial (n) AS SELECT i+1, label FROM src ORDER BY i DESC LIMIT 2")
            check("CREATE TABLE counted AS SELECT count(*) AS total FROM src")
            check("CREATE TABLE blank AS SELECT label::int AS n FROM src WITH NO DATA")
            check("CREATE TABLE literals AS SELECT NULL AS empty, 't' AS value")
            check("CREATE TABLE subset AS (SELECT i FROM src WHERE i > 4) WITH DATA")
            check("CREATE TABLE broken AS SELECT label::int AS n FROM src", '22P02')
            check("CREATE TABLE conflict AS SELECT i, i FROM src", '42701')
            check("CREATE TABLE duplicate AS SELECT 1", '42P07')
            check("CREATE TABLE invalid (a,b) AS SELECT 1", '42601')
            check("BEGIN")
            check("CREATE TABLE abandoned AS SELECT * FROM src")
            check("ROLLBACK")
            check("BEGIN")
            check("CREATE TABLE confirmed AS SELECT i FROM src WHERE i > 1")
            check("COMMIT")
            check("DROP TABLE src")
            command = "CREATE TABLE prepared AS SELECT 1 AS i UNION ALL SELECT 1"
            record(command, client.parse(command) + client.describe('S') +
                   client.bind([]) + client.execute() + client.sync())
            script = (REGRESS / 'sql/test_setup.sql').read_text()
            for src, target, fixture in [('onek', 'onek2', 'onek'), ('tenk1', 'tenk2', 'tenk')]:
                start = script.index(f'CREATE TABLE {src} (')
                check(script[start:script.index(';', start) + 1])
                payload = (REGRESS / f'data/{fixture}.data').read_bytes()
                record(f'COPY {src}', copy(client, src, payload, chunk=32768))
                start = script.index(f'CREATE TABLE {target} AS')
                check(script[start:script.index(';', start) + 1])
        for name in ['duplicate', 'partial', 'counted', 'confirmed', 'blank', 'literals', 'subset', 'prepared']:
            check(f'SELECT * FROM {name}')
        for table, count in [('onek2', 1000), ('tenk2', 10000)]:
            sql = f'SELECT * FROM {table}'
            client.send('Q', sql.encode() + b'\0')
            events = []
            for _ in range(count + 1):
                events.extend(client.read_until({'D', 'Z'}))
                if events[-1]['tag'] == 'Z':
                    break
            assert events[-1]['tag'] == 'Z', table
            record(sql, events)
            assert results[-1][3] == count, results[-1]
            client.events.clear()
        for name in ['broken', 'abandoned', 'conflict', 'invalid']:
            check(f'SELECT * FROM {name}', '42P01')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-ctas-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
            durable = observe(pg.port, reload=True)
        finally:
            pg.kill()
        for reload, baseline in [(False, expected), (True, durable)]:
            server = Server(root / 'store', root)
            try:
                for left, right in zip(baseline, observe(server.port, reload), strict=True):
                    assert left == right, (left, right)
            finally:
                server.kill()
        print(len(expected), 'CTAS observations matched PostgreSQL and', len(durable), 'survived restart')
