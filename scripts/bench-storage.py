#!/usr/bin/env python3
"""WAL-only write-amplification measurement, not a production benchmark."""
import argparse
import hashlib
import json
import math
import os
import statistics
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / 'tests'))
from storage import Server
from wire_server import message, packet, until_ready

CHECKPOINT_EVERY = 1_000_000
INSERTS = 128
LABEL = 'payload-' + 'x' * 24


def wal_end(path):
    with path.open('rb') as file:
        header = file.read(64)
    if header[:8] == b'SQWAL002':
        return int.from_bytes(header[56:64], 'big')
    if header[:8] != b'SQWAL001':
        raise AssertionError('unknown WAL format')
    return path.stat().st_size


def checked(messages):
    if any(tag == b'E' for tag, _ in messages):
        raise AssertionError(messages)


def query(server, sql):
    result = server.query(sql)
    if result.returncode:
        raise RuntimeError(result.stderr)
    return result.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/squeal')
    parser.add_argument('--seed-rows', type=int, default=0)
    args = parser.parse_args()
    if not 0 <= args.seed_rows <= 10000:
        parser.error('seed-rows must be between 0 and 10000')
    binary = args.binary.resolve(strict=True)
    output = ROOT / 'evidence/runs' / f'{time.time_ns()}-{os.getpid()}-storage-smoke.json'
    base = ROOT / '.cache/storage-bench'
    base.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=base) as tmp:
        directory = Path(tmp)
        data = directory / 'data'
        server = Server(data, directory, binary=binary, checkpoint=CHECKPOINT_EVERY)
        try:
            query(server, 'CREATE TABLE measurements (n int, label text)')
            if args.seed_rows:
                query(server, 'CREATE TABLE unchanged (n int, label text)')
                with server.client() as sock:
                    sock.sendall(packet(b'Q', b'COPY unchanged FROM STDIN\0'))
                    if message(sock)[0] != b'G':
                        raise AssertionError('COPY did not enter COPY IN mode')
                    payload = ''.join(f'{i}\t{LABEL}\n' for i in range(args.seed_rows)).encode()
                    for offset in range(0, len(payload), 65536):
                        sock.sendall(packet(b'd', payload[offset:offset + 65536]))
                    sock.sendall(packet(b'c'))
                    checked(until_ready(sock))
            wal = next(data.glob('db-*/wal'))
            checkpoint = wal.parent / 'checkpoint'
            if checkpoint.exists():
                raise AssertionError('unexpected checkpoint during WAL-only setup')
            starting_wal_size = wal_end(wal)
            latencies, record_sizes = [], []
            logical_bytes = 0
            started = time.perf_counter()
            with server.client() as sock:
                for number in range(INSERTS):
                    before = wal_end(wal)
                    sql = f"INSERT INTO measurements VALUES ({number}, '{LABEL}')"
                    begin = time.perf_counter()
                    sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                    checked(until_ready(sock))
                    latencies.append((time.perf_counter() - begin) * 1000)
                    after = wal_end(wal)
                    if checkpoint.exists() or after <= before:
                        raise AssertionError('WAL-only commit did not strictly grow WAL without checkpointing')
                    record_sizes.append(after - before)
                    logical_bytes += len(str(number)) + len(LABEL)
            elapsed = time.perf_counter() - started
            ending_wal_size = wal_end(wal)
            if sum(record_sizes) != ending_wal_size - starting_wal_size:
                raise AssertionError('per-commit WAL growth does not match total growth')
            server.kill()
            server = Server(data, directory, binary=binary, checkpoint=CHECKPOINT_EVERY)
            expected = ''.join(f'{n}|{LABEL}\n' for n in range(INSERTS))
            if query(server, 'SELECT n, label FROM measurements ORDER BY n') != expected:
                raise AssertionError('acknowledged inserted rows changed after SIGKILL')
            if args.seed_rows:
                expected_seed = ''.join(f'{n}|{LABEL}\n' for n in range(args.seed_rows))
                if query(server, 'SELECT n, label FROM unchanged ORDER BY n') != expected_seed:
                    raise AssertionError('unchanged seed rows changed after SIGKILL')
            if checkpoint.exists():
                raise AssertionError('unexpected checkpoint after WAL-only recovery')
            report = {
                'kind': 'single-client WAL-only storage smoke measurement',
                'recorded_utc': datetime.now(timezone.utc).isoformat(),
                'binary': str(binary), 'rows': INSERTS, 'seed_rows': args.seed_rows,
                'checkpoint_every': CHECKPOINT_EVERY,
                'filesystem': subprocess.check_output(['stat', '-f', '-c', '%T', str(data)], text=True).strip(),
                'source_checkout_revision': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
                'source_checkout_dirty': bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT, text=True)),
                'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
                'runner_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                'elapsed_seconds': elapsed,
                'median_commit_ms': statistics.median(latencies),
                'p95_commit_ms': sorted(latencies)[math.ceil(len(latencies) * .95) - 1],
                'commit_samples_ms': latencies,
                'insert_value_text_bytes': logical_bytes,
                'wal_start_bytes': starting_wal_size,
                'wal_end_bytes': ending_wal_size,
                'wal_allocated_file_bytes': wal.stat().st_size,
                'wal_record_bytes_written': sum(record_sizes),
                'wal_record_sizes': record_sizes,
                'checkpoint_bytes_written': 0,
                'logical_write_amplification': sum(record_sizes) / logical_bytes,
                'all_acknowledged_rows_survived_sigkill': True,
                'unchanged_seed_rows_survived_sigkill': True,
                'artifact': str(output.relative_to(ROOT)),
                'limits': [
                    'Local unpinned host, one client, tiny growing table. Not a general throughput or power-loss claim.',
                    'Counts logical record growth, not reserved capacity or physical device writes. Boundary updates and schema/seed initialization excluded.',
                    'Checkpoints intentionally disabled for this short workload; does not measure amortized checkpoint write cost.',
                    'The default binary is target/release/squeal; callers supplying --binary are responsible for build selection.',
                    'Source checkout metadata describes this runner workspace, not necessarily the supplied retained binary revision.',
                ],
            }
            output.parent.mkdir(parents=True, exist_ok=True)
            with output.open('x') as file:
                file.write(json.dumps(report, indent=2) + '\n')
            print(json.dumps(report, indent=2))
        finally:
            server.kill()


if __name__ == '__main__':
    main()
