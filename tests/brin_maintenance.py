"""Check range maintenance with held-back page summaries and WAL recovery."""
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

        all_ranges = "SELECT brin_summarize_new_values('pages_idx')"
        if not restart:
            check("CREATE TABLE pages(i int) WITH (fillfactor=10,autovacuum_enabled=false)")
            check("CREATE INDEX pages_idx ON pages USING brin(i) WITH (pages_per_range=2)")
            check("CREATE INDEX other_idx ON pages(i)")
            check("SELECT brin_summarize_new_values('other_idx')", '42809')
            check("SELECT brin_summarize_new_values('pages')", '42809')
            check("SELECT brin_desummarize_range('missing',1)", '42P01')
            check("DROP INDEX other_idx")
            check("INSERT INTO pages SELECT x FROM generate_series(1,99) t(x)")
            for n in (0, 1, 2, 3, 12, 4294967295):
                check(f"SELECT brin_summarize_range('pages_idx',{n})")
            for n in (-1, 4294967296):
                check(f"SELECT brin_summarize_range('pages_idx',{n})", '22003')
            for n in (-1, 4294967295):
                check(f"SELECT brin_desummarize_range('pages_idx',{n})", '22003')
            check("SELECT brin_summarize_range(NULL,1)")
            check("SELECT brin_desummarize_range('pages_idx',NULL)")
            check("SELECT brin_summarize_new_values('pages_idx'::regclass) AS n")
            for n in (0, 0, 3, 4, 10000000):
                check(f"SELECT brin_desummarize_range('pages_idx',{n})")
        else:
            check("SET enable_seqscan = off")
            check("SELECT count(*) FROM pages WHERE i > 44")
            check(all_ranges)
            check(all_ranges)
            check("SELECT brin_desummarize_range('pages_idx',0)")
            check("SELECT brin_desummarize_range('pages_idx',4)")
            check("VACUUM pages")
            check("SELECT brin_summarize_range('pages_idx',0)")
            check("SELECT brin_summarize_range('pages_idx',4)")
            check("INSERT INTO pages SELECT x FROM generate_series(100,180) t(x)")
            check("SELECT count(*) FROM pages WHERE i >= 97")
            check(all_ranges)
            check("SELECT count(*) FROM pages WHERE i >= 97")
            check("SELECT brin_desummarize_range('pages_idx',0)")
            check("UPDATE pages SET i=190 WHERE i=99")
            check("DELETE FROM pages WHERE i=24")
            check("SELECT brin_summarize_range('pages_idx',0)")
            check("SELECT count(*) FROM pages WHERE i >= 98")
            check("TRUNCATE pages")
            check(all_ranges)
            check("CREATE TEMP TABLE ptmp (x integer)")
            check("CREATE INDEX tidx ON ptmp USING brin(x)")
            check("INSERT INTO ptmp VALUES (1)")
            check("SELECT brin_desummarize_range('tidx',0)")
            check("SELECT brin_summarize_new_values('tidx')")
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
            print(layout, len(actual), 'BRIN maintenance observations matched PostgreSQL')
