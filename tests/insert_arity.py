"""Check INSERT target counts and error locations against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query
from copy_directory import check
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    observations = []
    with closing(NamedClient(port)) as c:
        check(c, 'CREATE TABLE parcels (id int, qty int DEFAULT 4, "Label" text)')

        def failure(sql, prepared=False):
            if prepared:
                events = c.named_parse(sql, 'invalid')
                c.send('S')
                assert c.read_until({'Z'})[-1]['status'] == 'I'
            else:
                events = query(c, sql)
            errors = [e['fields'] for e in events if e['tag'] == 'E']
            assert len(errors) == 1 and errors[0]['C'] == '42601', (sql, events)
            observations.append((sql, *(errors[0].get(k) for k in ('C', 'M', 'P', 'H'))))

        for sql in [
            'INSERT INTO parcels(id, qty, "Label") VALUES (DEFAULT, DEFAULT)',
            'INSERT INTO parcels(id, qty, "Label") VALUES (1, 2)',
            'INSERT INTO parcels(id) VALUES (1, 2)',
            'INSERT INTO parcels(id) VALUES (DEFAULT, DEFAULT)',
            'INSERT INTO parcels(id, /* café */ "Label", qty) VALUES (1)',
            "INSERT INTO parcels VALUES (2, 3, 'ë', 42)",
            'INSERT INTO parcels VALUES (1, 2), (DEFAULT)',
            'INSERT INTO parcels(id) VALUES (1), (2, 3)',
            'INSERT INTO parcels(id) VALUES (1, (4 + 2)::int)',
            'INSERT INTO parcels(id) VALUES (1, 4 + 2)',
            'INSERT INTO parcels(id, qty) VALUES ((1, 2))',
        ]:
            failure(sql)
        failure('INSERT INTO parcels(id, qty) VALUES ($1)', prepared=True)
        failure('INSERT INTO parcels(id) VALUES ($1, $2)', prepared=True)
        observations.append(check(c, 'SELECT count(*) FROM parcels'))
        observations.append(check(c, 'INSERT INTO parcels VALUES (1), (2)'))
        observations.append(check(c, 'INSERT INTO parcels(qty, id) VALUES (DEFAULT, 3)'))
        observations.append(check(c, 'SELECT * FROM parcels ORDER BY id'))
    return observations


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-insert-arity-') as directory:
        base = Path(directory)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'store', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'INSERT arity observations matched PostgreSQL')
