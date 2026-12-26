"""Real-process preallocated WAL bounds, crash, reuse and compatibility checks."""
import hashlib
import shutil
import struct
import unittest

import storage
from wire_server import message, packet, until_ready


class PreallocatedTest(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    ok = storage.StorageTest.ok
    copy = storage.StorageTest.copy
    file = storage.StorageTest.file
    catalog_records = storage.StorageTest.catalog_records
    latest_catalog = storage.StorageTest.latest_catalog
    record = storage.StorageTest.record
    rewrite_catalog_records = storage.StorageTest.rewrite_catalog_records
    fails_startup = storage.StorageTest.fails_startup

    def start(self, path, **kwargs):
        kwargs.setdefault('layout', 'preallocated')
        server = storage.Server(path, self.path, **kwargs)
        self.addCleanup(server.kill)
        return server

    test_acknowledged_commit_and_uncommitted_ddl_recovery = storage.StorageTest.test_acknowledged_commit_and_uncommitted_ddl_recovery
    test_copy_acknowledgement_and_incomplete_input_recovery = storage.StorageTest.test_copy_acknowledgement_and_incomplete_input_recovery
    test_extended_sync_commit_and_unsynchronized_crash_recovery = storage.StorageTest.test_extended_sync_commit_and_unsynchronized_crash_recovery
    test_crash_boundaries = storage.StorageTest.test_crash_boundaries
    test_injected_io_errors_never_acknowledge_and_poison_database = storage.StorageTest.test_injected_io_errors_never_acknowledge_and_poison_database
    test_storage_failure_blocks_other_databases_in_same_directory = storage.StorageTest.test_storage_failure_blocks_other_databases_in_same_directory
    test_sequence_default_allocation_crash_keeps_rows_private = storage.StorageTest.test_sequence_default_allocation_crash_keeps_rows_private
    test_view_definitions_and_reads_survive_recovery = storage.StorageTest.test_view_definitions_and_reads_survive_recovery
    test_primary_keys_survive_recovery = storage.StorageTest.test_primary_keys_survive_recovery
    test_ordered_index_publication_faults = storage.StorageTest.test_ordered_index_publication_faults
    test_brin_recovery = storage.StorageTest.test_brin_recovery
    test_brin_publication_faults = storage.StorageTest.test_brin_publication_faults
    test_gin_array_recovery = storage.StorageTest.test_gin_array_recovery
    test_gin_array_publication_faults = storage.StorageTest.test_gin_array_publication_faults
    test_lower_unique_index_recovery = storage.StorageTest.test_lower_unique_index_recovery
    test_md5_unique_index_recovery = storage.StorageTest.test_md5_unique_index_recovery
    test_md5_unique_index_corruption = storage.StorageTest.test_md5_unique_index_corruption
    test_partial_unique_index_recovery = storage.StorageTest.test_partial_unique_index_recovery
    test_partial_unique_index_publication_faults = storage.StorageTest.test_partial_unique_index_publication_faults
    test_partial_index_recovery = storage.StorageTest.test_partial_index_recovery
    test_partial_index_publication_faults = storage.StorageTest.test_partial_index_publication_faults
    test_include_recovery = storage.StorageTest.test_include_recovery
    test_include_publication_faults = storage.StorageTest.test_include_publication_faults
    test_btree_key_order_recovery = storage.StorageTest.test_btree_key_order_recovery
    test_btree_key_order_publication_faults = storage.StorageTest.test_btree_key_order_publication_faults
    test_ordered_index_recovery = storage.StorageTest.test_ordered_index_recovery
    test_unique_indexes_survive_recovery = storage.StorageTest.test_unique_indexes_survive_recovery
    check_key_publication = storage.StorageTest.check_key_publication
    test_unique_index_publication_faults = storage.StorageTest.test_unique_index_publication_faults
    test_primary_key_publication_faults = storage.StorageTest.test_primary_key_publication_faults
    test_view_transaction_publication_faults = storage.StorageTest.test_view_transaction_publication_faults

    def boundary(self, root):
        data = self.file(root, 'wal').read_bytes()
        self.assertEqual(data[:8], b'SQWAL002')
        self.assertEqual(hashlib.sha256(data[:64]).digest(), data[64:96])
        return struct.unpack('!QQQ', data[40:64])

    def rewrite_boundary(self, root, base, sequence, end):
        path = self.file(root, 'wal')
        data = bytearray(path.read_bytes())
        data[40:64] = struct.pack('!QQQ', base, sequence, end)
        data[64:96] = hashlib.sha256(data[:64]).digest()
        path.write_bytes(data)

    def rewrite_last_delta(self, root, mutate):
        base, sequence, end = self.boundary(root)
        _, last, actual, delta = storage.StorageTest.last_delta(self, root, offset=96, end=end)
        self.assertEqual(actual, sequence)
        mutate(delta['catalog'])
        record = self.record(b'SQDEL001', sequence, delta)
        path = self.file(root, 'wal')
        self.assertLessEqual(last + len(record), path.stat().st_size)
        with path.open('r+b') as wal:
            wal.seek(last)
            wal.write(record)
        self.rewrite_boundary(root, base, sequence, last + len(record))

    def test_reuse_ignores_stale_tail_and_recovers_repeated_resets(self):
        root = self.copy('reuse')
        capacity = self.file(root, 'wal').stat().st_size
        server = self.start(root, checkpoint=1)
        for value in range(2,8):
            self.ok(server, f"INSERT INTO ledger VALUES ({value}, 'reused')")
            base, sequence, end = self.boundary(root)
            self.assertEqual((base,end), (sequence,96))
            self.assertEqual(self.file(root,'wal').stat().st_size, capacity)
        server.kill()
        server = self.start(root, checkpoint=1000)
        self.ok(server, "INSERT INTO ledger VALUES (8, 'later')")
        server.kill()
        server = self.start(root)
        self.assertEqual(self.ok(server, 'SELECT n FROM ledger ORDER BY n'), ''.join(f'{i}\n' for i in range(1,9)))

    def test_boundary_and_declared_record_corruption_fail_closed(self):
        for offset in [8,40,48,56,64,100,160]:
            root = self.copy(f'corrupt-{offset}')
            path = self.file(root, 'wal')
            data = bytearray(path.read_bytes()); data[offset] ^= 1; path.write_bytes(data)
            self.fails_startup(root, 'recover database')
        base, sequence, end = self.boundary(self.seed)
        for name, values in [('before-header',(base,sequence,95)), ('beyond-file',(base,sequence,2**32)),
                             ('future-base',(sequence+1,sequence+1,96)), ('missing-record',(base,sequence+1,end)),
                             ('cut-record',(base,sequence,end-1))]:
            root = self.copy(name)
            self.rewrite_boundary(root,*values)
            self.fails_startup(root, 'recover database')

    def test_truncated_boundary_and_capacity_fail_closed(self):
        for length in [39,80,self.boundary(self.seed)[2]-1]:
            root = self.copy(f'truncated-{length}')
            with self.file(root,'wal').open('r+b') as file:
                file.truncate(length)
            self.fails_startup(root, 'recover database')

    def test_unpublished_tail_is_not_replayed_or_reused(self):
        for point in ['after_wal_header','after_wal_write','after_wal_boundary_write']:
            root = self.copy(point)
            server = self.start(root,binary=storage.FAULTS,fault=point)
            with server.client() as sock:
                sock.sendall(packet(b'Q',b"INSERT INTO ledger VALUES (2, 'unacknowledged')\0"))
                server.pause(); server.kill()
            restored = self.start(root)
            result = self.ok(restored, 'SELECT n FROM ledger ORDER BY n')
            self.assertEqual(result, '1\n2\n' if point == 'after_wal_boundary_write' else '1\n')
            self.ok(restored, "INSERT INTO ledger VALUES (3, 'replacement')")
            restored.kill()
            restored = self.start(root)
            self.assertEqual(self.ok(restored, 'SELECT n FROM ledger ORDER BY n'), result+'3\n')

    def large_insert(self, server, pause=False):
        with server.client() as sock:
            sock.sendall(packet(b'Q', b'COPY ledger FROM STDIN\0'))
            self.assertEqual(message(sock)[0], b'G')
            data = b'2\t' + b'x'*(2*1024*1024) + b'\n'
            for offset in range(0,len(data),65536):
                sock.sendall(packet(b'd',data[offset:offset+65536]))
            sock.sendall(packet(b'c'))
            if pause:
                server.pause(); server.kill()
                return None
            return until_ready(sock)

    def test_capacity_growth_acknowledgement_and_recovery(self):
        root=self.copy('growth')
        before=self.file(root,'wal').stat().st_size
        server=self.start(root,checkpoint=1000)
        result=self.large_insert(server)
        self.assertFalse(any(tag==b'E' for tag,_ in result),result)
        self.assertGreater(self.file(root,'wal').stat().st_size,before)
        server.kill()
        server=self.start(root)
        self.assertEqual(self.ok(server,'SELECT n FROM ledger ORDER BY n'),'1\n2\n')

    def test_capacity_crashes_preserve_old_end_and_allow_retry(self):
        for point in ['before_wal_capacity_write','during_wal_capacity_write','after_wal_capacity_write','after_wal_capacity_sync']:
            root=self.copy(point)
            server=self.start(root,binary=storage.FAULTS,fault=point,checkpoint=1000)
            self.large_insert(server,pause=True)
            server=self.start(root,checkpoint=1000)
            self.assertEqual(self.ok(server,'SELECT n FROM ledger'),'1\n')
            result=self.large_insert(server)
            self.assertFalse(any(tag==b'E' for tag,_ in result),result)
            server.kill()
            server=self.start(root)
            self.assertEqual(self.ok(server,'SELECT n FROM ledger ORDER BY n'),'1\n2\n')

    def test_capacity_failure_poisons_without_acknowledgement(self):
        root=self.copy('allocation-failure')
        server=self.start(root,binary=storage.FAULTS,fault='wal_allocation_failure',checkpoint=1000)
        result=self.large_insert(server)
        self.assertTrue(any(tag==b'E' for tag,_ in result),result)
        self.assertFalse(any(tag==b'C' for tag,_ in result),result)
        self.assertNotEqual(server.query('SELECT 1').returncode,0)
        server.kill()
        server=self.start(root)
        self.assertEqual(self.ok(server,'SELECT n FROM ledger'),'1\n')

    def test_partial_boundary_write_fails_closed(self):
        root=self.copy('boundary-io-error')
        server=self.start(root,binary=storage.FAULTS,fault='wal_boundary_failure')
        result=server.query("INSERT INTO ledger VALUES (2, 'uncertain')")
        self.assertNotEqual(result.returncode,0)
        self.assertIn('commit outcome uncertain',result.stderr)
        self.assertNotEqual(server.query('SELECT 1').returncode,0)
        server.kill()
        self.fails_startup(root,'WAL boundary checksum mismatch')

    def test_legacy_and_mixed_layouts_preserve_format_and_data(self):
        root=self.path/'legacy'
        server=self.start(root,layout='append',extra=('--database','other'))
        self.ok(server,'CREATE TABLE old_data (n int)')
        self.ok(server,'INSERT INTO old_data VALUES (7)')
        server.kill()
        server=self.start(root)
        self.assertEqual(self.ok(server,'SELECT n FROM old_data'),'7\n')
        self.ok(server,'INSERT INTO old_data VALUES (8)')
        server.kill()
        for wal in root.glob('db-*/wal'):
            self.assertEqual(wal.read_bytes()[:8],b'SQWAL001')
        other_id=hashlib.sha256(b'other').hexdigest()
        fresh=self.path/'fresh'
        server=self.start(fresh,extra=('--database','other'))
        server.kill()
        shutil.copyfile(fresh/f'db-{other_id}'/'wal',root/f'db-{other_id}'/'wal')
        server=self.start(root)
        self.assertEqual(self.ok(server,'SELECT n FROM old_data ORDER BY n'),'7\n8\n')
        self.ok(server,'CREATE TABLE new_data (n int)',database='other')
        server.kill()
        server=self.start(root)
        self.assertEqual(self.ok(server,'SELECT * FROM new_data',database='other'),'')


if __name__ == '__main__':
    unittest.main()
