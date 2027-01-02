"""Compare binary COPY round trips with PostgreSQL."""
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

        run('CREATE TABLE outbound (k int,n name,v text,p point,g float8,b bool,small smallint,large bigint,f real)')
        run(f"COPY BINARY outbound TO '{path}'")
        results.append(path.read_bytes())
        run("INSERT INTO outbound VALUES (-1,'å','abc','(5.5,-1.25)',0.5,true,3,123456789012,1.25),(2,NULL,'',NULL,NULL,NULL,NULL,NULL,NULL)")
        run(f"COPY BINARY outbound TO '{path}'")
        results.append(path.read_bytes())
        run("CREATE TEMP TABLE inbound (LIKE outbound)")
        run(f"COPY BINARY inbound FROM '{path}'")
        run("SELECT * FROM inbound ORDER BY k")
        run("BEGIN")
        run(f"COPY outbound FROM '{path}' WITH (FORMAT binary)")
        run("SELECT * FROM outbound ORDER BY k")
        run("ROLLBACK")
        run("SELECT * FROM outbound ORDER BY k")
        run(f"COPY outbound (p,n,k) TO '{path}' WITH (FORMAT binary)")
        results.append(path.read_bytes())
        run(f"COPY BINARY inbound (p,n,k) FROM '{path}'")
        run("SELECT * FROM inbound ORDER BY k,v")
        run(f"COPY BINARY inbound FROM '{path}'","22P04")
        run("SELECT COUNT(*) FROM inbound")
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
        print(len(expected), 'binary import observations matched PostgreSQL')
