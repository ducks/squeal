"""Compare text LIST through restart."""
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
            check("CREATE TABLE labels (id int, tag text) PARTITION BY LIST (lower(tag))")
            check("CREATE TABLE known PARTITION OF labels FOR VALUES IN ('red', 'blue')")
            check("CREATE TABLE absent PARTITION OF labels FOR VALUES IN (NULL)")
            check("CREATE TABLE dup PARTITION OF labels FOR VALUES IN ('pink', 'blue')", "42P17")
            check("CREATE TABLE dup PARTITION OF labels FOR VALUES IN (NULL)", "42P17")
            check("INSERT INTO labels VALUES (1, 'RED'), (2, 'bLuE'), (3, NULL)")
            check("INSERT INTO labels VALUES (4, 'red'),(5, 'pink')", "23514")
            check("INSERT INTO known VALUES (6, 'BlUe')")
            check("INSERT INTO known VALUES (7, 'unknown')", "23514")
            check("INSERT INTO known VALUES (8, NULL)", "23514")
            check("INSERT INTO absent VALUES (9,NULL)")
            check("CREATE TABLE others PARTITION OF labels DEFAULT")
            check("INSERT INTO others VALUES (10,'Red')", "23514")
            check("INSERT INTO labels VALUES (11, 'TeAl')")
            check("CREATE TABLE teal PARTITION OF labels FOR VALUES IN ('teal')", "23514")
            check("BEGIN")
            check("INSERT INTO labels VALUES (12,'red'), (13,NULL)")
            check("ROLLBACK")
            check("CREATE TABLE buckets PARTITION OF labels FOR VALUES IN ('gold') PARTITION BY RANGE(id)")
            check("CREATE TABLE small PARTITION OF buckets FOR VALUES FROM (0) TO (50)")
            check("INSERT INTO labels VALUES (14, 'Gold')")
            check("INSERT INTO labels VALUES (51, 'GOLD')", "23514")
            check("INSERT INTO small VALUES (53,'gold')", "23514")
            check("INSERT INTO small VALUES (22,'red')", "23514")
            check("INSERT INTO small VALUES (23,'Gold')")
            check("CREATE TABLE mixed PARTITION OF labels FOR VALUES IN ('ink','lime') PARTITION BY LIST(tag)")
            check("CREATE TABLE plain PARTITION OF mixed FOR VALUES IN ('ink')")
            check("CREATE TABLE variants PARTITION OF mixed DEFAULT")
            check("INSERT INTO mixed VALUES (24,'ink'), (25,'Ink')")
            check("INSERT INTO variants VALUES (26,'purple')", "23514")
            check("INSERT INTO variants VALUES (27,'ink')", "23514")
            check("INSERT INTO variants VALUES (28,'LiMe')")
            check("CREATE TABLE colors (tag text, id int) PARTITION BY LIST(lower(tag))")
            check("CREATE TABLE bright PARTITION OF colors FOR VALUES IN ('pink')")
            check("CREATE TABLE rest PARTITION OF colors DEFAULT PARTITION BY RANGE(id)")
            check("CREATE TABLE low PARTITION OF rest FOR VALUES FROM (0) TO (10)")
            check("INSERT INTO low VALUES ('Pink',1)", "23514")
            check("INSERT INTO colors VALUES ('Plum',2), ('Pink',3)")
            check("INSERT INTO low VALUES ('Yellow',4)")
            check("CREATE TABLE plum PARTITION OF colors FOR VALUES IN ('plum')", "23514")
            check("CREATE TABLE exact (tag text, id int) PARTITION BY LIST (tag)")
            check("CREATE TABLE caps PARTITION OF exact FOR VALUES IN ('RED', 'BLUE')")
            check("INSERT INTO exact VALUES ('RED',15)")
            check("INSERT INTO exact VALUES ('red',16)", "23514")
        else:
            check("INSERT INTO labels VALUES (17,'ReD'),(18,'green'),(19,NULL)")
            check("INSERT INTO known VALUES (20, 'unknown')", "23514")
            check("INSERT INTO labels VALUES (21, 'gold')")
        for name in ['labels','known','absent','others','buckets','small','exact','caps','plain','variants','bright','low']:
            check(f"SELECT * FROM {name} ORDER BY id")
        check("SELECT pg_get_partkeydef('labels'::regclass)")
        if restarted:
            check("DROP TABLE labels")
            check("DROP TABLE exact")
            check("DROP TABLE colors")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-text-list-') as tmp:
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
        print(len(expected), 'text LIST observations matched PostgreSQL')


if __name__ == '__main__':
    main()
