"""Compare commit policy settings and check durable acknowledgement after restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native):
    records = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            records.append((sql, normalized(events)))

        show = 'SHOW synchronous_commit'
        check(show)
        check('SET synchronous_commit = on')
        check('CREATE TABLE flushed (id integer)')
        for index, value in enumerate(['local', 'ON', 'yes', 'true', '1', 'LOCAL']):
            check(f"SET synchronous_commit = '{value}'")
            check(show)
            check(f'INSERT INTO flushed VALUES ({index})')
        check('BEGIN')
        check('SET LOCAL synchronous_commit = on')
        check(show)
        check('COMMIT')
        check(show)
        check('BEGIN')
        check("SELECT set_config('synchronous_commit', 'on', false)")
        check(show)
        check('ROLLBACK')
        check(show)
        check("SET synchronous_commit = ' on '", '22023')
        check(show)
        if native:
            for value in ['off', '0', 'no', 'false', 'remote_apply', 'remote_write']:
                result = query(client, f"SET synchronous_commit = '{value}'")
                assert error_code(result) == '0A000', result
        check(show)
        check('RESET synchronous_commit')
        check(show)
        check('SET synchronous_commit = local')
        check('RESET ALL')
        check(show)
        check('SET synchronous_commit = local')
        check('INSERT INTO flushed VALUES (6)')
    return records


def recovered(port):
    with closing(Client(port)) as client:
        results = []
        for sql in ['SHOW synchronous_commit', 'SELECT coalesce(id,NULL) FROM flushed ORDER BY id']:
            events = query(client, sql)
            assert error_code(events) is None, events
            results.append(normalized(events))
        return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sync-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port, False)
            rows = recovered(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port, True)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        db = Server(base / 'native', base)
        try:
            actual_rows = recovered(db.port)
            assert actual_rows == rows, (actual_rows, rows)
        finally:
            db.kill()
        print(len(expected), 'settings comparisons, 6 unsupported modes and restart passed')


if __name__ == '__main__':
    main()
