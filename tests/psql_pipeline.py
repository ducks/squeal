"""Compare pipelined extended requests, recovery and maintenance boundaries."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_wire import bind, execute, parse
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference
from wire_server import packet


SYNC = packet(b'S')
FLUSH = packet(b'H')


def command(sql, values=(), name=b''):
    return (parse(sql, name=name) + bind(values, statement=name)
            + packet(b'D', b'P\0') + execute())


def response(events):
    return [(e['tag'], (e['fields']['C'], e['fields']['M']) if e['tag'] in 'EN'
             else e['body_hex']) for e in events]


def observe(port):
    records = []
    with closing(NamedClient(port)) as c:
        def check(sql):
            events = query(c, sql)
            assert error_code(events) is None, (sql, events)
            return rows(events)

        def pipeline(*parts, syncs=1):
            c.sock.sendall(b''.join(parts) + SYNC)
            records.append([response(c.read_until({'Z'})) for _ in range(syncs)])

        check('CREATE TABLE pipe_rows (id int PRIMARY KEY, label text)')
        check("INSERT INTO pipe_rows VALUES (1, 'one'), (2, 'two')")
        check('CREATE INDEX by_label ON pipe_rows (label)')
        records.append(response(query(c, 'SELECT')))
        records.append(response(query(c, 'CREATE TABLE pipe_snapshot AS SELECT id FROM pipe_rows')))
        records.append(response(query(c, 'SELECT FROM pipe_snapshot')))
        pipeline(command('SELECT'), command('SELECT FROM pipe_rows'))
        pipeline(command('SELECT $1', [b'one']), FLUSH,
                 command('SELECT $1, $2', [b'two', b'three']), SYNC, SYNC,
                 command('SELECT 4'), syncs=3)
        for failed in [command('SELECT $1'), command('SELECT', [b'unused']),
                       command('SELECT $1, $2', [b'a'], name=b'pair')]:
            pipeline(failed, command('SELECT 123'), FLUSH, SYNC,
                     command('SELECT 456'), syncs=2)
        pipeline(command('INSERT INTO pipe_rows (id) VALUES ($1)', [b'3']),
                 command('BEGIN'), command('ROLLBACK'))
        records.append(check('SELECT id FROM pipe_rows ORDER BY id'))
        pipeline(command('BEGIN'), command('SELECT $1'), SYNC, command('ROLLBACK'), syncs=2)
        pipeline(command("SET LOCAL statement_timeout='1h'"), command('SHOW statement_timeout'),
                 SYNC, command('SHOW statement_timeout'), command("SET LOCAL statement_timeout='2h'"),
                 command('SHOW statement_timeout'), syncs=2)
        for sql in ['SAVEPOINT x', 'LOCK pipe_rows', 'VACUUM pipe_rows',
                    'REINDEX TABLE CONCURRENTLY pipe_rows']:
            pipeline(command(sql), command('SELECT 2'))
            pipeline(command('SELECT 1'), command(sql), command('SELECT 2'))
        pipeline(command('SELECT 1'), SYNC, command('VACUUM pipe_rows'), syncs=2)
        pipeline(command('SELECT 1'), command('LOCK missing'))
        pipeline(command('BEGIN'), command('VACUUM pipe_rows'), SYNC, command('ROLLBACK'), syncs=2)
        with closing(NamedClient(port)) as waiter:
            assert error_code(query(waiter, "SET lock_timeout = 50")) is None
            c.sock.sendall(command('BEGIN') + command('LOCK TABLE pipe_rows') + FLUSH)
            records.append(response(c.read_until({'C'})) + response(c.read_until({'C'})))
            assert error_code(query(waiter, 'SELECT id FROM pipe_rows')) == '55P03'
            pipeline(command('ROLLBACK'))
            assert error_code(query(waiter, 'SELECT id FROM pipe_rows')) is None
        indexes = "SELECT oid FROM pg_class WHERE relname IN ('pipe_rows_pkey','by_label') ORDER BY relname"
        before = check(indexes)
        pipeline(command('REINDEX TABLE CONCURRENTLY pipe_rows'), command('SELECT $1'))
        after = check(indexes)
        assert len(after) == 2 and all(a != b for a, b in zip(before, after, strict=True))
        check('REINDEX TABLE pipe_rows')
        assert after == check(indexes)
        records.append(check("SELECT id FROM pipe_rows WHERE label='two'"))
    return records, after


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-pipeline-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected, _ = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'store', base)
        try:
            actual, saved = observe(db.port)
        finally:
            db.kill()
        for i, (left, right) in enumerate(zip(expected, actual, strict=True)):
            assert left == right, (i, left, right)
        db = Server(base / 'store', base)
        try:
            with closing(NamedClient(db.port)) as c:
                sql = "SELECT oid FROM pg_class WHERE relname IN ('pipe_rows_pkey','by_label') ORDER BY relname"
                assert rows(query(c, sql)) == saved
        finally:
            db.kill()
        print(len(expected), 'pipeline observations and index identities across restart matched')


if __name__ == '__main__':
    main()
