"""Compare per-key GiST text search options and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            fields = [(f['name'], f['oid']) for e in events if e['tag'] == 'T'
                      for f in e['columns']]
            records.append((sql, fields if code is None else [], rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE docs(a tsvector, b tsvector)")
            check("INSERT INTO docs VALUES ('cat dog','fish'), (NULL,'mouse')")
            check("CREATE INDEX bad ON docs USING gist(a tsvector_ops(siglen=0))", "22023")
            check("CREATE INDEX bad ON docs USING gist(a tsvector_ops(siglen=2025))", "22023")
            check("CREATE INDEX words ON docs USING gist(a tsvector_ops(siglen=32), b tsvector_ops(siglen='80'))")
            check("CREATE INDEX other ON docs USING gist(b tsvector_ops(siglen=128), a tsvector_ops)")
            check("SELECT pg_get_indexdef('words'::regclass)")
            check("INSERT INTO docs VALUES ('fox','lion')")
            check("REINDEX TABLE CONCURRENTLY docs")
        check("SELECT pg_get_indexdef('words'::regclass)")
        check("SELECT pg_get_indexdef('other'::regclass)")
        check("SELECT indclass FROM pg_index WHERE indexrelid='words'::regclass")
        check("SELECT count(*) FROM docs WHERE a @@ 'fox'::tsquery")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'GiST option observations matched PostgreSQL')
