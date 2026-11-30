"""Named statement/portal and suspended-execution PG18.7 reference traces."""
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import time
import extended_protocol_reference as protocol


class Client(protocol.Client):
    def parse(self, sql, oids=(), name='s'):
        self.send('P', name.encode() + b'\0' + sql.encode() + b'\0' + struct.pack('!H', len(oids)) + b''.join(struct.pack('!I', n) for n in oids))
        self.send('H')
        return self.read_until({'1', 'E'})

    def bind(self, values=(), formats=(), results=(), portal='p', statement='s'):
        body = portal.encode() + b'\0' + statement.encode() + b'\0'
        body += struct.pack('!H', len(formats)) + b''.join(struct.pack('!H', n) for n in formats)
        body += struct.pack('!H', len(values))
        for value in values:
            body += struct.pack('!i', -1 if value is None else len(value)) + (value or b'')
        body += struct.pack('!H', len(results)) + b''.join(struct.pack('!H', n) for n in results)
        self.send('B', body)
        self.send('H')
        return self.read_until({'2', 'E'})

    def describe(self, target, name=None):
        name = name if name is not None else ('s' if target == 'S' else 'p')
        self.send('D', target.encode() + name.encode() + b'\0')
        self.send('H')
        return self.read_until({'T', 'n', 'E'})

    def execute(self, limit=0, name='p'):
        self.send('E', name.encode() + b'\0' + struct.pack('!I', limit))
        self.send('H')
        return self.read_until({'C', 'I', 's', 'E'})

    def close_target(self, target, name=None):
        name = name if name is not None else ('s' if target == 'S' else 'p')
        self.send('C', target.encode() + name.encode() + b'\0')
        self.send('H')
        return self.read_until({'3', 'E'})


def run(port):
    records = []

    def case(name, fn):
        client = Client(port)
        try:
            fn(client)
            client.sync()
            records.append({'name': name, 'events': client.events})
        finally:
            client.close()

    def duplicate_statement(c):
        c.parse('SELECT 1')
        c.parse('SELECT 2')
        c.sync()
        c.describe('S')
        c.bind()
        c.execute()
    case('duplicate_statement_preserves_original', duplicate_statement)

    def duplicate_portal(c):
        c.parse('SELECT 1')
        c.bind()
        c.bind()
        c.sync()
        c.describe('P')
        c.sync()
        c.describe('S')
        c.bind()
        c.execute()
    case('duplicate_portal_aborts_and_cleans_portals', duplicate_portal)

    def simple_query(c):
        c.parse('SELECT 1')
        c.sync()
        c.query('SELECT 2')
        c.parse('SELECT 3', name='')
        c.describe('S')
        c.bind()
        c.execute()
    case('named_statement_survives_query_and_unnamed_parse', simple_query)

    def rollback(c):
        c.query('BEGIN')
        c.parse('SELECT 1')
        c.bind()
        c.sync()
        c.describe('P')
        c.query('ROLLBACK')
        c.describe('S')
        c.describe('P')
        c.sync()
        c.bind()
        c.execute()
    case('rollback_keeps_statement_removes_portal', rollback)

    def implicit_sync(c):
        c.parse('SELECT 1')
        c.bind()
        c.sync()
        c.describe('P')
        c.sync()
        c.describe('S')
    case('implicit_sync_removes_named_portal', implicit_sync)

    def close_statement(c):
        c.parse('SELECT 1')
        c.bind()
        c.close_target('S')
        c.execute()
        c.describe('S')
    case('close_named_statement_preserves_portal', close_statement)

    def failed_explicit(c):
        c.query('BEGIN')
        c.parse('SELECT 1')
        c.bind()
        c.parse('SELECT missing', name='bad')
        c.sync()
        c.describe('P')
        c.sync()
        c.query('ROLLBACK')
        c.describe('S')
        c.bind()
        c.execute()
    case('explicit_error_retains_failed_portal_and_statement', failed_explicit)

    def failed_lookup(c, sql, execute_first=False, unnamed=False):
        c.query('CREATE TEMP TABLE failed_probe (n int)')
        c.query('BEGIN')
        name = '' if unnamed else 'p'
        c.parse(sql)
        c.bind(portal=name)
        if execute_first:
            c.execute(name=name)
        c.parse('SELECT missing', name='bad')
        c.sync()
        c.describe('P', name)
        c.sync()
        c.describe('P', 'absent')
        c.sync()
        c.bind(portal=name)
        c.sync()
        c.close_target('P', name)
        c.describe('P', name)
        c.sync()
        c.query('ROLLBACK')
    case('failed_explicit_bound_select_portal_retention', lambda c: failed_lookup(c, 'SELECT 1'))
    case('failed_explicit_completed_select_portal_retention', lambda c: failed_lookup(c, 'SELECT 1', True))
    case('failed_explicit_bound_nodata_portal_retention', lambda c: failed_lookup(c, 'INSERT INTO failed_probe VALUES (1)'))
    case('failed_explicit_completed_nodata_portal_retention', lambda c: failed_lookup(c, 'INSERT INTO failed_probe VALUES (1)', True))
    case('failed_explicit_unnamed_portal_retention', lambda c: failed_lookup(c, 'SELECT 1', unnamed=True))

    def boundary(c, limits):
        c.query('CREATE TEMP TABLE rows_probe (n int)')
        c.query('INSERT INTO rows_probe VALUES (1), (2), (3)')
        c.parse('SELECT n FROM rows_probe ORDER BY n')
        c.bind()
        for limit in limits:
            c.execute(limit)
    case('suspend_exact_one_row_boundaries', lambda c: boundary(c, [1, 1, 1, 1]))
    case('suspend_exact_full_cardinality', lambda c: boundary(c, [3, 0]))
    case('suspend_then_finish_counts_remaining_rows', lambda c: boundary(c, [1, 0, 0]))

    def later_runtime(c):
        c.query('CREATE TEMP TABLE error_probe (n int)')
        c.query('INSERT INTO error_probe VALUES (2), (0)')
        c.parse('SELECT 10 / n FROM error_probe')
        c.bind()
        c.execute(1)
        c.execute(1)
    case('later_row_runtime_error_after_suspension', later_runtime)

    def snapshot(c):
        c.query('CREATE TEMP TABLE snapshot_probe (n int)')
        c.query('INSERT INTO snapshot_probe VALUES (1), (2), (3)')
        c.query('BEGIN')
        c.parse('SELECT n FROM snapshot_probe ORDER BY n')
        c.bind()
        c.execute(1)
        c.query('INSERT INTO snapshot_probe VALUES (4)')
        c.execute()
        c.query('COMMIT')
        c.query('SELECT n FROM snapshot_probe ORDER BY n')
    case('suspended_snapshot_excludes_interleaved_insert', snapshot)

    def bind_snapshot(c, explicit):
        c.query('CREATE TEMP TABLE bind_snapshot_probe (n int)')
        c.query('INSERT INTO bind_snapshot_probe VALUES (1), (2)')
        if explicit:
            c.query('BEGIN')
        c.parse('SELECT n FROM bind_snapshot_probe ORDER BY n')
        c.bind()
        if explicit:
            c.query('INSERT INTO bind_snapshot_probe VALUES (3)')
        else:
            c.parse('INSERT INTO bind_snapshot_probe VALUES (3)', name='writer')
            c.bind(portal='writer_portal', statement='writer')
            c.execute(name='writer_portal')
        c.execute()
        c.sync()
        if explicit:
            c.query('COMMIT')
        c.query('SELECT n FROM bind_snapshot_probe ORDER BY n')
    case('bind_snapshot_before_simple_insert_explicit', lambda c: bind_snapshot(c, True))
    case('bind_snapshot_before_other_portal_insert', lambda c: bind_snapshot(c, False))

    def drop_bound(c, completed=False, closed=False, explicit=False):
        c.query('CREATE TEMP TABLE bound_drop_probe (n int)')
        c.query('INSERT INTO bound_drop_probe VALUES (1)')
        if explicit:
            c.query('BEGIN')
        c.parse('SELECT n FROM bound_drop_probe')
        c.bind()
        if completed:
            c.execute()
        if closed:
            c.close_target('P')
        if explicit:
            c.send('Q', b'DROP TABLE bound_drop_probe\0')
            c.read_until({'Z'})
        else:
            c.parse('DROP TABLE bound_drop_probe', name='dropper')
            c.bind(portal='dropper_portal', statement='dropper')
            c.execute(name='dropper_portal')
        c.sync()
        if explicit:
            c.query('ROLLBACK')
    case('drop_bound_select_other_portal', lambda c: drop_bound(c))
    case('drop_completed_select_other_portal', lambda c: drop_bound(c, completed=True))
    case('drop_closed_select_other_portal', lambda c: drop_bound(c, closed=True))
    case('drop_bound_select_simple_query_explicit', lambda c: drop_bound(c, explicit=True))

    def recreate(c, changed):
        c.query('CREATE TEMP TABLE schema_probe (n int)')
        c.parse('SELECT n FROM schema_probe')
        c.sync()
        c.query('DROP TABLE schema_probe')
        c.query('CREATE TEMP TABLE schema_probe (n text)' if changed else 'CREATE TEMP TABLE schema_probe (n int)')
        c.query("INSERT INTO schema_probe VALUES ('new')" if changed else 'INSERT INTO schema_probe VALUES (7)')
        described = c.describe('S')
        if described[-1]['tag'] == 'E':
            c.sync()
        bound = c.bind()
        if bound[-1]['tag'] == '2':
            c.execute()
    case('schema_recreate_same_type_replans', lambda c: recreate(c, False))
    case('schema_recreate_changed_result_type', lambda c: recreate(c, True))

    def drop(c):
        c.query('CREATE TEMP TABLE drop_probe (n int)')
        c.parse('SELECT n FROM drop_probe')
        c.sync()
        c.query('DROP TABLE drop_probe')
        c.bind()
    case('drop_relation_before_bind', drop)
    return {'server_version': 180007, 'cases': records}


def main():
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    with tempfile.TemporaryDirectory(prefix='squeal-portals-') as tmp:
        env.update(HOME=tmp, LC_ALL='C', TZ='UTC')
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', 0))
            port = listener.getsockname()[1]
        data = Path(tmp) / 'data'
        bin_dir = protocol.transaction.BIN
        subprocess.run([str(bin_dir / 'initdb'), '-D', str(data), '--no-locale', '--encoding=UTF8', '--auth=trust', '--username=tester'], env=env, stdout=subprocess.DEVNULL, check=True, timeout=30)
        with (Path(tmp) / 'postgres.log').open('w') as log:
            process = subprocess.Popen([str(bin_dir / 'postgres'), '-D', str(data), '-h', '127.0.0.1', '-p', str(port), '-c', 'unix_socket_directories='], env=env, stdout=log, stderr=log)
            try:
                deadline = time.monotonic() + 10
                while True:
                    ready = subprocess.run([str(bin_dir / 'pg_isready'), '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres'], env=env, stdout=subprocess.DEVNULL, timeout=3)
                    if ready.returncode == 0:
                        break
                    if process.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError('reference startup failed')
                    time.sleep(.05)
                version = subprocess.run([str(bin_dir / 'psql'), '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres', '-XAtc', 'SHOW server_version_num'], env=env, capture_output=True, text=True, check=True, timeout=5)
                assert version.stdout.strip() == '180007', version.stdout
                print(json.dumps(run(port), indent=2))
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)


if __name__ == '__main__':
    main()
