"""Compare SP-GiST text equality and domain bitmap scans with PostgreSQL."""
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
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not restart:
            check("CREATE DOMAIN title AS varchar")
            check("CREATE TABLE names (entry title)")
            check("CREATE INDEX name_tree ON names USING spgist(entry)")
            check("INSERT INTO names VALUES ('fee'), ('fi'), ('fo'), ('fum')")
            check("EXPLAIN (COSTS OFF) SELECT * FROM names WHERE entry='fo'")
            check("CREATE TABLE labels (s text)")
            check("INSERT INTO labels SELECT repeat('a',128)||i FROM generate_series(1,100) i")
            check("CREATE INDEX label_tree ON labels USING spgist(s) WITH (fillfactor=15)")
            check("INSERT INTO labels SELECT 'echo' FROM generate_series(1,70) i")
            check("INSERT INTO labels VALUES (NULL), (''), ('a'), ('α'), ('αβ'), ('αβγ'),"
                  "('echoes'), ('echo'), ('ech'), (repeat('a',128))")
        check("SET enable_seqscan=off")
        check("SELECT * FROM names WHERE entry='fo'")
        for setting in ['on', 'off']:
            check(f"SET enable_bitmapscan={setting}")
            for key in ['', 'a', 'α', 'αβ', 'αγ', 'ech', 'echo', 'echoes', 'echox',
                        'a'*128, 'a'*128+'45', 'a'*127+'b', 'zz']:
                check(f"SELECT count(*) FROM labels WHERE s='{key}'")
        check("DELETE FROM labels WHERE s='echo'")
        check("SELECT count(*) FROM labels WHERE s='echo'")
        check("REINDEX INDEX label_tree")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-text-spgist-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'text SP-GiST observations matched PostgreSQL')


if __name__ == '__main__':
    main()
