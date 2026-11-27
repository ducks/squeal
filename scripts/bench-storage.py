#!/usr/bin/env python3
"""Small reproducible write-amplification measurement, not a production benchmark."""
import hashlib
import json
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / 'tests'))
from storage import Server
from wire_server import packet, until_ready

base = ROOT / '.cache/storage-bench'
base.mkdir(parents=True, exist_ok=True)
binary = ROOT / 'target/release/squeal'
with tempfile.TemporaryDirectory(dir=base) as tmp:
    directory = Path(tmp)
    data = directory / 'data'
    server = Server(data, directory, binary=binary)
    try:
        result = server.query('CREATE TABLE measurements (n int, label text)')
        if result.returncode:
            raise RuntimeError(result.stderr)
        wal = next(data.glob('db-*/wal'))
        checkpoint = wal.parent / 'checkpoint'
        latencies = []
        wal_bytes = checkpoint_bytes = logical_bytes = 0
        label = 'payload-' + 'x' * 24
        started = time.perf_counter()
        with server.client() as sock:
            for number in range(128):
                before = wal.stat().st_size
                query = f"INSERT INTO measurements VALUES ({number}, '{label}')"
                begin = time.perf_counter()
                sock.sendall(packet(b'Q', query.encode() + b'\0'))
                messages = until_ready(sock)
                if any(tag == b'E' for tag, _ in messages):
                    raise AssertionError(messages)
                latencies.append((time.perf_counter() - begin) * 1000)
                after = wal.stat().st_size
                if after == 40:
                    size = checkpoint.stat().st_size
                    checkpoint_bytes += size
                    wal_bytes += size - 40
                else:
                    wal_bytes += after - before
                logical_bytes += len(str(number)) + len(label)
        elapsed = time.perf_counter() - started
        server.kill()
        server = Server(data, directory, binary=binary)
        result = server.query('SELECT n FROM measurements ORDER BY n')
        assert result.returncode == 0 and result.stdout.splitlines() == [str(n) for n in range(128)]
        report = {
            'kind': 'single-client storage smoke measurement',
            'build': 'release', 'rows': 128, 'checkpoint_every': 16,
            'filesystem': subprocess.check_output(['stat', '-f', '-c', '%T', str(data)], text=True).strip(),
            'engine_revision': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
            'dirty': bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT, text=True)),
            'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
            'elapsed_seconds': elapsed,
            'median_commit_ms': statistics.median(latencies),
            'p95_commit_ms': sorted(latencies)[int(len(latencies) * .95)],
            'insert_value_text_bytes': logical_bytes,
            'wal_record_bytes_written': wal_bytes,
            'checkpoint_bytes_written': checkpoint_bytes,
            'logical_write_amplification': (wal_bytes + checkpoint_bytes) / logical_bytes,
            'all_acknowledged_rows_survived_sigkill': True,
            'limits': 'Local unpinned host, one client, tiny growing table. Counts format bytes, not physical filesystem/device writes. Excludes schema initialization. Not a general throughput or power-loss claim.',
        }
        print(json.dumps(report, indent=2))
        output = ROOT / 'evidence/milestones/004-storage-smoke.json'
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(json.dumps(report, indent=2) + '\n')
    finally:
        server.kill()
