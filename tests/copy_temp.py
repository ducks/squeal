"""Temporary COPY input, persistent shadowing and the scratch directory boundary."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import copy, error_code
from copy_directory import check
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port, source, scratch):
    records = []
    with closing(NamedClient(port)) as client:
        def sql(statement, code=None):
            records.append(check(client, statement, code))

        def stdin(table, data, code=None):
            events = copy(client, table, data, chunk=3)
            assert error_code(events) == code, events
            records.append((code, [e['command'] for e in events if e['tag'] == 'C'],
                            events[0]['body_hex'], events[-1]['status']))

        read = 'SELECT * FROM samples ORDER BY id'
        sql("CREATE TABLE samples (id int, v text)")
        sql("CREATE TEMP TABLE samples (id int PRIMARY KEY, v text DEFAULT 'default')")
        sql(f"COPY public.samples FROM '{source}/rows.csv' CSV")
        sql(f"COPY pg_temp.samples FROM '{source}/rows.csv' CSV")
        sql(read)
        sql("BEGIN")
        sql("SAVEPOINT checkpoint_a")
        sql(f"COPY samples FROM '{source}/duplicate.csv' CSV", "23505")
        sql(read, "25P02")
        sql("ROLLBACK TO checkpoint_a")
        sql(read)
        stdin("samples (id)", b'7\n8\n')
        sql(read)
        sql("ROLLBACK")
        sql(read)
        stdin("samples (id)", b'9\nnot_int\n', "22P02")
        sql(read)
        sql("CREATE TEMP TABLE markers (v text)")
        for data in (b'line1\nline2\nfoo\\.\nline3\n', b'line4\nline5\n\\.foo\nline6\n'):
            stdin("markers", data, "22P04")
            sql("SELECT * FROM markers")
        path = scratch / 'export.csv'
        sql(f"COPY (SELECT 12, 'comma, here'::text) TO '{path}' CSV")
        sql(f"COPY samples FROM '{path}' CSV")
        sql(read)
        sql("SELECT * FROM public.samples ORDER BY id")
        sql("CREATE TEMP TABLE transient (id int) ON COMMIT DELETE ROWS")
        sql("BEGIN")
        stdin("transient", b'4\n')
        sql("SELECT * FROM transient")
        sql("COMMIT")
        sql("SELECT * FROM transient")
        sql("CREATE TEMP TABLE oversized (a varchar(5) DEFAULT 'too long', b varchar(5))")
        stdin("oversized", b'')
        sql("COPY oversized (b) FROM STDIN", "22001")
        sql("SELECT * FROM oversized")
    with closing(NamedClient(port)) as other:
        records.append(check(other, read))
    return records


def main():
    with tempfile.TemporaryDirectory(prefix="squeal-copy-temp-") as tmp:
        base = Path(tmp)
        data, scratch = base / "input", base / "scratch"
        data.mkdir()
        scratch.mkdir()
        (data / 'rows.csv').write_bytes(b'1,"cr\rlf\ncrlf\r\n"\n2,"quoted""text"\n')
        (data / 'duplicate.csv').write_text("3,third\n1,duplicate\n")
        pg = reference(base)
        try:
            expected = observe(pg.port, data, base)
        finally:
            pg.kill()
        db = Server(base / "store", base, extra=['--copy-from-dir', data,
                                                   '--copy-scratch-dir', scratch])
        try:
            actual = observe(db.port, data, scratch)
            for pair in zip(expected, actual, strict=True):
                assert pair[0] == pair[1], pair
            with closing(NamedClient(db.port)) as client:
                check(client, "CREATE TEMP TABLE isolated (v int)")
                (scratch / 'existing.csv').write_text("34\n")
                for name in ['existing.csv', '../input/rows.csv', 'nested/other.csv']:
                    check(client, f"COPY isolated FROM '{scratch}/{name}' CSV", '42501')
                assert check(client, 'SELECT * FROM isolated')[1] == []
        finally:
            db.kill()
        db = Server(base / "store", base)
        try:
            with closing(NamedClient(db.port)) as client:
                assert check(client, "SELECT * FROM samples ORDER BY id") == expected[-1]
                check(client, "SELECT * FROM markers", "42P01")
        finally:
            db.kill()
        print(len(expected), 'temporary COPY observations matched PostgreSQL and native guards passed')


if __name__ == '__main__':
    main()
