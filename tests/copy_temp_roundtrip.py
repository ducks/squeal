"""Exercise CSV options across file output, temporary input and rollback."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_directory import check
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port, directory):
    results = []
    path = directory / 'hand_off.csv'
    with closing(NamedClient(port)) as client:
        def run(sql, code=None):
            results.append(check(client, sql, code))

        run('CREATE TEMP TABLE outbound (seq int, "col,2" text, note text)')
        run('CREATE TEMP TABLE inbound (LIKE outbound)')
        run(r"""INSERT INTO outbound VALUES
            (1, 'a,b', E'one\r\ntwo'), (2, 'a''b', E'c\\d'),
            (3, '', NULL), (4, E'one\rtwo', '"double"'),
            (5, E'\\.', E'one\ntwo')""")
        read = 'SELECT * FROM inbound ORDER BY seq'
        custom = "QUOTE '''', ESCAPE E'\\\\'"
        for options in ('', ', ' + custom):
            run(f"COPY outbound TO '{path}' WITH (FORMAT CSV, HEADER{options})")
            results.append(path.read_bytes())
            load = f"COPY inbound FROM '{path}' WITH (FORMAT CSV, HEADER MATCH{options})"
            run('BEGIN')
            run(load)
            run(read)
            run('ROLLBACK')
            run(read)
            run(load)
            run(read)
            path.write_bytes(path.read_bytes().replace(b'seq', b'wrong', 1))
            run(load, '22P04')
            run(read)
            run('TRUNCATE inbound')
        run(f"COPY outbound TO '{path}' CSV QUOTE '''' ESCAPE E'\\\\'")
        results.append(path.read_bytes())
        run(f"COPY inbound FROM '{path}' CSV QUOTE '''' ESCAPE E'\\\\'")
        run(read)
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-temp-roundtrip-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, base)
        finally:
            pg.kill()
        scratch = base / 'files'
        scratch.mkdir()
        db = Server(base / 'store', base, extra=['--copy-scratch-dir', scratch])
        try:
            actual = observe(db.port, scratch)
        finally:
            db.kill()
        for index, pair in enumerate(zip(expected, actual, strict=True)):
            assert pair[0] == pair[1], (index, pair)
        print(len(expected), 'temporary CSV observations matched PostgreSQL')
