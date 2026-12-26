"""Ensure discovery diagnostics keep fixed identities and metadata differences visible."""
import struct
import unittest

from discourse_boot import type_differences


def row(oid, name, *metadata):
    fields = [str(oid), name, *metadata]
    data = bytearray(struct.pack('!H', len(fields)))
    for value in fields:
        if value is None:
            data.extend(struct.pack('!i', -1))
        else:
            raw = value.encode()
            data.extend(struct.pack('!i', len(raw)))
            data.extend(raw)
    return bytes(data)


class DiscoveryDiagnostics(unittest.TestCase):
    def test_only_leading_local_identity_can_vary(self):
        reference = [row(16384, 'a', '20000'), row(16383, 'b'), row(42, 'c'), row(17000, 'd', None)]
        actual = [row(17001, 'd', ''), row(42, 'c'), row(16384, 'b'), row(17002, 'a', '20001')]
        result = type_differences(reference, actual)
        self.assertEqual(result['matching_rows'], 1)
        self.assertEqual(result['mismatched_names'], ['a', 'b', 'd'])

    def test_same_names_in_multiple_namespaces_keep_multiplicity(self):
        reference = [row(18000, 'a'), row(18001, 'a'), row(18002, 'b')]
        actual = [row(20001, 'c'), row(20002, 'a')]
        result = type_differences(reference, actual)
        self.assertEqual(result['matching_rows'], 1)
        self.assertEqual(result['mismatched_names'], ['a'])
        self.assertEqual(result['unexpected_names'], ['c'])
        self.assertEqual(result['missing_sample'], ['b'])
