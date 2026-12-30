"""Compare native heap sampling, correlated scans, and stored views with PostgreSQL."""
from pathlib import Path
import subprocess
import tempfile

from storage import PSQL, Server
from transaction_timeout_reference import reference


def run(port, sql, failure=False):
    result = subprocess.run(
        [PSQL, '-XAtw', '-v', 'ON_ERROR_STOP=1', '-v', 'VERBOSITY=sqlstate',
         '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres', '-c', sql],
        capture_output=True, text=True, timeout=15)
    if failure:
        assert result.returncode != 0, sql
        return result.stderr.strip()
    assert result.returncode == 0, (sql, result.stderr)
    return result.stdout.splitlines()


def populate(port):
    run(port, "CREATE TABLE observations (n int, payload text) WITH (fillfactor=35)")
    run(port, "INSERT INTO observations SELECT n, repeat('x', 164) FROM generate_series(1, 130) g(n)")
    run(port, "DELETE FROM observations WHERE n IN (12,47,118)")
    run(port, "ALTER TABLE observations SET (fillfactor=80)")
    run(port, "CREATE VIEW subset AS SELECT n FROM observations TABLESAMPLE SYSTEM (15+30) REPEATABLE (9)")


def check(port):
    answers = {}
    for method in ['SYSTEM', 'BERNOULLI']:
        for fraction, seed in [(0, 4), (100, 0), (42.5, -5.75), (55, 11)]:
            query = f"SELECT n FROM observations TABLESAMPLE {method} ({fraction}) REPEATABLE ({seed}) ORDER BY n"
            answers[query] = run(port, query)
        for projection in ['count(*)', '*']:
            query = f"""SELECT p, count(*) FROM (VALUES (20),(50),(80)) t(p),
                        LATERAL (SELECT {projection} FROM observations TABLESAMPLE {method} (p)
                                 REPEATABLE (6)) s GROUP BY p ORDER BY p"""
            answers[query] = run(port, query)
    for query in [
        'SELECT n, ctid FROM observations ORDER BY n',
        'SELECT n FROM subset ORDER BY n',
        """SELECT p, count(n) FROM (VALUES (25),(25),(75)) a(p),
           LATERAL (SELECT * FROM observations TABLESAMPLE SYSTEM (p) REPEATABLE (4)) r
           GROUP BY p ORDER BY p""",
        '''SELECT p, a.p AS left_p, b.p AS right_p FROM (VALUES (4),(4),(8)) a(p)
           FULL JOIN (VALUES (4),(6)) b(p) USING (p) ORDER BY p''',
        '''SELECT p, count(n) FROM ((VALUES (20)) a(p) FULL JOIN (VALUES (50)) b(p) USING (p)),
           LATERAL (SELECT * FROM observations TABLESAMPLE BERNOULLI (p) REPEATABLE (7)) s
           GROUP BY p ORDER BY p''',
    ]:
        answers[query] = run(port, query)
    for clause in ['SYSTEM (NULL)', 'SYSTEM (-0.5)', 'BERNOULLI (51) REPEATABLE (NULL)',
                   'BERNOULLI (101)', 'unknown_sample (4)']:
        query = 'SELECT n FROM observations TABLESAMPLE ' + clause
        answers[query] = run(port, query, True)
    return answers


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='sampling-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            populate(pg.port)
            expected = check(pg.port)
        finally:
            pg.kill()
        for create in (True, False):
            native = Server(root / 'native', root)
            try:
                if create:
                    populate(native.port)
                actual = check(native.port)
                for query, rows in expected.items():
                    assert rows == actual[query], (query, rows, actual[query])
            finally:
                native.kill()
        print(len(expected), 'sampling checks matched PostgreSQL before and after restart')
