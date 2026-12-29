"""Compare NOT VALID through restart."""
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

        valid = "SELECT convalidated FROM pg_constraint WHERE conname='required_value'"
        validate = "ALTER TABLE samples VALIDATE CONSTRAINT required_value"
        identity = "ALTER TABLE samples REPLICA IDENTITY USING INDEX samples_id"
        if not restarted:
            check("CREATE TABLE samples(id int)")
            check("INSERT INTO samples VALUES(1),(NULL)")
            check("ALTER TABLE samples ADD CONSTRAINT required_value NOT NULL id NOT VALID")
            check("CREATE UNIQUE INDEX samples_id ON samples(id)")
            check(valid)
            check("INSERT INTO samples VALUES(NULL)", "23502")
            check(validate,"23502")
            check(identity,"55000")
        else:
            check(valid)
            check(identity,"55000")
            check("DELETE FROM samples WHERE id IS NULL")
            check("BEGIN")
            check(validate)
            check(valid)
            check("ROLLBACK")
            check(valid)
            check(validate)
            check(valid)
            check(identity)
            check("INSERT INTO samples VALUES(NULL)", "23502")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-not-valid-') as tmp:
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
        print(len(expected), 'NOT VALID observations matched PostgreSQL')


if __name__ == '__main__':
    main()
