"""Check duplicate key timing, including Execute before a failing Sync."""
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
        def record(events, code=None):
            assert error_code(events) == code, (events, code)
            errors = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            commands = [e['command'] for e in events if e['tag'] == 'C']
            results.append((rows(events), commands, errors, events[-1].get('status')))

        def check(sql, code=None):
            record(query(client, sql), code)

        if not restart:
            check('CREATE TABLE pending (a INTEGER PRIMARY KEY DEFERRABLE INITIALLY DEFERRED)')
            check('CREATE TABLE immediate_pk (a INTEGER PRIMARY KEY)')
            check('INSERT INTO immediate_pk VALUES (4), (4)', '23505')
            check('INSERT INTO pending VALUES (3) RETURNING *')
        check("SELECT indimmediate FROM pg_index WHERE indrelid='pending'::regclass")
        check('SELECT * FROM pending')
        check('BEGIN')
        check('INSERT INTO pending VALUES (7), (7) RETURNING *')
        check('SELECT * FROM pending ORDER BY a')
        check('COMMIT', '23505')
        check('SELECT * FROM pending')
        check('BEGIN')
        check('INSERT INTO pending VALUES (9), (9)')
        check('DELETE FROM pending WHERE a=9')
        check('COMMIT')
        check('INSERT INTO pending VALUES (3)', '23505')
        sql = 'INSERT INTO pending VALUES ($1), ($1) RETURNING *'
        for _ in range(2):
            record(client.parse(sql))
            record(client.bind([b'1']))
            record(client.execute())
        client.send('S')
        record(client.read_until({'Z'}), '23505')
        check('SELECT * FROM pending')
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-deferred-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            db = Server(base / 'store', base)
            try:
                actual += observe(db.port, restart)
            finally:
                db.kill()
        for i, (left, right) in enumerate(zip(expected, actual, strict=True)):
            assert left == right, (i, left, right)
        print(len(expected), 'deferred primary key observations matched PostgreSQL')


if __name__ == '__main__':
    main()
