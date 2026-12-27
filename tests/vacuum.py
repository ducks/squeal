"""VACUUM keeps live rows, constraints and transaction errors intact."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], None if code == '23505' else e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        check('CREATE TABLE live_rows (id integer NOT NULL, label text)')
        check('ALTER TABLE live_rows ADD CONSTRAINT live_rows_pkey PRIMARY KEY (id)')
        check("INSERT INTO live_rows VALUES (1,'one'), (2,'two'), (3,'three')")
        check('DELETE FROM live_rows WHERE id = 2')
        check('VACUUM live_rows')
        check('VACUUM public.live_rows')
        check('VACUUM')
        check('SELECT * FROM live_rows ORDER BY id')
        check("INSERT INTO live_rows VALUES (1,'duplicate')", '23505')
        check('VACUUM missing_table', '42P01')
        check('BEGIN')
        check('VACUUM live_rows', '25001')
        check('ROLLBACK')
        check('SELECT * FROM live_rows ORDER BY id')
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-vacuum-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'VACUUM observations matched PostgreSQL')


if __name__ == '__main__':
    main()
