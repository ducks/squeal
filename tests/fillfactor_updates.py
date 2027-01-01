"""Check same-page tuple replacements and WAL recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE pages(i int) WITH (fillfactor=10,autovacuum_enabled=false)")
            check("INSERT INTO pages SELECT x FROM generate_series(1,81) t(x)")
            check("CREATE INDEX pages_idx ON pages USING brin(i) WITH (pages_per_range=1)")
            check("SELECT i, ctid FROM pages ORDER BY i")
            check("UPDATE pages SET i=i+100")
            check("SELECT i, ctid FROM pages ORDER BY i")
            check("SELECT brin_summarize_new_values('pages_idx')")
            check("UPDATE pages SET i=i-100 WHERE i>=121 AND i<=148")
            check("SELECT i, ctid FROM pages ORDER BY i")
            check("SELECT brin_summarize_new_values('pages_idx')")
            check("CREATE TABLE widths(id int, data text) WITH (fillfactor=10)")
            check("INSERT INTO widths SELECT x, repeat('x',125) FROM generate_series(1,12) t(x)")
            check("UPDATE widths SET data=repeat('y',241) WHERE id>1")
            check("SELECT id, ctid FROM widths ORDER BY id")
        else:
            check("SELECT i, ctid FROM pages ORDER BY i")
            check("UPDATE pages SET i=i*2")
            check("SELECT brin_summarize_new_values('pages_idx')")
            check("SET enable_seqscan=off")
            check("SELECT i FROM pages WHERE i>=210 ORDER BY i")
            check("SELECT count(*) FROM pages WHERE ctid < tid '(2,0)'")
            check("UPDATE widths SET data='' WHERE id%2=0")
            check("SELECT id, ctid FROM widths ORDER BY id")
            check("INSERT INTO widths VALUES (13,'')")
            check("SELECT id, data FROM widths ORDER BY id")
    return results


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
            print(layout, len(actual), 'Fillfactor update observations matched PostgreSQL')
