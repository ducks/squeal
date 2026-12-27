"""Compare committed notifications and command results on real protocol sessions."""
from contextlib import closing
from pathlib import Path
import select
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as sender, closing(Client(port)) as listener:
        for client in [sender, listener]:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def record(label, events, code=None):
            assert error_code(events) == code, (label, events[:4])
            if code:
                results.append((label[:80], code))
                return
            observations = []
            for event in events:
                body = bytes.fromhex(event['body_hex'])
                if event['tag'] == 'A':
                    assert int.from_bytes(body[:4], 'big') == sender.backend_pid, event
                    body = body[4:]
                observations.append((event['tag'], body))
            results.append((label[:80], observations))

        def check(sql, code=None, client=sender):
            record(sql, query(client, sql), code)

        def quiet():
            assert not select.select([listener.sock], [], [], 0.04)[0], 'unexpected notification'

        def receive():
            record('idle delivery', listener.read_until({'A'}))

        check('SELECT pg_notification_queue_usage()')
        check('SELECT 3036::regproc, 3296::regproc')
        check("SELECT pg_notify('', 'oops')", '22023')
        check("SELECT pg_notify(NULL, 'oops')", '22023')
        check("SELECT pg_notify('" + 'é' * 32 + "',NULL)", '22023')
        check("SELECT pg_notify('test','" + 'a' * 8000 + "')", '22023')
        check("SELECT pg_notify('test','" + 'a' * 7999 + "')")
        check('LISTEN Test', client=listener)
        check('LISTEN test', client=listener)
        check('LISTEN test')
        check("NOTIFY test,'東京'")
        receive()
        check('BEGIN')
        check('NOTIFY test')
        check("SELECT pg_notify('test',NULL)")
        check("NOTIFY test,'another'")
        check('SAVEPOINT point1')
        check("NOTIFY test,'discard'")
        check('ROLLBACK TO point1')
        check('NOTIFY test')
        quiet()
        check('COMMIT')
        receive()
        receive()
        quiet()
        check('BEGIN')
        check("NOTIFY test,'discard'")
        check('ROLLBACK')
        quiet()
        check('BEGIN', client=listener)
        check('UNLISTEN *', client=listener)
        check('ROLLBACK', client=listener)
        stmt = "SELECT pg_catalog.pg_notify($1,$2)"
        record(stmt, sender.parse(stmt) + sender.describe('S'))
        record('bind', sender.bind([b'test', b'prepared'], [1], [1]) + sender.describe('P'))
        record('execute', sender.execute())
        quiet()
        record('sync', sender.sync())
        receive()
        check('UNLISTEN test', client=listener)
        check("NOTIFY test,'self'")
        quiet()
        check('UNLISTEN *')
        check('BEGIN', client=listener)
        check('LISTEN absent', client=listener)
        check('ROLLBACK', client=listener)
        check('NOTIFY absent')
        quiet()
        check('BEGIN')
        check("NOTIFY late, 'first'")
        check('LISTEN late')
        check('SAVEPOINT sub')
        check('UNLISTEN late')
        check('ROLLBACK TO sub')
        check('COMMIT')
        check('BEGIN')
        check('NOTIFY late')
        check('UNLISTEN late')
        check('COMMIT')
        check('LISTEN "Case"', client=listener)
        check('NOTIFY "Case"')
        receive()
        check('UNLISTEN *', client=listener)
        check('NOTIFY "Case"')
        quiet()
        check('SELECT pg_notification_queue_usage()')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-notify-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            for left, right in zip(expected, observe(sq.port), strict=True):
                assert left == right, (left, right)
        finally:
            sq.kill()
        print(len(expected), 'notification observations matched PostgreSQL')
