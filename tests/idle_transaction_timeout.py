"""Idle transaction expiration, protocol boundaries and rollback on real servers."""
import importlib.util
import json
import os
import socket
import struct
import tempfile
import time
from pathlib import Path

from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server

SETTING = 'idle_in_transaction_session_timeout'


def ok(client, sql):
    events = query(client, sql)
    assert error_code(events) is None, (sql, events)
    return events


def quiet(client, seconds=.3):
    client.sock.settimeout(seconds)
    try:
        try:
            data = client.sock.recv(1, socket.MSG_PEEK)
        except socket.timeout:
            return
        raise AssertionError(('unexpected idle response', data))
    finally:
        client.sock.settimeout(5)


def fatal(client):
    events = client.read_until({'E'})
    assert len(events) == 1, events
    fields = events[0]['fields']
    assert fields['S'] == 'FATAL' and fields['V'] == 'FATAL', fields
    assert fields['C'] == '25P03', fields
    assert fields['M'] == 'terminating connection due to idle-in-transaction timeout', fields
    client.sock.settimeout(2)
    assert client.sock.recv(1) == b'', 'expected connection close without ReadyForQuery'
    return {key: fields[key] for key in ('S', 'C', 'M')}


def cases(port):
    records = []
    observer = Client(port)
    ok(observer, 'CREATE TABLE idle_rows (id int)')
    try:
        for name in ['open_write', 'aborted', 'local', 'partial_frame', 'extended_gap',
                     'extended_error', 'activity_reset', 'disabled', 'outside_transaction',
                     'local_commit', 'local_abort', 'implicit_extended', 'copy_active']:
            client = Client(port)
            try:
                timer = 0 if name in ('disabled', 'local', 'local_commit', 'local_abort') else 200
                ok(client, f'SET {SETTING} = {timer}')
                if name == 'outside_transaction':
                    quiet(client)
                    ok(client, f'SHOW {SETTING}')
                elif name == 'implicit_extended':
                    assert error_code(client.parse('SELECT 1')) is None
                    quiet(client)
                    assert client.sync()[-1]['status'] == 'I'
                    quiet(client)
                    ok(client, 'SELECT 1')
                else:
                    ok(client, 'BEGIN')
                    if name == 'open_write':
                        ok(client, 'INSERT INTO idle_rows VALUES (9)')
                    elif name in ('aborted', 'extended_error'):
                        if name == 'aborted':
                            assert error_code(query(client, 'SELECT missing_idle_column')) == '42703'
                        else:
                            assert error_code(client.parse('SELECT missing_idle_column')) == '42703'
                            quiet(client)
                            assert client.sync()[-1]['status'] == 'E'
                    elif name in ('local', 'local_commit', 'local_abort'):
                        ok(client, f'SET LOCAL {SETTING} = 200')
                        if name == 'local_commit':
                            ok(client, 'COMMIT')
                            quiet(client)
                            ok(client, f'SHOW {SETTING}')
                        elif name == 'local_abort':
                            assert error_code(query(client, 'SELECT missing_idle_column')) == '42703'
                            quiet(client)
                            ok(client, 'ROLLBACK')
                    elif name == 'partial_frame':
                        client.sock.sendall(b'Q' + struct.pack('!I', 30) + b'SE')
                    elif name == 'extended_gap':
                        assert error_code(client.parse('SELECT 1')) is None
                        quiet(client)
                        assert client.sync()[-1]['status'] == 'T'
                    elif name == 'activity_reset':
                        for _ in range(3):
                            time.sleep(.09)
                            ok(client, 'SELECT 1')
                    elif name == 'disabled':
                        quiet(client)
                        ok(client, 'ROLLBACK')
                    elif name == 'copy_active':
                        client.send('Q', b'COPY idle_rows (id) FROM stdin\0')
                        assert client.read_until({'G', 'E'})[-1]['tag'] == 'G'
                        quiet(client)
                        client.send('c')
                        assert client.read_until({'Z'})[-1]['status'] == 'T'
                        ok(client, 'ROLLBACK')
                    if name in ('open_write', 'aborted', 'local', 'partial_frame',
                                'extended_gap', 'extended_error', 'activity_reset'):
                        result = fatal(client)
                        records.append({'case': name, 'fatal': result})
                    else:
                        records.append({'case': name, 'survived': True})
                if name in ('outside_transaction', 'implicit_extended'):
                    records.append({'case': name, 'survived': True})
                rows = ok(observer, 'SELECT * FROM idle_rows')
                assert not [event for event in rows if event['tag'] == 'D'], (name, rows)
            finally:
                client.close()
    finally:
        observer.close()
    return records


def qualify():
    spec = importlib.util.spec_from_file_location('idle_reference', ROOT / 'scripts/bench-compare.py')
    reference = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(reference)
    env = {key: value for key, value in os.environ.items() if not key.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC', PGTZ='UTC')
    report = {'settings': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference.Server('postgres', base, env)
        sq = None
        clients = []
        try:
            pg.start()
            sq = Server(base / 'squeal', base)
            clients = [Client(port) for port in (pg.port, sq.port)]
            for sql, code in [(f'SHOW {SETTING}', None), (f"SET {SETTING} = '2s'", None),
                              (f'SHOW {SETTING}', None), (f"SET {SETTING} = '-1'", '22023'),
                              (f'SHOW {SETTING}', None), (f'RESET {SETTING}', None),
                              (f'SET {SETTING} = DEFAULT', None), (f'SHOW {SETTING}', None)]:
                results = [query(client, sql) for client in clients]
                assert all(error_code(result) == code for result in results), (sql, results)
                assert normalized(results[0]) == normalized(results[1]), (sql, results)
                report['settings'].append(sql)
            for client in clients:
                client.close()
            clients = []
            report['postgres'] = cases(pg.port)
            report['squeal'] = cases(sq.port)
            assert report['postgres'] == report['squeal'], report
            sq.kill()
            sq = Server(base / 'squeal', base)
            check = Client(sq.port)
            try:
                rows = ok(check, 'SELECT * FROM idle_rows')
                assert not [event for event in rows if event['tag'] == 'D']
                report['rollback_survives_restart'] = True
            finally:
                check.close()
        finally:
            for client in clients:
                client.close()
            if sq is not None:
                sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
