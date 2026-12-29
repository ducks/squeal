"""Compare inherited scans on the unmodified create_misc hierarchy."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            if code:
                results.append((sql, code))
                return
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            data = [e['body_hex'] for e in events if e['tag'] == 'D']
            notices = [e['fields']['M'] for e in events if e['tag'] == 'N']
            commands = [e['command'] for e in events if e['tag'] == 'C']
            results.append((sql, fields, data, notices, commands))

        source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/create_misc.sql'
        prefix = source.read_text().split("ALTER TABLE f_star RENAME", 1)[0]
        for statement in prefix.split(';'):
            if statement.strip():
                check(statement + ';')

        check("SELECT * FROM a_star")
        check("SELECT * FROM ONLY a_star")
        check("TABLE a_star*")
        check("TABLE ONLY (a_star)")
        check("SELECT count(*) FROM (TABLE c_star*) t")
        check("SELECT x.a FROM public.a_star * AS x WHERE x.a NOTNULL AND x.a > 21")
        check("SELECT x.k FROM b_star* AS x(cls,k) WHERE x.b ISNULL ORDER BY x.k")
        check("SELECT x.a,y.e FROM a_star* x JOIN ONLY e_star y ON x.a=y.a ORDER BY x.a")
        check("SELECT NULL ISNULL, NULL NOTNULL, 2 NOTNULL, 2+2 ISNULL, NOT 1 ISNULL")
        check("SELECT 1 AS \"notnull\", NULL AS \"isnull\"")
        check("SELECT (NULL ISNULL) NOTNULL, (1 IS NOT NULL) ISNULL")
        check("SELECT 1 ISNULL NOTNULL")
        check("SELECT * FROM ONLY a_star*", "42601")
        check("SELECT * FROM a_star**", "42601")
        check("SELECT * FROM missing_table*", "42P01")
        check("SELECT f FROM a_star*", "42703")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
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
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'inherited scan observations matched PostgreSQL')
