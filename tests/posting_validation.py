"""Time durable commits with unchanged hash and tsvector posting lists."""
from contextlib import closing
from pathlib import Path
import os
import statistics
import sys
import tempfile
import time

from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from storage import Server


def cpu_seconds(process):
    ticks = Path(f'/proc/{process.pid}/stat').read_text().split()[13:15]
    return sum(map(int, ticks)) / os.sysconf('SC_CLK_TCK')


def measure(binary):
    with tempfile.TemporaryDirectory(prefix='squeal-postings-') as tmp:
        root = Path(tmp)
        db = Server(root / 'db', root, binary=binary)
        try:
            with closing(NamedClient(db.port)) as client:
                def check(sql):
                    result = query(client, sql)
                    assert error_code(result) is None, (sql, result)
                    return rows(result)

                check('CREATE TABLE corpus (a int, b int, c int, d int, body tsvector)')
                data = ''.join(f'{i}\t{i+1}\t{i+2}\t{i+3}\talpha beta word{i}\n'
                               for i in range(10000)).encode()
                result = copy(client, 'corpus', data, chunk=8192)
                assert error_code(result) is None, result
                for key in 'abcd':
                    check(f'CREATE INDEX ON corpus USING hash ({key})')
                check('CREATE INDEX ON corpus USING gin (body)')
                check('CREATE TABLE logbook (n int)')
                check('CHECKPOINT')
                cpu = cpu_seconds(db.process)
                start = time.monotonic()
                for i in range(32):
                    check(f'INSERT INTO logbook VALUES ({i})')
                elapsed = time.monotonic() - start
                cpu = cpu_seconds(db.process) - cpu
                assert check('SELECT count(*) FROM logbook') == [['32']]
                assert check('SELECT b FROM corpus WHERE a=832') == [['833']]
                return elapsed, cpu
        finally:
            db.kill()


if __name__ == '__main__':
    binaries = [Path(path).resolve() for path in sys.argv[1:]] or [Path('target/release/squeal').resolve()]
    samples = {binary: [] for binary in binaries}
    for round_number in range(3):
        for binary in binaries:
            elapsed, cpu = measure(binary)
            samples[binary].append((elapsed, cpu))
            print(binary, round_number + 1, f'{elapsed:.3f}s wall {cpu:.3f}s server CPU', flush=True)
        binaries.reverse()
    for binary, times in samples.items():
        wall, cpu = map(statistics.median, zip(*times))
        print(binary, 'median for 32 commits', f'{wall:.3f}s wall {cpu:.3f}s server CPU')
