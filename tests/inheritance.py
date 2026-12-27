"""Compare INHERITS against PostgreSQL and the unmodified setup fixtures."""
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


def observe(port, reload=False, native=False):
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
            frames = [(e['tag'], e['fields']['M'] if e['tag'] == 'N' else e['body_hex']) for e in events if e['tag'] not in ('T', 'D')]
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
            script = (REGRESS / 'sql/test_setup.sql').read_text()
            for table in ('person', 'emp', 'student', 'stud_emp'):
                start = script.index(f'CREATE TABLE {table} (')
                check(script[start:script.index(';', start) + 1])
                payload = (REGRESS / f'data/{table}.data').read_bytes()
                record(f'COPY {table}', copy(client, table, payload, chunk=4096))
            check("CREATE TABLE same () INHERITS (person)")
            check("INSERT INTO same SELECT * FROM ONLY person WHERE name='joe'")
            check("CREATE VIEW people AS SELECT name, age FROM person")
            check("CREATE TABLE one (x int NOT NULL, y varchar(4))")
            check("CREATE TABLE two (y varchar(4), z text) INHERITS (one)")
            check("INSERT INTO two VALUES (NULL, 'x', 'y')", '23502')
            check("INSERT INTO two VALUES (1, 'x', 'z')")
            check("CREATE TABLE dup () INHERITS (one, one)", '42P07')
            check("CREATE TABLE invalid (x text) INHERITS (one)", '42804')
            check("CREATE TABLE other (x text)")
            check("CREATE TABLE clash () INHERITS (one, other)", '42804')
            check("CREATE TABLE missing () INHERITS (absent)", '42P01')
            check("DROP TABLE one", '2BP01')
            check("BEGIN")
            check("CREATE TABLE future () INHERITS (one)")
            check("INSERT INTO future VALUES (2,'ok')")
            check("SELECT * FROM one ORDER BY x")
            check("ROLLBACK")
            if native:
                for sql in ["DELETE FROM person", "UPDATE emp SET salary=0",
                            "ALTER TABLE one ALTER COLUMN y SET DEFAULT 'y'"]:
                    assert error_code(query(client, sql)) == '0A000', sql
        for table in ('person', 'emp', 'student', 'stud_emp', 'same', 'one', 'two'):
            check(f'SELECT * FROM {table} ORDER BY 1, 2')
            check(f'SELECT * FROM ONLY {table} ORDER BY 1, 2')
        check("SELECT p.name FROM ONLY (person) p ORDER BY 1")
        check("SELECT count(*) FROM people")
        check("SELECT count(*) FROM person p JOIN ONLY emp e ON p.name=e.name")
        check("SELECT c.relname,p.relname,i.inhseqno,i.inhdetachpending FROM pg_inherits i "
              "JOIN pg_class c ON c.oid=i.inhrelid JOIN pg_class p ON p.oid=i.inhparent "
              "WHERE c.relname IN ('emp','student','stud_emp','same','two') ORDER BY 1, 3")
        for stmt in ('SELECT count(*) FROM person', 'SELECT * FROM ONLY student ORDER BY 1'):
            record(stmt, client.parse(stmt) + client.describe('S') +
                   client.bind([]) + client.execute() + client.sync())
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-inheritance-') as tmp:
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
                for left, right in zip(baseline, observe(server.port, reload, native=True), strict=True):
                    assert left == right, (left, right)
            finally:
                server.kill()
        print(len(expected), 'inheritance observations matched PostgreSQL and', len(durable), 'survived restart')
