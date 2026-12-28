"""Check grouped view on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((code, events[-1]['status']))
            else:
                results.append(frames(events))

        check("CREATE TEMP TABLE things(k int PRIMARY KEY, v text)")
        check("INSERT INTO things VALUES (1,'red'),(2,'green')")
        check("CREATE TEMP VIEW bad AS SELECT k,v FROM things GROUP BY v", "42803")
        check("CREATE TEMP VIEW bykey AS SELECT k,v FROM things GROUP BY k")
        check("SELECT k+0, upper(v) FROM bykey ORDER BY k")
        check("ALTER TABLE things DROP CONSTRAINT things_pkey RESTRICT", "2BP01")
        check("DROP VIEW bykey")
        check("CREATE TEMP VIEW allcols AS SELECT k,v FROM things GROUP BY k,v")
        check("ALTER TABLE things DROP CONSTRAINT things_pkey RESTRICT")
        check("SELECT k+0, upper(v) FROM allcols ORDER BY k")
        check("DROP VIEW allcols")
        check("ALTER TABLE things ADD PRIMARY KEY(k)")
        check("CREATE TEMP VIEW both_rows AS SELECT v FROM things GROUP BY k UNION SELECT v FROM things GROUP BY k")
        check("ALTER TABLE things DROP CONSTRAINT things_pkey", "2BP01")
        check("SELECT upper(v) FROM both_rows ORDER BY v")
        check("DROP VIEW both_rows")
        check("CREATE TEMP VIEW nested AS SELECT k FROM things WHERE v IN (SELECT v FROM things GROUP BY k)")
        check("ALTER TABLE things DROP CONSTRAINT things_pkey", "2BP01")
        check("SELECT k+0 FROM nested ORDER BY k")
        check("DROP VIEW nested")
        check("ALTER TABLE things DROP CONSTRAINT things_pkey")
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
        print(len(actual), 'grouped view checks matched PostgreSQL')
