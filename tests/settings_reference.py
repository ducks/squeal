"""Record real session-setting semantics against disposable PostgreSQL 18.7."""
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import extended_protocol_reference as protocol


def run(port):
    records = []

    def query(c, sql):
        c.send('Q', sql.encode() + b'\0')
        return c.read_until({'Z'})

    def case(name, statements):
        c = protocol.Client(port)
        try:
            for sql in statements:
                query(c, sql)
            for event in c.events:
                if event['direction'] == 'backend' and event['tag'] == 'S':
                    name_bytes, value_bytes, _ = bytes.fromhex(event['body_hex']).split(b'\0')
                    event['parameter'] = name_bytes.decode()
                    event['value'] = value_bytes.decode()
                elif event['direction'] == 'frontend' and event['tag'] == 'Q':
                    event['sql'] = bytes.fromhex(event['body_hex'])[:-1].decode()
            records.append({'name': name, 'events': c.events})
        finally:
            c.close()

    case('defaults', ['SHOW client_min_messages', 'SHOW standard_conforming_strings', 'SHOW intervalstyle', 'SHOW timezone', 'SHOW search_path'])
    case('set_show_reset', ["SET client_min_messages TO 'error'", 'SHOW client_min_messages', 'RESET client_min_messages', 'SHOW client_min_messages', 'SET client_min_messages = DEFAULT', 'SHOW client_min_messages'])
    case('set_session_rollback', ['BEGIN', "SET client_min_messages TO 'error'", 'SHOW client_min_messages', 'ROLLBACK', 'SHOW client_min_messages'])
    case('set_session_commit', ['BEGIN', "SET client_min_messages TO 'error'", 'COMMIT', 'SHOW client_min_messages'])
    case('set_local_commit', ["SET client_min_messages TO 'notice'", 'BEGIN', "SET LOCAL client_min_messages TO 'error'", 'SHOW client_min_messages', 'COMMIT', 'SHOW client_min_messages'])
    case('set_local_rollback', ["SET client_min_messages TO 'notice'", 'BEGIN', "SET LOCAL client_min_messages TO 'error'", 'ROLLBACK', 'SHOW client_min_messages'])
    case('set_local_outside', ["SET LOCAL client_min_messages TO 'error'", 'SHOW client_min_messages'])
    case('set_then_local_commit', ['BEGIN', "SET client_min_messages TO 'notice'", "SET LOCAL client_min_messages TO 'error'", 'COMMIT', 'SHOW client_min_messages'])
    case('local_then_set_commit', ['BEGIN', "SET LOCAL client_min_messages TO 'error'", "SET client_min_messages TO 'notice'", 'COMMIT', 'SHOW client_min_messages'])
    case('setting_error_rollback', ['BEGIN', "SET client_min_messages TO 'error'", "SET client_min_messages TO 'nonsense'", 'SHOW client_min_messages', 'ROLLBACK', 'SHOW client_min_messages'])
    case('warning_filter', ['BEGIN', 'BEGIN', 'ROLLBACK', 'COMMIT', "SET client_min_messages TO 'error'", 'BEGIN', 'BEGIN', 'ROLLBACK', 'COMMIT', 'SELECT missing'])
    case('string_parse_on_off', ['SHOW standard_conforming_strings', "SELECT 'a\\nb'", 'SET standard_conforming_strings = off', 'SHOW standard_conforming_strings', "SELECT 'a\\nb'", 'RESET standard_conforming_strings', "SELECT 'a\\nb'"])
    case('standard_strings_aliases', ['SET standard_conforming_strings = true', 'SHOW standard_conforming_strings', "SET standard_conforming_strings = 'yes'", 'SHOW standard_conforming_strings', 'SET standard_conforming_strings = 1', 'SHOW standard_conforming_strings'])
    case('interval_styles', ['SET intervalstyle = iso_8601', 'SHOW intervalstyle', 'SET intervalstyle = sql_standard', 'SHOW intervalstyle', 'SET intervalstyle = postgres_verbose', 'SHOW intervalstyle', 'SET intervalstyle = postgres', 'SHOW intervalstyle', 'RESET intervalstyle'])
    case('timezone_status_rollback', ["SET TIME ZONE 'UTC'", 'BEGIN', "SET TIME ZONE 'America/Los_Angeles'", 'SHOW timezone', 'ROLLBACK', 'SHOW timezone'])
    case('timezone_local_status_commit', ["SET timezone = 'UTC'", 'BEGIN', "SET LOCAL timezone = 'America/Los_Angeles'", 'SHOW timezone', 'COMMIT', 'SHOW timezone'])
    case('search_path_set_reset', ['SHOW search_path', 'SET search_path = public', 'SHOW search_path', 'RESET search_path', 'SHOW search_path'])
    case('unknown_and_invalid', ['SET unknown_setting = on', 'SHOW unknown_setting', 'RESET unknown_setting', 'SET intervalstyle = nonsense', "SET timezone = 'not/a/zone'", 'SET standard_conforming_strings = nonsense'])

    def extended(name, sql):
        c = protocol.Client(port)
        try:
            stages = []
            for label, fn in [('parse', lambda: c.parse(sql)), ('describe_statement', lambda: c.describe('S')), ('bind', lambda: c.bind()), ('describe_portal', lambda: c.describe('P')), ('execute', lambda: c.execute())]:
                response = fn()
                stages.append({'phase': label, 'terminal': response[-1]['tag']})
                if response[-1]['tag'] == 'E':
                    break
            c.sync()
            records.append({'name': name, 'sql': sql, 'stages': stages, 'events': c.events})
        finally:
            c.close()
    for name, sql in [
        ('prepare_set', "SET client_min_messages = 'warning'"),
        ('prepare_set_bad_name', 'SET unknown_setting = on'),
        ('prepare_set_bad_value', 'SET client_min_messages = nonsense'),
        ('prepare_show', 'SHOW client_min_messages'),
        ('prepare_show_bad_name', 'SHOW unknown_setting'),
        ('prepare_reset_bad_name', 'RESET unknown_setting'),
    ]:
        extended(name, sql)

    def cycle(name, fn):
        c = protocol.Client(port)
        try:
            fn(c)
            c.sync()
            query(c, 'SHOW timezone')
            records.append({'name': name, 'events': c.events})
        finally:
            c.close()

    def command(c, sql):
        c.parse(sql)
        c.bind()
        return c.execute()

    def local_cycle(c, prior):
        if prior:
            command(c, 'SELECT 1')
        command(c, "SET LOCAL timezone = 'America/Los_Angeles'")
        command(c, 'SHOW timezone')
    cycle('extended_local_first_execute', lambda c: local_cycle(c, False))
    cycle('extended_local_after_select_execute', lambda c: local_cycle(c, True))
    cycle('extended_session_set_status_at_sync', lambda c: (command(c, "SET timezone = 'America/Los_Angeles'"), command(c, 'SHOW timezone')))
    def extended_abort(c):
        query(c, 'BEGIN')
        command(c, "SET timezone = 'America/Los_Angeles'")
        c.sync()
        c.parse('SELECT missing')
        c.sync()
        query(c, 'ROLLBACK')
    cycle('extended_error_status_rollback', extended_abort)
    def unreported_abort(c):
        command(c, 'SET intervalstyle = iso_8601')
        c.parse('SELECT missing')
        c.sync()
        query(c, 'SHOW intervalstyle')
    cycle('unreported_setting_aborted_before_sync', unreported_abort)
    case('client_message_hidden_aliases', ['SET client_min_messages = debug', 'SHOW client_min_messages', 'SET client_min_messages = info', 'SHOW client_min_messages'])
    case('datestyle_values', ['SHOW datestyle', "SET datestyle = 'Postgres, MDY'", 'SHOW datestyle', "SET datestyle = 'ISO, MDY'", 'SHOW datestyle', 'SET datestyle = nonsense'])
    return {'server_version': 180007, 'cases': records}


def main(run_cases=run):
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    with tempfile.TemporaryDirectory(prefix='squeal-reference-') as tmp:
        env.update(HOME=tmp, LC_ALL='C', TZ='UTC')
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', 0))
            port = listener.getsockname()[1]
        data = Path(tmp) / 'data'
        binaries = protocol.transaction.BIN
        subprocess.run([str(binaries / 'initdb'), '-D', str(data), '--no-locale', '--encoding=UTF8', '--auth=trust', '--username=tester'], env=env, stdout=subprocess.DEVNULL, check=True, timeout=30)
        with (Path(tmp) / 'postgres.log').open('w') as log:
            process = subprocess.Popen([str(binaries / 'postgres'), '-D', str(data), '-h', '127.0.0.1', '-p', str(port), '-c', 'unix_socket_directories='], env=env, stdout=log, stderr=log)
            try:
                deadline = time.monotonic() + 10
                while True:
                    ready = subprocess.run([str(binaries / 'pg_isready'), '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres'], env=env, stdout=subprocess.DEVNULL, timeout=3)
                    if ready.returncode == 0:
                        break
                    if process.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError('reference startup failed')
                    time.sleep(.05)
                version = subprocess.run([str(binaries / 'psql'), '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres', '-XAtc', 'SHOW server_version_num'], env=env, capture_output=True, text=True, check=True, timeout=5)
                assert version.stdout.strip() == '180007', version.stdout
                print(json.dumps(run_cases(port), indent=2))
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)


if __name__ == '__main__':
    main()
