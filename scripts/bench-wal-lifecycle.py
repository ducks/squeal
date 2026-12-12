#!/usr/bin/env python3
"""Measure fresh-store initialization, WAL growth, checkpoint reuse and recovery."""
import argparse
import hashlib
import importlib.util
import itertools
import json
import os
from pathlib import Path
import platform
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('bench_compare',ROOT/'scripts/bench-compare.py')
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline-binary',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args = parser.parse_args()
    if args.output.exists():
        parser.error('output already exists')
    binaries={'postgres':bench.PG/'postgres','squeal_before':args.baseline_binary.resolve(),
              'squeal':ROOT/'target/release/squeal'}
    env={k:v for k,v in os.environ.items() if not k.startswith(('PG','SQUEAL_TEST_'))}
    env.update(LC_ALL='C',TZ='UTC')
    label='x'*1024
    payload=''.join(f'{i}\t{label}\n' for i in range(2048)).encode()
    expected=[[str(i).encode(),label.encode()] for i in range(2048)]
    report={'binary_sha256':{e:hashlib.sha256(p.read_bytes()).hexdigest() for e,p in binaries.items()},
            'runner_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
            'platform':platform.platform(),'loadavg_start':os.getloadavg(),'rounds':[],
            'parameters':{'growth_rows':2048,'label_bytes':1024,'post_growth_commits':64,'checkpoint_every':16},
            'limits':['Shared host, one client. Initialization includes initdb for PostgreSQL.',
                'Lifecycle timing includes startup, schema/seed, growth COPY and 64 durable commits, including checkpoints; verification and recovery excluded and separately checked.',
                'SIGKILL is not power-loss qualification. This is a growth workload, not ordinary-commit timing.']}
    for number,order in enumerate(itertools.permutations(binaries)):
        result={'round':number+1,'order':order,'engines':{}}
        with tempfile.TemporaryDirectory(dir=ROOT/'.cache/comparison-bench') as directory:
            for engine in order:
                server=None
                start=time.perf_counter_ns()
                try:
                    server=bench.Server(engine,Path(directory),env,binary=binaries[engine])
                    server.start()
                    initialized=time.perf_counter_ns()
                    server.client.command('CREATE TABLE small (id int)')
                    server.client.command('INSERT INTO small VALUES (0)')
                    server.client.command('CREATE TABLE large (id int, label text)')
                    seeded=time.perf_counter_ns()
                    wal=next(server.data.glob('db-*/wal')) if engine!='postgres' else None
                    before=wal.stat().st_size if wal else None
                    growth_start=time.perf_counter_ns()
                    server.client.copy('large',payload)
                    grown=time.perf_counter_ns()
                    after=wal.stat().st_size if wal else None
                    samples=[server.client.command(f'INSERT INTO small VALUES ({i})') for i in range(1,65)]
                    finished=time.perf_counter_ns()
                    if engine=='squeal' and (wal.read_bytes()[:8]!=b'SQWAL002' or after<=before):
                        raise AssertionError('candidate did not exercise preallocated capacity growth')
                    item={'initialization_ms':(initialized-start)/1e6,'schema_seed_ms':(seeded-initialized)/1e6,
                        'growth_copy_ms':(grown-growth_start)/1e6,'post_growth_wall_ms':(finished-grown)/1e6,
                        'lifecycle_ms':(finished-start)/1e6,'commits':bench.summary(samples),
                        'wal_capacity_before':before,'wal_capacity_after_growth':after,
                        'wal_capacity_final':wal.stat().st_size if wal else None}
                    if engine=='postgres':
                        item['settings']={key:bench.rows(server.client.query('SHOW '+key)[0])[0][0].decode()
                            for key in ['fsync','synchronous_commit','full_page_writes','wal_sync_method']}
                    bench.verify(server.client,'SELECT id, label FROM large ORDER BY id',expected)
                    server.kill(); server.start()
                    bench.verify(server.client,'SELECT id, label FROM large ORDER BY id',expected)
                    bench.verify(server.client,'SELECT id FROM small ORDER BY id',[[str(i).encode()] for i in range(65)])
                    item['acknowledged_rows_recovered']=True
                    result['engines'][engine]=item
                finally:
                    if server is not None:
                        server.kill()
        report['rounds'].append(result)
    report['loadavg_finish']=os.getloadavg()
    args.output.parent.mkdir(parents=True,exist_ok=True)
    with args.output.open('x') as output:
        json.dump(report,output,indent=2); output.write('\n')
    print(args.output)


if __name__=='__main__':
    main()
