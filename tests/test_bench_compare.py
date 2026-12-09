"""Pure benchmark reporting and result-validation sanity checks."""
import importlib.util
import struct
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location('bench_compare', Path(__file__).resolve().parents[1] / 'scripts/bench-compare.py')
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)


class BenchmarkHelpersTest(unittest.TestCase):
    def test_three_engine_orders_balance_every_position(self):
        engines = ['postgres', 'squeal', 'squeal_before']
        orders = [bench.engine_order(engines, number) for number in range(6)]
        self.assertEqual(len({tuple(order) for order in orders}), 6)
        for engine in engines:
            for position in range(3):
                self.assertEqual(sum(order[position] == engine for order in orders), 2)
        self.assertEqual(bench.engine_order(engines, 6), orders[0])
        self.assertEqual(engines, ['postgres', 'squeal', 'squeal_before'])
        self.assertEqual(bench.engine_order(engines[:2], 0), engines[:2])
        self.assertEqual(bench.engine_order(engines[:2], 1), list(reversed(engines[:2])))

    def test_percentiles_and_latency_throughput_are_explicit(self):
        result = bench.summary([4.0, 1.0, 3.0, 2.0])
        self.assertEqual((result['p50_ms'], result['p95_ms'], result['p99_ms']), (2.0, 4.0, 4.0))
        self.assertEqual(result['latency_sum_seconds'], .01)
        self.assertEqual(result['latency_derived_operations_per_second'], 400)
        self.assertEqual(result['samples_ms'], [4.0, 1.0, 3.0, 2.0])

    def test_small_and_full_workloads_have_bounded_correct_results(self):
        _, point = bench.read_case('point_scan', 24, 10)
        self.assertEqual(point, [[b'4', bench.LABEL.encode()]])
        _, filtered = bench.read_case('filtered_order', 2, 1000)
        self.assertEqual([int(row[0]) for row in filtered], list(range(2, 326, 17)))
        _, ordered = bench.read_case('ordered_limit', 0, 3)
        self.assertEqual([row[0] for row in ordered], [b'2', b'1', b'0'])
        self.assertEqual(len(bench.LABEL.encode()), 32)

    def test_decoder_preserves_null_and_rejects_truncation_and_errors(self):
        data = struct.pack('!Hi', 2, 1) + b'a' + struct.pack('!i', -1)
        self.assertEqual(bench.rows([(b'D', data)]), [[b'a', None]])
        with self.assertRaises(ValueError):
            bench.rows([(b'D', struct.pack('!Hi', 1, 5) + b'a')])
        with self.assertRaises(AssertionError):
            bench.rows([(b'E', b'C22003\0Mout of range\0\0')])


if __name__ == '__main__':
    unittest.main()
