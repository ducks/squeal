"""Transaction boundaries, rollback, and lock behavior over real TCP sessions."""
import socket
import unittest
import wire_server as wire
from wire_server import packet, until_ready


class TransactionTest(unittest.TestCase):
    setUp = wire.WireTest.setUp
    tearDown = wire.WireTest.tearDown

    connect = wire.WireTest.connect
    startup = wire.WireTest.startup
    psql = wire.WireTest.psql

    def client(self):
        sock = self.connect()
        self.startup(sock)
        return sock

    def query(self, sock, sql, state=b'I', error=None):
        sock.sendall(packet(b'Q', sql.encode() + b'\0'))
        messages = until_ready(sock)
        self.assertEqual(messages[-1], (b'Z', state), (sql, messages))
        errors = [data for tag, data in messages if tag == b'E']
        if error:
            self.assertEqual(len(errors), 1, messages)
            self.assertIn(b'C' + error.encode() + b'\0', errors[0])
        else:
            self.assertEqual(errors, [], (sql, messages))
        return messages

    def rows(self, messages):
        return [data for tag, data in messages if tag == b'D']

    def blocked(self, sock):
        sock.settimeout(0.15)
        try:
            with self.assertRaises(socket.timeout):
                sock.recv(1, socket.MSG_PEEK)
        finally:
            sock.settimeout(5)

    def test_commit_and_rollback_catalog_changes(self):
        sock = self.client()
        self.query(sock, 'BEGIN', b'T')
        self.query(sock, 'CREATE TABLE tx_catalog (n int)', b'T')
        self.query(sock, 'INSERT INTO tx_catalog VALUES (10)', b'T')
        self.query(sock, 'COMMIT')
        original = self.rows(self.query(sock, 'SELECT * FROM tx_catalog'))
        self.assertEqual(len(original), 1)
        self.query(sock, 'BEGIN WORK', b'T')
        self.query(sock, 'DROP TABLE tx_catalog', b'T')
        self.query(sock, 'CREATE TABLE tx_vanish (n int)', b'T')
        self.query(sock, 'ROLLBACK WORK')
        self.assertEqual(self.rows(self.query(sock, 'SELECT * FROM tx_catalog')), original)
        self.query(sock, 'SELECT * FROM tx_vanish', error='42P01')

    def test_failed_transaction_commit_rolls_back(self):
        sock = self.client()
        self.query(sock, 'CREATE TABLE tx_failed (n int)')
        self.query(sock, 'INSERT INTO tx_failed VALUES (1)')
        original = self.rows(self.query(sock, 'SELECT * FROM tx_failed'))
        self.query(sock, 'START TRANSACTION', b'T')
        self.query(sock, 'INSERT INTO tx_failed VALUES (2)', b'T')
        self.query(sock, "INSERT INTO tx_failed VALUES (3), ('invalid')", b'E', '22P02')
        self.query(sock, 'SELECT * FROM tx_failed', b'E', '25P02')
        self.query(sock, 'BEGIN', b'E', '25P02')
        self.query(sock, '', b'E')
        result = self.query(sock, 'COMMIT')
        self.assertIn((b'C', b'ROLLBACK\0'), result)
        self.assertEqual(self.rows(self.query(sock, 'SELECT * FROM tx_failed')), original)

    def test_readers_wait_for_commit(self):
        owner, reader = self.client(), self.client()
        self.query(owner, 'CREATE TABLE tx_visible (n int)')
        self.query(owner, 'BEGIN', b'T')
        self.query(owner, 'INSERT INTO tx_visible VALUES (42)', b'T')
        expected = self.rows(self.query(owner, 'SELECT * FROM tx_visible', b'T'))
        reader.sendall(packet(b'Q', b'SELECT * FROM tx_visible\0'))
        self.blocked(reader)
        self.query(owner, 'COMMIT')
        self.assertEqual(self.rows(until_ready(reader)), expected)

    def test_disconnect_rolls_back_and_releases_waiter(self):
        owner, reader = self.client(), self.client()
        self.query(owner, 'CREATE TABLE tx_disconnect (n int)')
        self.query(owner, 'BEGIN', b'T')
        self.query(owner, 'INSERT INTO tx_disconnect VALUES (99)', b'T')
        reader.sendall(packet(b'Q', b'SELECT * FROM tx_disconnect\0'))
        self.blocked(reader)
        owner.close()
        self.assertEqual(self.rows(until_ready(reader)), [])
        self.query(reader, 'INSERT INTO tx_disconnect VALUES (7)')

    def test_failed_session_releases_lock_and_discards_ddl(self):
        owner, waiter = self.client(), self.client()
        self.query(owner, 'BEGIN', b'T')
        self.query(owner, 'CREATE TABLE tx_abandoned (n int)', b'T')
        self.query(owner, 'SELECT missing', b'E', '42703')
        waiter.sendall(packet(b'Q', b'BEGIN\0'))
        self.assertEqual(until_ready(waiter)[-1], (b'Z', b'T'))
        self.query(owner, 'SELECT 1', b'E', '25P02')
        owner.close()
        self.query(waiter, 'SELECT * FROM tx_abandoned', b'E', '42P01')
        self.query(waiter, 'ROLLBACK')

    def test_batch_leaves_explicit_block_open(self):
        sock = self.client()
        self.query(sock, 'BEGIN; SELECT 1', b'T')
        self.query(sock, 'ROLLBACK')

    def test_unsupported_transaction_forms_fail_explicitly(self):
        sock = self.client()
        for statement in ['BEGIN READ ONLY', 'COMMIT AND CHAIN']:
            self.query(sock, statement, error='0A000')
        for level in ['READ', 'REPEATABLE WRITE', 'BOGUS']:
            self.query(sock, 'BEGIN ISOLATION LEVEL ' + level, error='42601')
        self.query(sock, 'SAVEPOINT x', error='25P01')

    def test_transaction_isolation_blocks_concurrent_publication(self):
        owner, waiter = self.client(), self.client()
        self.query(owner, 'CREATE TABLE isolated(n int)')
        for level in ('READ COMMITTED', 'READ UNCOMMITTED', 'REPEATABLE READ', 'SERIALIZABLE'):
            self.query(owner, 'BEGIN ISOLATION LEVEL ' + level, b'T')
            self.query(owner, 'INSERT INTO isolated VALUES (1)', b'T')
            waiter.sendall(packet(b'Q', b'SELECT * FROM isolated\0'))
            self.blocked(waiter)
            self.query(owner, 'ROLLBACK')
            messages = until_ready(waiter)
            self.assertEqual(messages[-1], (b'Z', b'I'))
            self.assertFalse([body for tag, body in messages if tag in (b'E', b'D')])

    def test_savepoint_recovery(self):
        sock = self.client()
        self.query(sock, 'BEGIN', b'T')
        self.query(sock, 'CREATE TABLE nested (n int)', b'T')
        self.query(sock, 'INSERT INTO nested VALUES (1)', b'T')
        original = self.rows(self.query(sock, 'SELECT * FROM nested', b'T'))
        self.query(sock, 'SAVEPOINT x', b'T')
        self.query(sock, 'UPDATE nested SET n=2', b'T')
        self.query(sock, 'SAVEPOINT x', b'T')
        self.query(sock, 'DELETE FROM nested', b'T')
        self.query(sock, 'SELECT missing', b'E', '42703')
        self.query(sock, 'SELECT * FROM nested', b'E', '25P02')
        self.query(sock, 'ROLLBACK TO SAVEPOINT x', b'T')
        self.assertEqual(self.rows(self.query(sock, 'SELECT * FROM nested', b'T')),
                         self.rows(self.query(sock, 'SELECT 2', b'T')))
        self.query(sock, 'RELEASE SAVEPOINT x', b'T')
        self.query(sock, 'ROLLBACK TO absent', b'E', '3B001')
        self.query(sock, 'ROLLBACK TO x', b'T')
        self.query(sock, 'RELEASE x', b'T')
        self.query(sock, 'COMMIT')
        self.assertEqual(self.rows(self.query(sock, 'SELECT * FROM nested')), original)

    def test_warnings_and_invalid_encoding_state(self):
        sock = self.client()
        self.assertTrue(any(tag == b'N' for tag, _ in self.query(sock, 'COMMIT')))
        self.query(sock, 'BEGIN', b'T')
        self.assertTrue(any(tag == b'N' for tag, _ in self.query(sock, 'BEGIN', b'T')))
        sock.sendall(packet(b'Q', b'\xff\0'))
        self.assertEqual(until_ready(sock)[-1], (b'Z', b'E'))
        self.query(sock, 'END')
        self.query(sock, 'SELECT 1')


if __name__ == '__main__':
    unittest.main(verbosity=2)
