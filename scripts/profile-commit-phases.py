#!/usr/bin/env python3
"""Separate commit wall-time phases and checkpoint classes with real controls."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('bench_compare', ROOT/'scripts/bench-compare.py')
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)
PREFIX = 'SQUEAL_COMMIT_PROFILE '


def checkpoint_reset(wal):
    with wal.open('rb') as file:
        header = file.read(64)
    if header[:8] == b'SQWAL002':
        return int.from_bytes(header[56:64], 'big') == 96
    if header[:8] != b'SQWAL001':
        raise AssertionError('unknown WAL format')
    return wal.stat().st_size == 40


def summarize(samples):
    if not samples:
        return {'samples': 0}
    result = bench.summary(samples)
    result.pop('samples_ms')
    result['mean_ms'] = sum(samples)/len(samples)
    return result


def parse_traces(text, expected_flags):
    traces = [json.loads(line[len(PREFIX):]) for line in text.splitlines() if line.startswith(PREFIX)]
    if len(traces) != len(expected_flags):
        raise AssertionError(f'expected {len(expected_flags)} traces, got {len(traces)}')
    previous = None
    for trace, checkpoint in zip(traces, expected_flags, strict=True):
        if trace['checkpoint'] != checkpoint:
            raise AssertionError('trace checkpoint flag disagrees with WAL truncation')
        if previous is not None and trace['sequence'] != previous + 1:
            raise AssertionError('non-contiguous measured trace sequence')
        previous = trace['sequence']
        phases = dict(trace['phases_ns'])
        if len(phases) != len(trace['phases_ns']) or any(not isinstance(n, int) or n < 0 for n in phases.values()):
            raise AssertionError('invalid/duplicate phase timings')
        if sum(phases.values()) > trace['total_ns']:
            raise AssertionError('phase sum exceeds measured window')
        if ('checkpoint_encode' in phases) != checkpoint:
            raise AssertionError('checkpoint phases disagree with trace class')
    return traces


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output-dir', type=Path, required=True)
    parser.add_argument('--rows', type=int, default=10000)
    parser.add_argument('--rounds', type=int, default=6)
    parser.add_argument('--transactions', type=int, default=100)
    args = parser.parse_args()
    if not 1 <= args.rows <= 10000 or args.rounds < 1 or not 1 <= args.transactions <= 1000:
        parser.error('rows 1..10000, rounds >=1, transactions 1..1000 required')
    args.output_dir.mkdir(parents=True, exist_ok=False)
    binaries = {'postgres': bench.PG/'postgres', 'squeal': ROOT/'target/release/squeal',
                'squeal_profile': ROOT/'target/commit-profile/release/squeal'}
    env = {k:v for k,v in os.environ.items() if not k.startswith(('PG','SQUEAL_TEST_'))}
    env.update(LC_ALL='C', TZ='UTC')
    report = {'parameters': {'rows':args.rows, 'rounds':args.rounds, 'transactions':args.transactions, 'batch_rows':10},
              'metadata': {'platform':platform.platform(), 'loadavg_start':os.getloadavg(),
                'revision':subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),
                'dirty':bool(subprocess.check_output(['git','status','--porcelain'],cwd=ROOT)),
                'binary_sha256':{e:hashlib.sha256(p.read_bytes()).hexdigest() for e,p in binaries.items()},
                'runner_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest()},
              'rounds':[]}
    servers = []
    cache = ROOT/'.cache/comparison-bench'
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=cache) as temporary:
        try:
            for engine,binary in binaries.items():
                server = bench.Server(engine, Path(temporary), env, binary=binary)
                servers.append(server)
                server.start()
                server.client.command('CREATE TABLE bench_reads (id int, bucket int, label text)')
                server.client.copy('bench_reads', ''.join(f'{i}\t{i%17}\t{bench.LABEL}\n' for i in range(args.rows)).encode())
            report['settings'] = {key:bench.rows(servers[0].client.query('SHOW '+key)[0])[0][0].decode()
                                  for key in ['fsync','synchronous_commit','full_page_writes','wal_sync_method','checkpoint_timeout']}
            assert all(report['settings'][key] == 'on' for key in ['fsync','synchronous_commit','full_page_writes'])
            report['settings']['squeal_checkpoint_every'] = 16
            for round_number in range(args.rounds):
                order = bench.engine_order(servers, round_number)
                round_result = {'round':round_number+1, 'order':[s.engine for s in order], 'engines':{}}
                for server in order:
                    if round_number:
                        server.client.command('DROP TABLE bench_writes')
                    server.client.command('CREATE TABLE bench_writes (id int, label text)')
                    offset = server.log_path.stat().st_size
                    wal = next(server.data.glob('db-*/wal')) if server.engine != 'postgres' else None
                    samples = []
                    for transaction in range(args.transactions):
                        start = time.perf_counter_ns()
                        begin = server.client.command('BEGIN')
                        inserts = 0
                        for item in range(10):
                            inserts += server.client.command(f"INSERT INTO bench_writes VALUES ({transaction*10+item}, '{bench.LABEL}')")
                        commit = server.client.command('COMMIT')
                        batch = (time.perf_counter_ns()-start)/1e6
                        samples.append({'begin_ms':begin,'inserts_ms':inserts,'commit_ms':commit,'batch_ms':batch,
                                        'checkpoint':checkpoint_reset(wal) if wal else None})
                    with server.log_path.open() as log:
                        log.seek(offset)
                        emitted = log.read()
                    if server.engine == 'squeal_profile':
                        traces = parse_traces(emitted, [s['checkpoint'] for s in samples])
                        for sample,trace in zip(samples,traces,strict=True):
                            sample['trace'] = trace
                    elif PREFIX in emitted:
                        raise AssertionError('normal build emitted profile records')
                    expected = [[str(i).encode(),bench.LABEL.encode()] for i in range(args.transactions*10)]
                    bench.verify(server.client,'SELECT id, label FROM bench_writes ORDER BY id',expected)
                    round_result['engines'][server.engine] = samples
                if [s['checkpoint'] for s in round_result['engines']['squeal']] != [s['checkpoint'] for s in round_result['engines']['squeal_profile']]:
                    raise AssertionError('instrumented and normal checkpoint schedules differ')
                report['rounds'].append(round_result)
            for server in servers:
                server.kill()
                server.start()
                bench.verify(server.client,'SELECT id, label FROM bench_writes ORDER BY id',expected)
                bench.verify(server.client,'SELECT id, label FROM bench_reads ORDER BY id',
                             [[str(i).encode(),bench.LABEL.encode()] for i in range(args.rows)])
            report['acknowledged_rows_recovered'] = True
        finally:
            for server in servers:
                server.kill()
                (args.output_dir/f'{server.engine}.log').write_text(server.log_path.read_text())
    summaries = {}
    for engine in binaries:
        samples = [s for r in report['rounds'] for s in r['engines'][engine]]
        groups = {'all':samples}
        if engine != 'postgres':
            groups.update(ordinary=[s for s in samples if not s['checkpoint']], checkpoint=[s for s in samples if s['checkpoint']])
        summaries[engine] = {}
        for name,group in groups.items():
            summary = {key:summarize([s[key] for s in group]) for key in ['begin_ms','inserts_ms','commit_ms','batch_ms']}
            if engine == 'squeal_profile' and group:
                total = sum(s['trace']['total_ns'] for s in group)
                phase_names = sorted({p for s in group for p,_ in s['trace']['phases_ns']})
                summary['publish_window_ms'] = summarize([s['trace']['total_ns']/1e6 for s in group])
                summary['phases'] = {}
                for phase in phase_names:
                    values = [dict(s['trace']['phases_ns']).get(phase,0) for s in group]
                    summary['phases'][phase] = {**summarize([v/1e6 for v in values]), 'share_of_traced_wall_percent':100*sum(values)/total}
            summaries[engine][name] = summary
    report['summaries'] = summaries
    report['metadata']['loadavg_end'] = os.getloadavg()
    report['limitations'] = [
        'Instrumented publication window includes storage and catalog replacement; excludes transaction state merge before publish, protocol handling and response.',
        'JSON/log output follows the traced window but is included in client latency. Normal binary is a separate balanced overhead control.',
        'Phase durations are wall time, including scheduling delays, not pure CPU or device service time. Shares use summed durations, not summed medians.',
        'PostgreSQL COMMIT is a client-latency control; its internal phases and checkpoint events are not instrumented.',
        'One warm client on a shared unpinned host; SIGKILL recovery is not power-loss qualification. No optimization is implemented by this measurement.'
    ]
    (args.output_dir/'report.json').write_text(json.dumps(report,indent=2)+'\n')
    print(str(args.output_dir/'report.json'))


if __name__ == '__main__':
    main()
