"""Compare partition collations with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('P')) for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        if not restart:
            check('CREATE TABLE letters(a text collate "C",b text collate "C") PARTITION BY RANGE(a)')
            check("CREATE TABLE early PARTITION OF letters (a collate \"POSIX\") FOR VALUES FROM ('a') TO ('m')")
            check("CREATE TABLE late PARTITION OF letters (b collate \"POSIX\") FOR VALUES FROM ('m') TO ('z')")
            check("INSERT INTO letters VALUES('j','ok'),('m','right')")
            check('CREATE TABLE tags(a text) PARTITION BY RANGE(a collate "POSIX")')
            check("CREATE TABLE tags1 PARTITION OF tags FOR VALUES FROM ('a' collate \"C\") TO ('d')")
            check("CREATE TABLE tags2 PARTITION OF tags FOR VALUES FROM (name 'f' collate \"C\") TO (name 'p')")
            check("INSERT INTO tags VALUES('g'),('a'),('l')")
        for t in ['early','late','tags1','tags2']:
            check(f"SELECT * FROM {t} ORDER BY a")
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
            print(layout, len(actual), 'partition collations observations matched PostgreSQL')
