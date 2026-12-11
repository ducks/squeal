#!/usr/bin/env python3
"""Bounded single-connection PostgreSQL/Squeal comparison with verified results."""
import argparse
import hashlib
import json
import math
import os
import platform
import signal
import socket
import struct
import subprocess
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PG = ROOT / '.cache/reference/install/bin'
SQUEAL = ROOT / 'target/release/squeal'
LABEL = 'payload-' + 'x' * 24


def packet(tag, body=b''):
    return tag + struct.pack('!I', len(body) + 4) + body


class Client:
    def __init__(self, port):
        self.sock = socket.create_connection(('127.0.0.1', port), timeout=2)
        self.sock.settimeout(60)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        body = struct.pack('!I', 196608) + b'user\0tester\0database\0postgres\0\0'
        try:
            self.sock.sendall(struct.pack('!I', len(body) + 4) + body)
            checked(self.receive())
        except BaseException:
            self.close()
            raise

    def close(self):
        self.sock.close()

    def exact(self, count):
        parts = bytearray()
        while len(parts) < count:
            part = self.sock.recv(count - len(parts))
            if not part:
                raise EOFError('database closed connection')
            parts.extend(part)
        return bytes(parts)

    def message(self):
        tag = self.exact(1)
        size = struct.unpack('!I', self.exact(4))[0]
        if not 4 <= size <= 1048576:
            raise ValueError(f'invalid frame size {size}')
        return tag, self.exact(size - 4)

    def receive(self, stop=b'Z'):
        frames = []
        while True:
            frame = self.message()
            frames.append(frame)
            if frame[0] == stop:
                return frames

    def query(self, sql):
        request = packet(b'Q', sql.encode() + b'\0')
        start = time.perf_counter_ns()
        self.sock.sendall(request)
        frames = self.receive()
        elapsed = time.perf_counter_ns() - start
        return frames, elapsed / 1e6

    def command(self, sql):
        frames, elapsed = self.query(sql)
        checked(frames)
        return elapsed

    def copy(self, table, data):
        self.sock.sendall(packet(b'Q', f'COPY {table} FROM STDIN'.encode() + b'\0'))
        while True:
            tag, body = self.message()
            checked([(tag, body)])
            if tag == b'G':
                break
            if tag == b'Z':
                raise AssertionError('COPY did not enter CopyIn mode')
        for offset in range(0, len(data), 65536):
            self.sock.sendall(packet(b'd', data[offset:offset + 65536]))
        self.sock.sendall(packet(b'c'))
        checked(self.receive())


def checked(frames):
    for tag, body in frames:
        if tag == b'E':
            raise AssertionError(body.replace(b'\0', b' ').decode(errors='replace'))


def rows(frames):
    checked(frames)
    result = []
    for tag, body in frames:
        if tag != b'D':
            continue
        count = struct.unpack_from('!H', body)[0]
        position, row = 2, []
        for _ in range(count):
            length = struct.unpack_from('!i', body, position)[0]
            position += 4
            if length == -1:
                row.append(None)
            else:
                if length < 0 or position + length > len(body):
                    raise ValueError('invalid data row')
                row.append(body[position:position + length])
                position += length
        if position != len(body):
            raise ValueError('trailing data row bytes')
        result.append(row)
    return result


def verify(client, sql, expected):
    frames, elapsed = client.query(sql)
    actual = rows(frames)
    if actual != expected:
        raise AssertionError(f'result mismatch for {sql}: expected {len(expected)} rows, got {actual[:3]!r}')
    return elapsed


def summary(samples):
    ordered = sorted(samples)
    return {'samples': len(samples), 'p50_ms': ordered[math.ceil(len(ordered) * .50) - 1],
            'p95_ms': ordered[math.ceil(len(ordered) * .95) - 1],
            'p99_ms': ordered[math.ceil(len(ordered) * .99) - 1],
            'latency_sum_seconds': sum(samples) / 1000,
            'latency_derived_operations_per_second': len(samples) * 1000 / sum(samples),
            'samples_ms': samples}


def free_port():
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        return sock.getsockname()[1]


class Server:
    def __init__(self, engine, base, env, binary=None):
        self.engine, self.base, self.env = engine, base, env
        self.binary = binary or (PG / 'postgres' if engine == 'postgres' else SQUEAL)
        self.data = base / engine
        self.log_path = base / f'{engine}.log'
        self.process = self.client = self.log = None
        self.port = free_port()
        if engine == 'postgres':
            subprocess.run([str(PG/'initdb'), '-D', str(self.data), '--no-locale',
                            '--encoding=UTF8', '--auth=trust', '--username=tester'],
                           env=env, check=True, stdout=subprocess.DEVNULL, timeout=120)

    def start(self):
        if self.engine == 'postgres':
            command = [str(self.binary), '-D', str(self.data), '-h', '127.0.0.1',
                       '-p', str(self.port), '-c', 'unix_socket_directories=',
                       '-c', 'fsync=on', '-c', 'synchronous_commit=on', '-c', 'full_page_writes=on']
        else:
            command = [str(self.binary), '--listen', f'127.0.0.1:{self.port}',
                       '--data-dir', str(self.data), '--checkpoint-every', '16']
        self.log = self.log_path.open('a')
        self.process = subprocess.Popen(command, env=self.env, stdout=self.log,
                                        stderr=self.log, start_new_session=True)
        deadline = time.monotonic() + 60
        while True:
            if self.process.poll() is not None:
                raise RuntimeError(self.log_path.read_text()[-8000:])
            try:
                self.client = Client(self.port)
                verify(self.client, 'SELECT 1', [[b'1']])
                if self.process.poll() is not None:
                    raise RuntimeError(self.log_path.read_text()[-8000:])
                return
            except (OSError, EOFError, AssertionError):
                if self.client is not None:
                    self.client.close()
                    self.client = None
                if time.monotonic() >= deadline:
                    raise TimeoutError(self.log_path.read_text()[-8000:])
                time.sleep(.05)

    def kill(self):
        if self.client is not None:
            self.client.close()
            self.client = None
        if self.process is not None:
            try:
                os.killpg(self.process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            self.process.wait(timeout=10)
            self.process = None
        if self.log is not None:
            self.log.close()
            self.log = None

    def memory(self):
        parents = {}
        for path in Path('/proc').glob('[0-9]*/status'):
            try:
                ppid = next(line.split()[1] for line in path.read_text().splitlines() if line.startswith('PPid:'))
                parents[int(path.parent.name)] = int(ppid)
            except (OSError, StopIteration):
                continue
        selected = {self.process.pid}
        while True:
            new = {pid for pid, parent in parents.items() if parent in selected} - selected
            if not new:
                break
            selected.update(new)
        rss = pss = 0
        missing = []
        for pid in sorted(selected):
            try:
                fields = {line.split(':', 1)[0]: line.split(':', 1)[1].strip()
                          for line in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines() if ':' in line}
                rss += int(fields['Rss'].split()[0])
                pss += int(fields['Pss'].split()[0])
            except (OSError, KeyError, ValueError):
                missing.append(pid)
        return {'rss_kib_sum': rss, 'pss_kib_sum': pss, 'process_count': len(selected),
                'missing_processes': missing, 'complete': not missing}


def read_case(kind, number, count):
    if kind == 'point_scan':
        ids = [number % count]
        sql = f'SELECT id, label FROM bench_reads WHERE id = {ids[0]}'
    elif kind == 'filtered_order':
        bucket = number % 17
        ids = [i for i in range(count) if i % 17 == bucket][:20]
        sql = f'SELECT id, label FROM bench_reads WHERE bucket = {bucket} ORDER BY id LIMIT 20'
    else:
        ids = list(range(count - 1, max(-1, count - 21), -1))
        sql = 'SELECT id, label FROM bench_reads ORDER BY id DESC LIMIT 20'
    return sql, [[str(i).encode(), LABEL.encode()] for i in ids]


def engine_order(servers, round_number):
    if len(servers) == 2:
        return servers[:] if round_number % 2 == 0 else list(reversed(servers))
    # Three rotations and their reversals cover all six permutations, with
    # each engine appearing twice in each position over a six-round cycle.
    rotation = (round_number // 2) % len(servers)
    ordered = servers[rotation:] + servers[:rotation]
    return ordered if round_number % 2 == 0 else list(reversed(ordered))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag, default in [('rows', 1000), ('rounds', 3), ('queries', 100),
                          ('write-transactions', 20), ('batch-size', 10)]:
        parser.add_argument('--' + flag, type=int, default=default)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--squeal-binary', type=Path, default=SQUEAL)
    parser.add_argument('--baseline-binary', type=Path,
                        help='also measure this Squeal binary in an isolated third server')
    args = parser.parse_args()
    squeal_binary = args.squeal_binary.resolve()
    binaries = {'postgres': PG / 'postgres', 'squeal': squeal_binary}
    if args.baseline_binary is not None:
        binaries['squeal_before'] = args.baseline_binary.resolve()
    if min(args.rows, args.rounds, args.queries, args.write_transactions, args.batch_size) < 1:
        parser.error('counts must be positive')
    if args.rows > 10000 or args.write_transactions * args.batch_size > 10000:
        parser.error('read rows and each write table must not exceed 10000 rows')
    output = args.output or ROOT / 'evidence/runs' / datetime.now(timezone.utc).strftime('%Y%m%d-%H%M%S-benchmark.json')
    if output.exists():
        parser.error(f'output already exists: {output}')
    base = ROOT / '.cache/comparison-bench'
    base.mkdir(parents=True, exist_ok=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith(('PG', 'SQUEAL_TEST_'))}
    env.update(LC_ALL='C', TZ='UTC', PGTZ='UTC')
    report = {'kind': 'single-connection durable PostgreSQL/Squeal comparison',
              'parameters': {k: v for k, v in vars(args).items() if k not in ('output', 'squeal_binary', 'baseline_binary')},
              'started_utc': datetime.now(timezone.utc).isoformat(), 'rounds': [], 'memory': {},
              'metadata': {'platform': platform.platform(), 'cpu': next((line.split(':', 1)[1].strip() for line in Path('/proc/cpuinfo').read_text().splitlines() if line.startswith('model name')), platform.machine()),
                           'loadavg_start': os.getloadavg(), 'logical_cpus': os.cpu_count(),
                           'filesystem': subprocess.check_output(['stat', '-f', '-c', '%T', str(base)], text=True).strip(),
                           'git_revision': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
                           'git_dirty': bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT)),
                           'runner_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                           'squeal_binary': str(squeal_binary),
                           'binary_paths': {name: str(path) for name, path in binaries.items()},
                           'binary_sha256': {name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in binaries.items()},
                           'postgres_version': subprocess.check_output([str(PG/'postgres'), '--version'], text=True).strip(),
                           'postgres_configure': subprocess.check_output([str(PG/'pg_config'), '--configure'], text=True).strip()},
              'limitations': ['Warm local unpinned host; no cold-cache, concurrency or production capacity claim.',
                              'All engines durable; PostgreSQL fsync/synchronous_commit/full_page_writes enabled. SIGKILL recovery is not power-loss testing.',
                              'Simple Query text protocol, one persistent TCP connection per engine, sequential requests, no indexes.',
                              'Point queries are sequential scans. Latency includes client framing/network response collection; validation follows each timed read.',
                              'Squeal checkpoints contain full catalogs; WAL encoding depends on the recorded binary revision (snapshot or delta). PostgreSQL uses its normal WAL machinery.',
                              'Memory samples are outside timed sections, not peaks. Summed RSS double-counts shared pages; PSS is also reported.',
                              'PostgreSQL process tree includes background workers and client backend; Squeal is one process. Autovacuum remains enabled.']}
    servers = []
    with tempfile.TemporaryDirectory(prefix='run-', dir=base) as temporary:
        try:
            for engine, binary in binaries.items():
                server = Server(engine, Path(temporary), env, binary=binary)
                servers.append(server)
                server.start()
                server.client.command('CREATE TABLE bench_reads (id int, bucket int, label text)')
                data = ''.join(f'{i}\t{i % 17}\t{LABEL}\n' for i in range(args.rows)).encode()
                server.client.copy('bench_reads', data)
                verify(server.client, 'SELECT id, bucket, label FROM bench_reads ORDER BY id',
                       [[str(i).encode(), str(i % 17).encode(), LABEL.encode()] for i in range(args.rows)])
                report['memory'][engine] = {'after_seed': server.memory()}
            settings = {}
            for setting in ['fsync', 'synchronous_commit', 'full_page_writes', 'shared_buffers',
                            'autovacuum', 'checkpoint_timeout', 'max_wal_size', 'jit']:
                settings[setting] = rows(servers[0].client.query('SHOW ' + setting)[0])[0][0].decode()
            for setting in ['fsync', 'synchronous_commit', 'full_page_writes']:
                if settings[setting] != 'on':
                    raise AssertionError(f'PostgreSQL durability setting {setting} is {settings[setting]!r}')
            report['settings'] = {'postgres': settings, 'squeal': {'mode': 'durable', 'build': 'release', 'checkpoint_every': 16}}
            if 'squeal_before' in binaries:
                report['settings']['squeal_before'] = dict(report['settings']['squeal'])
            for round_number in range(args.rounds):
                order = engine_order(servers, round_number)
                result = {'round': round_number + 1, 'engine_order': [s.engine for s in order], 'engines': {}}
                for server in order:
                    measurements = {}
                    for kind in ['point_scan', 'filtered_order', 'ordered_limit']:
                        for i in range(10):
                            verify(server.client, *read_case(kind, i, args.rows))
                        cases = [read_case(kind, i, args.rows) for i in range(args.queries)]
                        wall_start = time.perf_counter_ns()
                        samples = [verify(server.client, *case) for case in cases]
                        wall_seconds = (time.perf_counter_ns() - wall_start) / 1e9
                        measurements[kind] = summary(samples)
                        measurements[kind].update(wall_seconds_including_validation=wall_seconds,
                                                  wall_queries_per_second=args.queries / wall_seconds)
                    result['engines'][server.engine] = {'reads': measurements}
                    report['memory'][server.engine][f'after_read_round_{round_number + 1}'] = server.memory()
                for server in order:
                    if round_number:
                        server.client.command('DROP TABLE bench_writes')
                    server.client.command('CREATE TABLE bench_writes (id int, label text)')
                    commits, batches = [], []
                    write_start = time.perf_counter_ns()
                    for transaction in range(args.write_transactions):
                        started = time.perf_counter_ns()
                        server.client.command('BEGIN')
                        for item in range(args.batch_size):
                            number = transaction * args.batch_size + item
                            server.client.command(f"INSERT INTO bench_writes VALUES ({number}, '{LABEL}')")
                        commits.append(server.client.command('COMMIT'))
                        batches.append((time.perf_counter_ns() - started) / 1e6)
                    write_wall_seconds = (time.perf_counter_ns() - write_start) / 1e9
                    expected = [[str(i).encode(), LABEL.encode()] for i in range(args.write_transactions * args.batch_size)]
                    verify(server.client, 'SELECT id, label FROM bench_writes ORDER BY id', expected)
                    result['engines'][server.engine]['writes'] = {'commit': summary(commits), 'batch': summary(batches),
                        'wall_rows_per_second': len(expected) / write_wall_seconds,
                        'wall_seconds': write_wall_seconds,
                        'batch_latency_derived_rows_per_second': len(expected) * 1000 / sum(batches),
                        'verified_rows': len(expected)}
                    report['memory'][server.engine][f'after_write_round_{round_number + 1}'] = server.memory()
                report['rounds'].append(result)
            for server in servers:
                server.kill()
                server.start()
                verify(server.client, 'SELECT id, label FROM bench_writes ORDER BY id', expected)
                verify(server.client, 'SELECT id, label FROM bench_reads ORDER BY id',
                       [[str(i).encode(), LABEL.encode()] for i in range(args.rows)])
            report['all_final_acknowledged_rows_survived_sigkill'] = True
            report['finished_utc'] = datetime.now(timezone.utc).isoformat()
            report['metadata']['loadavg_finish'] = os.getloadavg()
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_text(json.dumps(report, indent=2) + '\n')
            print(str(output))
        finally:
            for server in servers:
                server.kill()


if __name__ == '__main__':
    main()
