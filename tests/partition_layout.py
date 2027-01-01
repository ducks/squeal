"""Compare reordered partition through restart."""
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
            check("CREATE TABLE deliveries (id int, region int NOT NULL, note text) PARTITION BY LIST(region)")
            check("CREATE TABLE east (note text, id int, region int NOT NULL)")
            check("CREATE TABLE west (region int NOT NULL, note text, id int)")
            check("INSERT INTO east VALUES ('existing', 11, 1)")
            check("ALTER TABLE deliveries ATTACH PARTITION east FOR VALUES IN (3)", "23514")
            check("ALTER TABLE deliveries ATTACH PARTITION east FOR VALUES IN (1)")
            check("ALTER TABLE deliveries ATTACH PARTITION west FOR VALUES IN (2)")
            check("BEGIN")
            check("INSERT INTO deliveries VALUES (14,1,'rollback'),(15,2,'rollback')")
            check("SELECT * FROM deliveries ORDER BY id")
            check("ROLLBACK")
            check("INSERT INTO deliveries VALUES (12,2,'new'),(13,1,'other')")
            check("INSERT INTO deliveries VALUES (16,1,'batch'),(17,3,'invalid')", "23514")
            check("CREATE FUNCTION keep_delivery() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN new; END; $$")
            check("CREATE TRIGGER keep_row BEFORE INSERT ON west FOR EACH ROW EXECUTE FUNCTION keep_delivery()")
            check("INSERT INTO deliveries VALUES (18,2,'trigger')")
            check("CREATE INDEX ON deliveries(region)")
        else:
            check("INSERT INTO deliveries VALUES (19,1,'after restart'),(20,2,'more')")
        check("SELECT * FROM east ORDER BY id")
        check("SELECT * FROM west ORDER BY id")
        check("SELECT * FROM deliveries ORDER BY id")
        check("SELECT * FROM deliveries WHERE region = 2 ORDER BY id")
        if restarted:
            check("TRUNCATE deliveries")
            check("SELECT count(*) FROM deliveries")
            check("DROP TABLE deliveries")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-partition-layout-') as tmp:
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
        print(len(expected), 'reordered partition observations matched PostgreSQL')


if __name__ == '__main__':
    main()
