"""Validate classification and accounting independently of the score."""
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location('gaps', Path(__file__).resolve().parents[1] / 'scripts/regression-gaps.py')
gaps = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gaps)


class RegressionGaps(unittest.TestCase):
    report = dict(regression_completed=True, engine='squeal', engine_revision='abc', profile='test',
                  tests=[dict(name='one', raw_status='failed'),
                         dict(name='two.test', raw_status='failed'),
                         dict(name='three', raw_status='passed', qualified_pass=False)])
    lines = ['diff -U3 a b', '--- expected/one_1.out', '+++ results/one.out\tdate',
             '-ERROR:  expected', '+ERROR:  type "x" does not exist',
             '+ERROR:  type "y" does not exist', '+ERROR:  later',
             'diff -U3 c d', '+++ results/two.test.out\tdate', '+row']

    def test_count_files_once_and_keep_output_only_differences(self):
        result = gaps.summarize(self.report, self.lines)
        self.assertEqual(result['first_error_counts'], {'type "..." does not exist': 1})
        self.assertEqual(result['affected_files'], {'type "..." does not exist': 1, 'later': 1})
        self.assertEqual(result['files']['one']['added_error_lines'], 3)
        self.assertEqual(result['unqualified_matches'], ['three'])
        self.assertEqual(result['no_added_error'], ['two.test'])

    def test_reject_missing_duplicate_or_incomplete_input(self):
        for lines in [self.lines[:5], self.lines * 2]:
            with self.assertRaises(ValueError):
                gaps.summarize(self.report, lines)
        with self.assertRaises(ValueError):
            gaps.summarize(dict(self.report, regression_completed=False), self.lines)
