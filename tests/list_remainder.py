"""Compare list remainder through restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields, rows(events), code))

        if not restarted:
            check("CREATE TABLE bins (id int NOT NULL, sample float8 NOT NULL DEFAULT random()) PARTITION BY LIST ((id % 3))")
            for name,key in [('first',0),('second',1),('third',2),('negative',-1)]:
                check(f"CREATE TABLE bins_{name} PARTITION OF bins FOR VALUES IN ({key})")
            check("SELECT setseed(0.375)")
            check("INSERT INTO bins(id) VALUES (-4),(0),(4),(8),(100)")
            check("SELECT random()")
            check("BEGIN")
            check("INSERT INTO bins(id) VALUES (6),(7)")
            check("ROLLBACK")
            check("INSERT INTO bins(id) VALUES (11),(-5)", "23514")
        else:
            check("SELECT setseed(-0.25)")
            check("INSERT INTO bins(id) VALUES (6),(7)")
        for name in ['bins', 'bins_first','bins_second','bins_third','bins_negative']:
            check(f"SELECT * FROM {name} ORDER BY id")
        check("SELECT pg_get_partkeydef('bins'::regclass)")
        if restarted:
            check("DROP TABLE bins")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-list-remainder-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in [False, True]:
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart))
            finally:
                db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'list remainder observations matched PostgreSQL')


if __name__ == '__main__':
    main()
