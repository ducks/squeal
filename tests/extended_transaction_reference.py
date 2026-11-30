"""Record unsynchronized extended transactions against a disposable pinned PG."""
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / '.cache/reference/install/bin'


def packet(tag, data=b''):
    return tag.encode() + struct.pack('!I', len(data) + 4) + data


def exact(sock, size):
    result = b''
    while len(result) < size:
        chunk = sock.recv(size - len(result))
        if not chunk:
            raise EOFError('reference connection closed')
        result += chunk
    return result


def receive(sock):
    tag = exact(sock, 1).decode()
    size = struct.unpack('!I', exact(sock, 4))[0]
    if not 4 <= size <= 1048576:
        raise ValueError(f'invalid frame length {size}')
    body = exact(sock, size - 4)
    record = {'tag': tag, 'body_hex': body.hex()}
    if tag in ('E', 'N'):
        record['fields'] = {field[:1].decode(): field[1:].decode()
                            for field in body.split(b'\0') if field}
    elif tag == 'C':
        record['command'] = body[:-1].decode()
    elif tag == 'Z':
        record['status'] = body.decode()
    elif tag == 'D':
        count = struct.unpack('!h', body[:2])[0]
        pos, values = 2, []
        for _ in range(count):
            length = struct.unpack('!i', body[pos:pos + 4])[0]
            pos += 4
            values.append(None if length == -1 else body[pos:pos + length].decode())
            if length >= 0:
                pos += length
        record['values'] = values
    return record


class Client:
    def __init__(self, port):
        self.sock = socket.create_connection(('127.0.0.1', port), timeout=5)
        self.events = []
        data = struct.pack('!I', 196608) + b'user\0tester\0database\0postgres\0\0'
        try:
            self.sock.sendall(struct.pack('!I', len(data) + 4) + data)
            self.read_until({'Z'})
        except BaseException:
            self.sock.close()
            raise
        self.events.clear()

    def send(self, tag, data=b''):
        self.events.append({'direction': 'frontend', 'tag': tag, 'body_hex': data.hex()})
        self.sock.sendall(packet(tag, data))

    def read_until(self, tags):
        result = []
        deadline = time.monotonic() + 10
        while len(result) < 256:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError('reference response deadline exceeded')
            self.sock.settimeout(min(remaining, 5))
            event = receive(self.sock)
            self.events.append({'direction': 'backend', **event})
            result.append(event)
            if event['tag'] in tags:
                return result
        raise ValueError('reference response message limit exceeded')

    def query(self, sql):
        self.send('Q', sql.encode() + b'\0')
        result = self.read_until({'Z'})
        if any(r['tag'] == 'E' for r in result):
            raise AssertionError((sql, result))
        return result

    def extended(self, sql):
        self.send('P', b'\0' + sql.encode() + b'\0' + struct.pack('!h', 0))
        self.send('B', b'\0\0' + struct.pack('!hhh', 0, 0, 0))
        self.send('E', b'\0' + struct.pack('!I', 0))
        self.send('H')
        return self.read_until({'C', 'E', 'I'})

    def sync(self):
        self.send('S')
        return self.read_until({'Z'})

    def close(self):
        self.sock.close()


def run(port):
    observer = Client(port)
    records = []
    try:
        version = observer.query('SHOW server_version_num')
        assert [r['values'] for r in version if r['tag'] == 'D'] == [['180007']]
        observer.query('CREATE TABLE cycle_probe (n int)')

        def case(name, actions):
            observer.query('TRUNCATE cycle_probe')
            observer.events.clear()
            client = Client(port)
            snapshots = []

            def visible(label):
                rows = observer.query('SELECT n FROM cycle_probe ORDER BY n')
                snapshots.append({'label': label, 'rows': [r['values'] for r in rows if r['tag'] == 'D']})

            try:
                actions(client, visible)
                records.append({'name': name, 'events': client.events,
                                'observer_events': observer.events.copy(), 'snapshots': snapshots})
            finally:
                client.close()

        def implicit(c, visible):
            c.extended('INSERT INTO cycle_probe VALUES (1)')
            visible('before_sync')
            c.extended('INSERT INTO cycle_probe VALUES (2)')
            c.sync()
            visible('after_sync')
        case('successful_implicit_cycle', implicit)

        def failure(c, visible, sql):
            c.extended('INSERT INTO cycle_probe VALUES (1)')
            c.extended(sql)
            visible('after_error_before_sync')
            c.send('Q', b'INSERT INTO cycle_probe VALUES (99)\0')
            c.send('H')
            c.sync()
            visible('after_sync_discarded_query')
            c.extended('INSERT INTO cycle_probe VALUES (2)')
            c.sync()
            visible('after_recovery')
        case('parse_error_rolls_back_cycle', lambda c, v: failure(c, v, 'SELECT missing'))
        case('bind_error_rolls_back_cycle', lambda c, v: failure(c, v, "INSERT INTO cycle_probe VALUES ('bad'::text::int)"))
        # Volatile random() prevents the planner from folding the error at Bind.
        case('execute_error_rolls_back_cycle', lambda c, v: failure(c, v, 'INSERT INTO cycle_probe VALUES (1 / (random() * 0)::int)'))

        def promotion(c, visible):
            c.extended('INSERT INTO cycle_probe VALUES (1)')
            c.extended('BEGIN')
            c.sync()
            visible('after_begin_sync')
            c.extended('INSERT INTO cycle_probe VALUES (2)')
            c.sync()
            visible('after_second_sync')
            c.extended('COMMIT')
            visible('after_commit_before_sync')
            c.sync()
            visible('after_commit_sync')
        case('begin_promotes_implicit_writes', promotion)

        def explicit_failure(c, visible):
            c.extended('BEGIN')
            c.sync()
            c.extended('INSERT INTO cycle_probe VALUES (1)')
            c.extended('SELECT missing')
            observer.query("SET lock_timeout = '3s'")
            observer.query('BEGIN')
            observer.query('LOCK TABLE cycle_probe IN ACCESS EXCLUSIVE MODE')
            visible('after_error_lock_released_before_sync')
            observer.query('ROLLBACK')
            c.sync()
            visible('failed_explicit_sync')
            c.extended('ROLLBACK')
            c.sync()
            visible('after_rollback')
        case('explicit_error_sync_retains_failed_block', explicit_failure)

        def boundary(c, visible, command):
            c.extended('BEGIN')
            c.extended('INSERT INTO cycle_probe VALUES (1)')
            c.extended(command)
            visible('after_control_before_sync')
            c.extended('INSERT INTO cycle_probe VALUES (2)')
            c.extended('SELECT missing')
            c.sync()
            visible('after_later_error_sync')
        case('commit_immediate_boundary', lambda c, v: boundary(c, v, 'COMMIT'))
        case('rollback_immediate_boundary', lambda c, v: boundary(c, v, 'ROLLBACK'))

        def disconnect(c, visible, terminate):
            c.extended('INSERT INTO cycle_probe VALUES (1)')
            visible('before_disconnect')
            if terminate:
                c.send('X')
                assert c.sock.recv(1) == b''
            else:
                c.close()
            # A conflicting write must complete once the disconnected owner exits.
            observer.query('SET lock_timeout = \'3s\'')
            observer.query('BEGIN')
            result = observer.query('LOCK TABLE cycle_probe IN ACCESS EXCLUSIVE MODE')
            assert not any(r['tag'] == 'E' for r in result), result
            visible('after_disconnect_lock_released')
            observer.query('ROLLBACK')
        case('disconnect_before_sync', lambda c, v: disconnect(c, v, False))
        case('terminate_before_sync', lambda c, v: disconnect(c, v, True))
        return {'server_version': 180007, 'cases': records}
    finally:
        observer.close()


def main():
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    with tempfile.TemporaryDirectory(prefix='squeal-extended-transactions-') as tmp:
        env.update(HOME=tmp, LC_ALL='C', TZ='UTC')
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', 0))
            port = listener.getsockname()[1]
        data = Path(tmp) / 'data'
        subprocess.run([str(BIN / 'initdb'), '-D', str(data), '--no-locale', '--encoding=UTF8', '--auth=trust', '--username=tester'], env=env, stdout=subprocess.DEVNULL, check=True, timeout=30)
        with (Path(tmp) / 'postgres.log').open('w') as log:
            process = subprocess.Popen([str(BIN / 'postgres'), '-D', str(data), '-h', '127.0.0.1', '-p', str(port), '-c', 'unix_socket_directories='], env=env, stdout=log, stderr=log)
            try:
                deadline = time.monotonic() + 10
                while True:
                    ready = subprocess.run([str(BIN / 'pg_isready'), '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres'], env=env, stdout=subprocess.DEVNULL, timeout=3)
                    if ready.returncode == 0:
                        break
                    if process.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError('reference startup failed')
                    time.sleep(.05)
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
