"""Compare multi-statement Query frames and psql output with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import subprocess
import tempfile

from copy_cases import error_code
from extended_protocol_reference import Client
from storage import PSQL, Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None, inputs=()):
            client.send('Q', sql.encode() + b'\0')
            events = []
            for data in inputs:
                events.extend(client.read_until({'G', 'Z'}))
                assert events[-1]['tag'] == 'G', (sql, events)
                client.send('d', data)
                client.send('c')
            events.extend(client.read_until({'Z'}))
            assert error_code(events) == code, (sql, events)
            frames = []
            for event in events:
                tag = event['tag']
                if tag in ('E', 'N'):
                    frames.append((tag, tuple(event['fields'].get(k) for k in 'CP')))
                elif tag == 'T':
                    frames.append((tag, len(event['columns'])))
                else:
                    frames.append((tag, event['body_hex']))
            results.append((sql, frames))

        check('')
        check('; /* ; */ ; -- ;')
        check("""SELECT ';' AS "c;d";; SELECT 'it''s;'; -- ;
                 SELECT E'a;b'; SELECT $tag$c;d$tag$; /* nested /*;*/ ; */""")
        check("SELECT '雪'; SELECT missing", '42703')
        check('CREATE TABLE t (a int); INSERT INTO t VALUES (1); SELECT a FROM t')
        check('SET LOCAL extra_float_digits = 0; SHOW extra_float_digits')
        check('SHOW extra_float_digits')
        check("SET client_encoding = 'LATIN1'; SELECT 'café'; RESET client_encoding")
        check('INSERT INTO t VALUES (2); SELECT missing; INSERT INTO t VALUES (3)', '42703')
        check('INSERT INTO t VALUES (4); SELECT 1+;', '42601')
        check('INSERT INTO t VALUES (5); COMMIT; INSERT INTO t VALUES (6); SELECT missing', '42703')
        check('INSERT INTO t VALUES (7); ROLLBACK; SELECT * FROM t ORDER BY a')
        check('BEGIN; SELECT missing; ROLLBACK', '42703')
        check('ROLLBACK; SELECT 2')
        check('BEGIN; INSERT INTO t VALUES (8); ROLLBACK; SELECT * FROM t ORDER BY a')
        check('BEGIN; SAVEPOINT x; INSERT INTO t VALUES (9); SELECT missing', '42703')
        check('ROLLBACK TO x; COMMIT')
        check('COPY t FROM stdin; COPY t TO stdout; SELECT missing', '42703', [b'10\n'])
        check('COPY t TO stdout; COPY t FROM stdin; SELECT 3', '22P02', [b'bad\n'])
        check('COPY t TO stdout; COPY t FROM stdin; COPY t TO stdout', inputs=[b'11\n'])
        check('COPY t TO stdout')
        check('CREATE TABLE doomed (x int); SELECT missing', '42703')
        check('CREATE TABLE doomed (x int); DROP TABLE doomed')
        check('INSERT INTO t VALUES (12); COPY (SELECT 1/0) TO stdout; SELECT 5', '22012')
        check('COPY t TO stdout')
        check('BEGIN; INSERT INTO t VALUES (13); COMMIT; SELECT a FROM t ORDER BY a')

    script = r"""
copy (select 1) to stdout\; copy (select 2) to stdout\; select 3\; select 4;
select 0\; copy t from stdin\; copy t from stdin\; select 1;
12
\.
13
\.
select * from t order by a;
"""
    output = subprocess.run([PSQL, '-X', '-q', '-v', 'ON_ERROR_STOP=1', '-h', '127.0.0.1',
                             '-p', str(port), '-U', 'tester', 'postgres'],
                            input=script.encode(), capture_output=True, check=True, timeout=15)
    results.append(('psql', output.stdout, output.stderr))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-batch-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'simple batch wire and psql comparisons matched PostgreSQL')
