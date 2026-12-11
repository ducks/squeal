#!/usr/bin/env python3
"""Sample real Squeal reads or durable writes with perf, retaining raw evidence."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('bench_compare', ROOT / 'scripts/bench-compare.py')
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/squeal')
    parser.add_argument('--perf', default='perf')
    parser.add_argument('--output-dir', type=Path, required=True)
    parser.add_argument('--queries', type=int, default=1000)
    parser.add_argument('--rows', type=int, default=10000)
    parser.add_argument('--workload', choices=['reads', 'writes'], default='reads')
    args = parser.parse_args()
    if not 1 <= args.rows <= 10000 or args.queries < 1:
        parser.error('rows must be 1..10000 and queries must be positive')
    if args.workload == 'writes' and args.queries > 1000:
        parser.error('write transactions must be <= 1000 (ten rows per transaction)')
    args.output_dir.mkdir(parents=True, exist_ok=False)
    bench.SQUEAL = args.binary.resolve()
    env = {k: v for k, v in os.environ.items() if not k.startswith(('PG', 'SQUEAL_TEST_'))}
    env.update(LC_ALL='C', TZ='UTC')
    base = ROOT / '.cache/comparison-bench'
    base.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=base) as temporary:
        server = bench.Server('squeal', Path(temporary), env)
        profiler = None
        try:
            server.start()
            server.client.command('CREATE TABLE bench_reads (id int, bucket int, label text)')
            server.client.copy('bench_reads', ''.join(f'{i}\t{i % 17}\t{bench.LABEL}\n' for i in range(args.rows)).encode())
            for kind in ['point_scan', 'filtered_order', 'ordered_limit']:
                for i in range(10):
                    bench.verify(server.client, *bench.read_case(kind, i, args.rows))
            if args.workload == 'writes':
                server.client.command('CREATE TABLE bench_writes (id int, label text)')
            data = args.output_dir / 'perf.data'
            command = [args.perf, 'record', '-e', 'cycles:u', '-F', '199', '--call-graph', 'dwarf,16384',
                       '-p', str(server.process.pid), '-o', str(data)]
            with (args.output_dir / 'record.log').open('w') as log:
                profiler = subprocess.Popen(command, stdout=log, stderr=log)
                time.sleep(.25)
                if profiler.poll() is not None:
                    raise RuntimeError((args.output_dir / 'record.log').read_text())
                start = time.monotonic()
                if args.workload == 'reads':
                    for kind in ['point_scan', 'filtered_order', 'ordered_limit']:
                        for i in range(args.queries):
                            bench.verify(server.client, *bench.read_case(kind, i, args.rows))
                else:
                    for transaction in range(args.queries):
                        server.client.command('BEGIN')
                        for item in range(10):
                            number = transaction * 10 + item
                            server.client.command(f"INSERT INTO bench_writes VALUES ({number}, '{bench.LABEL}')")
                        server.client.command('COMMIT')
                elapsed = time.monotonic() - start
                profiler.send_signal(signal.SIGINT)
                # perf may propagate the deliberate SIGINT used to finish its
                # attached recording, after flushing a successful capture.
                if profiler.wait(timeout=30) not in (0, -signal.SIGINT, 128 + signal.SIGINT):
                    raise RuntimeError((args.output_dir / 'record.log').read_text())
            if args.workload == 'writes':
                expected = [[str(i).encode(), bench.LABEL.encode()] for i in range(args.queries * 10)]
                bench.verify(server.client, 'SELECT id, label FROM bench_writes ORDER BY id', expected)
                server.kill()
                server.start()
                bench.verify(server.client, 'SELECT id, label FROM bench_writes ORDER BY id', expected)
            for mode in ['children', 'no-children']:
                with (args.output_dir / f'{mode}.txt').open('w') as out:
                    subprocess.run([args.perf, 'report', '-i', str(data), '--stdio', '--' + mode,
                                    '--percent-limit', '0.5'], stdout=out, check=True, timeout=60)
            (args.output_dir / 'metadata.json').write_text(json.dumps({
                'binary': str(bench.SQUEAL), 'binary_sha256': hashlib.sha256(bench.SQUEAL.read_bytes()).hexdigest(),
                'perf_version': subprocess.check_output([args.perf, '--version'], text=True).strip(),
                'command': command, 'rows': args.rows, 'queries_per_kind': args.queries,
                'workload': args.workload, 'write_recovery_verified': args.workload == 'writes',
                'profiled_elapsed_seconds': elapsed, 'results_verified': True,
                'note': 'Instrumented profile duration is not an uninstrumented latency benchmark.'
            }, indent=2) + '\n')
        finally:
            if profiler is not None and profiler.poll() is None:
                profiler.send_signal(signal.SIGINT)
                profiler.wait(timeout=30)
            server.kill()


if __name__ == '__main__':
    main()
