"""Check text COPY scratch data names and directory restrictions."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_directory import check
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port, directory):
    results = []
    path = directory / 'hand_off.data'
    with closing(NamedClient(port)) as client:
        def run(sql, code=None):
            results.append(check(client, sql, code))

        run('CREATE TABLE outbound (k int, note text)')
        run('CREATE TEMP TABLE inbound (LIKE outbound)')
        run("INSERT INTO outbound VALUES (1, 'abc'),(2,NULL)")
        run(f"COPY outbound TO '{path}'")
        results.append(path.read_bytes())
        run(f"COPY inbound FROM '{path}'")
        run("SELECT * FROM inbound ORDER BY k")
        run("DELETE FROM outbound WHERE k=1")
        run(f"COPY outbound TO '{path}'")
        results.append(path.read_bytes())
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
            (scratch / 'old.data').write_text('untouched')
            (scratch / 'link.data').symlink_to(scratch / 'old.data')
            with closing(NamedClient(db.port)) as client:
                for path in ('old.data', 'link.data', '.hidden.data', '../escape.data', 'unrelated.log'):
                    check(client, f"COPY outbound TO '{scratch}/{path}'", "42501")
                    check(client, f"COPY outbound FROM '{scratch}/{path}'", "42501")
            assert (scratch / 'old.data').read_text() == 'untouched'
        finally:
            db.kill()
        for index, pair in enumerate(zip(expected, actual, strict=True)):
            assert pair[0] == pair[1], (index, pair)
        print(len(expected), 'scratch data observations matched PostgreSQL')
