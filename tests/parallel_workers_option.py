"""Compare advisory relation worker counts and numeric variance transactions."""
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
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            errors = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, fields, rows(events), errors))

        def options(name):
            check(f"SELECT reloptions FROM pg_class WHERE oid='{name}'::regclass")

        def variance(sql):
            check(sql)
            check("BEGIN")
            check("ALTER TABLE num_variance SET (parallel_workers = 4)")
            check("SET LOCAL parallel_setup_cost = 0")
            check("SET LOCAL max_parallel_workers_per_gather = 4")
            check(sql)
            options('num_variance')
            check("SHOW parallel_setup_cost")
            check("SHOW max_parallel_workers_per_gather")
            check("ROLLBACK")
            options('num_variance')
            check("SHOW parallel_setup_cost")
            check("SHOW max_parallel_workers_per_gather")

        if not restart:
            check("CREATE TABLE num_variance (a numeric)")
            for value in ['0', '3e-500', '-3e-500', '4e-500 - 1e-16383', '-4e-500 + 1e-16383']:
                check(f"INSERT INTO num_variance VALUES ({value})")
            variance("SELECT trim_scale(variance(a) * 1e1000) FROM num_variance")
            check("DELETE FROM num_variance")
            check("INSERT INTO num_variance SELECT 9e131071 + x FROM generate_series(1, 5) x")
            variance("SELECT variance(a) FROM num_variance")
            check("DROP TABLE num_variance")

            check("CREATE TABLE parent_jobs (id int) PARTITION BY RANGE(id)")
            check("ALTER TABLE parent_jobs SET (parallel_workers=3)", "42809")
            check("DROP TABLE parent_jobs")
            check("CREATE TABLE jobs (payload text) WITH (parallel_workers=1025)", "22023")
            check("CREATE TABLE jobs (payload text) WITH (parallel_workers=0,fillfactor=80)")
            options('jobs')
            for value in ['1024', '1024.5', "'0x10'", "'010'", '3.5', '0']:
                check(f"ALTER TABLE jobs SET (parallel_workers={value})")
                options('jobs')
            check("ALTER TABLE jobs SET (fillfactor='0120')")
            options('jobs')
            for value in ['-1', '1025', '1024.6', "'bad'", "'NaN'", '2147483648', "'08'", "'1e-500'", "'0x+F'"]:
                check(f"ALTER TABLE jobs SET (fillfactor=90,parallel_workers={value})", "22023")
            check("ALTER TABLE jobs SET (parallel_workers=5,parallel_workers=2)", "22023")
            check("ALTER TABLE jobs SET (toast.parallel_workers=2)", "22023")
            options('jobs')
            check("ALTER TABLE jobs SET (parallel_workers=7)")
            check("BEGIN")
            check("ALTER TABLE jobs RESET (parallel_workers)")
            options('jobs')
            check("ROLLBACK")
        options('jobs')
        if restart:
            check("ALTER TABLE jobs RESET (parallel_workers)")
            options('jobs')
            check("ALTER TABLE jobs RESET (fillfactor)")
            options('jobs')
            check("DROP TABLE jobs")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-workers-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            actual = []
            for restart in (False, True):
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'parallel_workers observations matched PostgreSQL')


if __name__ == '__main__':
    main()
