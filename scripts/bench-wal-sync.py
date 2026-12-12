#!/usr/bin/env python3
"""Linux filesystem diagnostic, not an engine or power-loss qualification."""
import argparse
import ctypes
import itertools
import json
import os
from pathlib import Path
import platform
import statistics
import tempfile
import time


def write_all(fd, data):
    remaining = memoryview(data)
    while remaining:
        written = os.write(fd, remaining)
        if written == 0:
            raise OSError('zero-length write')
        remaining = remaining[written:]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--directory', type=Path, default=Path('.cache'))
    parser.add_argument('--writes', type=int, default=200)
    parser.add_argument('--bytes', type=int, default=1024)
    args = parser.parse_args()
    if not 1 <= args.writes <= 100000 or not 1 <= args.bytes <= 1048576 or args.writes * args.bytes > 128*1024*1024:
        parser.error('writes 1..100000, bytes 1..1048576, total <=128 MiB required')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    # Reserve the report name before performing any work.
    with args.output.open('x') as output:
        libc = ctypes.CDLL(None, use_errno=True)
        libc.fallocate.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_longlong, ctypes.c_longlong]
        cases = list(itertools.product(['append', 'allocated', 'initialized'], ['fsync', 'fdatasync']))
        report = {'platform': platform.platform(), 'directory': str(args.directory.resolve()),
                  'writes': args.writes, 'bytes_per_write': args.bytes, 'rounds': []}
        with tempfile.TemporaryDirectory(dir=args.directory) as temporary:
            for round_number in range(6):
                order = cases[round_number:] + cases[:round_number]
                samples = {}
                for layout, method in order:
                    path = Path(temporary)/f'{round_number}-{layout}-{method}'
                    fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_RDWR, 0o600)
                    try:
                        size = args.writes * args.bytes
                        started = time.perf_counter_ns()
                        if layout == 'allocated':
                            # KEEP_SIZE reserves extents without changing logical EOF.
                            if libc.fallocate(fd, 1, 0, size) != 0:
                                raise OSError(ctypes.get_errno(), 'fallocate KEEP_SIZE')
                        elif layout == 'initialized':
                            data = bytes(size)
                            write_all(fd, data)
                            os.lseek(fd, 0, os.SEEK_SET)
                        os.fsync(fd)
                        setup_ms = (time.perf_counter_ns()-started)/1e6
                        durations, syncs = [], []
                        expected = bytearray()
                        for index in range(args.writes):
                            block = bytes([index % 251 + 1])*args.bytes
                            start = time.perf_counter_ns()
                            write_all(fd, block)
                            before_sync = time.perf_counter_ns()
                            getattr(os, method)(fd)
                            end = time.perf_counter_ns()
                            durations.append((end-start)/1e6)
                            syncs.append((end-before_sync)/1e6)
                            expected.extend(block)
                        if os.fstat(fd).st_size != size or path.read_bytes() != expected:
                            raise AssertionError('written file size/content mismatch')
                        samples[f'{layout}/{method}'] = {'setup_ms': setup_ms,
                            'write_sync_ms': durations, 'sync_ms': syncs}
                    finally:
                        os.close(fd)
                report['rounds'].append({'order': [f'{a}/{b}' for a,b in order], 'samples': samples})
        report['summary'] = {}
        for layout, method in cases:
            name = f'{layout}/{method}'
            values = [v for r in report['rounds'] for v in r['samples'][name]['write_sync_ms']]
            report['summary'][name] = {'median_ms': statistics.median(values),
                'mean_ms': statistics.mean(values), 'samples': len(values)}
        report['limits'] = ['Shared host; setup cost excluded from per-write samples but recorded.',
            'Initialized files overwrite durable zero-filled space; not compatible with current Squeal EOF/replay format without redesign.',
            'KEEP_SIZE allocation does not avoid logical file growth. Content checks are not crash or power-loss tests.']
        json.dump(report, output, indent=2)
        output.write('\n')
        print(json.dumps(report['summary'], indent=2))


if __name__ == '__main__':
    main()
