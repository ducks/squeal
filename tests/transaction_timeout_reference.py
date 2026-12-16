"""Pinned PostgreSQL timer lifecycle observations, no Squeal compatibility credit."""
import importlib.util
import json
import os
import sys
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from extended_protocol_reference import Client
from idle_transaction_timeout import quiet
from storage import ROOT


def reference(base):
    spec = importlib.util.spec_from_file_location('transaction_reference', ROOT / 'scripts/bench-compare.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    env = {key: value for key, value in os.environ.items() if not key.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC', PGTZ='UTC')
    server = module.Server('postgres', base, env)
    server.start()
    return server


def observe(port):
    records = []
    for name in ['active_sql', 'cumulative', 'positive_change_keeps_deadline',
                 'positive_decrease_does_not_rearm', 'disable', 'enable_mid_transaction',
                 'aborted', 'copy', 'commit', 'transaction_beats_idle', 'idle_beats_transaction']:
        print("Reference case: " + name, file=sys.stderr, flush=True)
        client = Client(port)
        steps = []
        try:
            def ok(sql):
                events = query(client, sql)
                assert error_code(events) is None, (name, sql, events)
                steps.append(sql)
                return events
            def expired(sql=None, code='25P04'):
                if sql is not None:
                    client.send('Q', sql.encode() + b'\0')
                    steps.append(sql)
                events = client.read_until({'E'})
                fields = events[-1]['fields']
                assert fields['C'] == code and fields['S'] == 'FATAL', (name, fields)
                message = ('terminating connection due to transaction timeout' if code == '25P04'
                           else 'terminating connection due to idle-in-transaction timeout')
                assert fields['M'] == message
                client.sock.settimeout(2)
                assert client.sock.recv(1) == b''
                return {key: fields[key] for key in ('S', 'C', 'M')}
            outcome = None
            if name == 'enable_mid_transaction':
                ok('BEGIN')
                ok('SELECT pg_sleep(0.15)')
                ok('SET transaction_timeout = 200')
                ok('SELECT pg_sleep(0.1)')
                outcome = expired('SELECT pg_sleep(0.3)')
            elif name == 'positive_decrease_does_not_rearm':
                ok('SET transaction_timeout = 700')
                ok('BEGIN')
                ok('SELECT pg_sleep(0.1)')
                ok('SET transaction_timeout = 50')
                ok('SELECT pg_sleep(0.2)')
                ok('ROLLBACK')
            else:
                ok('SET transaction_timeout = 200')
                if name == 'active_sql':
                    outcome = expired('SELECT pg_sleep(0.4)')
                else:
                    if name == 'transaction_beats_idle':
                        ok('SET idle_in_transaction_session_timeout = 400')
                    elif name == 'idle_beats_transaction':
                        ok('SET idle_in_transaction_session_timeout = 50')
                    ok('BEGIN')
                    if name == 'cumulative':
                        ok('SELECT pg_sleep(0.1)')
                        outcome = expired('SELECT pg_sleep(0.2)')
                    elif name == 'positive_change_keeps_deadline':
                        ok('SELECT pg_sleep(0.08)')
                        ok('SET transaction_timeout = 2000')
                        outcome = expired('SELECT pg_sleep(0.3)')
                    elif name == 'disable':
                        ok('SET transaction_timeout = 0')
                        ok('SELECT pg_sleep(0.3)')
                        ok('ROLLBACK')
                    elif name == 'aborted':
                        assert error_code(query(client, 'SELECT missing_transaction_value')) == '42703'
                        steps.append('SELECT missing_transaction_value')
                        quiet(client, .3)
                        ok('ROLLBACK')
                    elif name == 'copy':
                        ok('CREATE TEMP TABLE transaction_copy (id int)')
                        client.send('Q', b'COPY transaction_copy FROM stdin\0')
                        assert client.read_until({'G', 'E'})[-1]['tag'] == 'G'
                        steps.append('COPY transaction_copy FROM stdin (no input)')
                        quiet(client, .3)
                        steps.append('COPY input stalled past deadline without a response')
                        client.send('d', b'1\n')
                        steps.append('COPY data resumes execution')
                        outcome = expired()
                    elif name == 'commit':
                        ok('COMMIT')
                        quiet(client, .3)
                        ok('SELECT 1')
                    elif name == 'transaction_beats_idle':
                        outcome = expired()
                    elif name == 'idle_beats_transaction':
                        outcome = expired(code='25P03')
            records.append({'case': name, 'statements': steps, 'fatal': outcome, 'completed': True})
        finally:
            client.close()
    return {'engine': 'PostgreSQL reference only', 'squeal_pass_credit': 0, 'cases': records}


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        pg = reference(Path(temporary))
        try:
            print(json.dumps(observe(pg.port), indent=2))
        finally:
            pg.kill()
