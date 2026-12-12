import importlib.util
import json
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location('commit_phases', Path(__file__).resolve().parents[1]/'scripts/profile-commit-phases.py')
phases = importlib.util.module_from_spec(spec)
spec.loader.exec_module(phases)


class CommitPhaseChecks(unittest.TestCase):
    def record(self, sequence=1, checkpoint=False, durations=None):
        return phases.PREFIX + json.dumps({'sequence':sequence, 'checkpoint':checkpoint,
            'total_ns':100, 'phases_ns':durations or [['wal_write',20],['wal_sync',70]]}) + '\n'

    def test_exact_count_sequence_and_checkpoint_class(self):
        text = self.record() + self.record(2, True, [['wal_sync',40],['checkpoint_encode',50]])
        self.assertEqual(len(phases.parse_traces(text,[False,True])),2)
        for invalid, flags in [(text,[False]),(text,[False,False]),
                               (self.record()+self.record(3),[False,False]),
                               (self.record(checkpoint=True),[True])]:
            with self.assertRaises(AssertionError):
                phases.parse_traces(invalid, flags)

    def test_phase_sums_and_unique_names_are_enforced(self):
        for values in [[['wal_sync',101]], [['wal_sync',-1]], [['wal_sync',20],['wal_sync',30]]]:
            with self.assertRaises(AssertionError):
                phases.parse_traces(self.record(durations=values),[False])

    def test_summary_keeps_mean_and_percentile_distinct(self):
        summary = phases.summarize([1,1,1,9])
        self.assertEqual(summary['mean_ms'],3)
        self.assertEqual(summary['p50_ms'],1)
        self.assertNotIn('samples_ms',summary)
