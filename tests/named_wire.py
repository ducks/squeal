"""Named statement and portal lifetime checks against a real TCP server."""
import unittest

import extended_wire as wire
from wire_server import packet


def describe(kind, name):
    return packet(b'D', kind + name + b'\0')


def close(kind, name):
    return packet(b'C', kind + name + b'\0')


class NamedWireTest(unittest.TestCase):
    def test_left_join_snapshot_preserves_null_extension(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE outer_snapshot_left (id int)')
        self.query(sock, 'CREATE TABLE outer_snapshot_right (id bigint, flag bool, label text)')
        self.query(sock, 'INSERT INTO outer_snapshot_left VALUES (1), (2)')
        sql = ('SELECT a.id, b.id, b.flag, b.label FROM outer_snapshot_left AS a '
               'LEFT JOIN outer_snapshot_right AS b ON a.id = b.id AND b.id = $1 ORDER BY a.id')
        result = self.ready(sock, wire.parse(sql, name=b'outer_read')
                            + describe(b'S', b'outer_read')
                            + wire.bind([b'1'], statement=b'outer_read', portal=b'before')
                            + wire.parse("INSERT INTO outer_snapshot_right VALUES (1, true, 'new')")
                            + wire.bind() + wire.execute()
                            + wire.bind([b'1'], statement=b'outer_read', portal=b'after')
                            + wire.execute(portal=b'before') + wire.execute(portal=b'after'))
        self.no_error(result)
        self.assertIn((b't', b'\x00\x01\x00\x00\x00\x14'), result)
        metadata = next(data for tag, data in result if tag == b'T')
        self.assertEqual([column[3] for column in wire.columns(metadata)], [23, 20, 16, 25])
        self.assertEqual(self.rows(result), [
            [b'1', None, None, None], [b'2', None, None, None],
            [b'1', b'1', b't', b'new'], [b'2', None, None, None],
        ])

    def test_aggregate_snapshot_budget_and_error_cleanup(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE named_snapshot_budget (value text)')
        sql = 'INSERT INTO named_snapshot_budget VALUES ' + ', '.join(['($1)'] * 20)
        self.no_error(self.ready(sock, wire.parse(sql) + wire.bind([b'x' * 900_000]) + wire.execute()))
        self.no_error(self.ready(sock, wire.parse('SELECT value FROM named_snapshot_budget', name=b'large_snapshot')))
        frames = b''.join(wire.bind(statement=b'large_snapshot', portal=f'snap{i}'.encode()) for i in range(4))
        result = self.ready(sock, frames)
        self.error(result, '54000')
        self.assertEqual(sum(tag == b'2' for tag, _ in result), 3)
        self.no_error(self.ready(sock, wire.bind(statement=b'large_snapshot', portal=b'fresh') + close(b'P', b'fresh')))
        self.query(sock, 'DROP TABLE named_snapshot_budget')

    setUpClass = classmethod(wire.ExtendedWireTest.setUpClass.__func__)
    tearDownClass = classmethod(wire.ExtendedWireTest.tearDownClass.__func__)
    connect = wire.ExtendedWireTest.connect
    ready = wire.ExtendedWireTest.ready
    no_error = wire.ExtendedWireTest.no_error
    error = wire.ExtendedWireTest.error
    query = wire.ExtendedWireTest.query
    flushed = wire.ExtendedWireTest.flushed

    def rows(self, result):
        self.no_error(result)
        return [wire.row_values(data) for tag, data in result if tag == b'D']

    def test_named_statements_survive_sync_and_simple_query(self):
        sock = self.connect()
        self.no_error(self.ready(sock, wire.parse('SELECT $1::int', name=b'number')
                                 + wire.parse('SELECT $1::text', name=b'label')))
        self.assertEqual(self.query(sock, 'SELECT 99'), [[b'99']])
        for name, value in [(b'number', b'42'), (b'label', '東京'.encode()), (b'number', b'7')]:
            result = self.ready(sock, wire.bind([value], statement=name, portal=b'one')
                                + describe(b'P', b'one') + wire.execute(portal=b'one'))
            self.assertEqual(self.rows(result), [[value]])
        self.assertEqual(self.rows(self.ready(sock, wire.parse('SELECT 5') + wire.bind()
                                              + wire.execute())), [[b'5']])
        self.assertEqual(self.rows(self.ready(sock, wire.bind([b'8'], statement=b'number')
                                              + wire.execute())), [[b'8']])

    def test_duplicate_statement_keeps_original_definition(self):
        sock = self.connect()
        self.no_error(self.ready(sock, wire.parse('SELECT 1', name=b'kept')))
        self.error(self.ready(sock, wire.parse('SELECT 2', name=b'kept')), '42P05')
        self.assertEqual(self.rows(self.ready(sock, wire.bind(statement=b'kept')
                                              + wire.execute())), [[b'1']])
        self.no_error(self.ready(sock, close(b'S', b'kept')))
        self.no_error(self.ready(sock, wire.parse('SELECT 2', name=b'kept')))
        self.assertEqual(self.rows(self.ready(sock, wire.bind(statement=b'kept')
                                              + wire.execute())), [[b'2']])

    def test_bound_portals_keep_independent_values_and_closed_statement(self):
        sock = self.connect()
        frames = (wire.parse('SELECT $1::int', name=b'shared')
                  + wire.bind([b'11'], statement=b'shared', portal=b'first')
                  + wire.bind([b'22'], statement=b'shared', portal=b'second')
                  + close(b'S', b'shared')
                  + wire.execute(portal=b'second') + wire.execute(portal=b'first'))
        self.assertEqual(self.rows(self.ready(sock, frames)), [[b'22'], [b'11']])
        self.error(self.ready(sock, wire.bind([b'1'], statement=b'shared')), '26000')

    def test_duplicate_portal_aborts_cycle_and_releases_names(self):
        sock = self.connect()
        frames = (wire.parse('SELECT $1::int', name=b'value')
                  + wire.bind([b'1'], statement=b'value', portal=b'duplicate')
                  + wire.bind([b'2'], statement=b'value', portal=b'duplicate'))
        self.error(self.ready(sock, frames), '42P03')
        self.error(self.ready(sock, describe(b'P', b'duplicate')), '34000')
        self.assertEqual(self.rows(self.ready(sock, wire.bind([b'3'], statement=b'value', portal=b'duplicate')
                                              + wire.execute(portal=b'duplicate'))), [[b'3']])

    def test_close_portal_allows_rebind_without_closing_statement(self):
        sock = self.connect()
        frames = (wire.parse('SELECT $1::int', name=b'value')
                  + wire.bind([b'1'], statement=b'value', portal=b'reuse')
                  + close(b'P', b'reuse')
                  + wire.bind([b'2'], statement=b'value', portal=b'reuse')
                  + wire.execute(portal=b'reuse'))
        self.assertEqual(self.rows(self.ready(sock, frames)), [[b'2']])
        self.error(self.ready(sock, wire.execute(portal=b'reuse')), '34000')
        self.no_error(self.ready(sock, close(b'P', b'absent') + close(b'S', b'absent')))
        self.assertEqual(self.rows(self.ready(sock, wire.bind([b'3'], statement=b'value')
                                              + wire.execute())), [[b'3']])

    def test_explicit_sync_keeps_portals_but_abort_clears_all(self):
        sock = self.connect()
        self.no_error(self.ready(sock, wire.parse('BEGIN') + wire.bind() + wire.execute(), b'T'))
        self.no_error(self.ready(sock, wire.parse('SELECT $1::int', name=b'value')
                                 + wire.bind([b'1'], statement=b'value', portal=b'first')
                                 + wire.bind([b'2'], statement=b'value', portal=b'second'), b'T'))
        self.assertEqual(self.rows(self.ready(sock, wire.execute(portal=b'first'), b'T')), [[b'1']])
        self.error(self.ready(sock, wire.parse('SELECT missing'), b'E'), '42703')
        self.no_error(self.ready(sock, wire.parse('ROLLBACK') + wire.bind() + wire.execute()))
        for name in [b'first', b'second']:
            self.error(self.ready(sock, wire.execute(portal=name)), '34000')
        self.assertEqual(self.rows(self.ready(sock, wire.bind([b'4'], statement=b'value', portal=b'first')
                                              + wire.execute(portal=b'first'))), [[b'4']])

    def test_commit_clears_all_portals_but_keeps_named_statements(self):
        sock = self.connect()
        self.no_error(self.ready(sock, wire.parse('BEGIN') + wire.bind() + wire.execute(), b'T'))
        self.no_error(self.ready(sock, wire.parse('SELECT 1', name=b'kept')
                                 + wire.bind(statement=b'kept', portal=b'pending'), b'T'))
        self.no_error(self.ready(sock, wire.parse('COMMIT') + wire.bind() + wire.execute()))
        self.error(self.ready(sock, wire.execute(portal=b'pending')), '34000')
        self.assertEqual(self.rows(self.ready(sock, wire.bind(statement=b'kept') + wire.execute())), [[b'1']])

    def test_statement_count_limit_and_close_reclaims_capacity(self):
        sock = self.connect()
        frames = b''.join(wire.parse('SELECT 1', name=f's{i}'.encode()) for i in range(64))
        self.no_error(self.ready(sock, frames))
        self.error(self.ready(sock, wire.parse('SELECT 2', name=b'overflow')), '54000')
        # The unnamed slot counts too; replacing it must not bypass the total cap.
        self.error(self.ready(sock, wire.parse('SELECT 2')), '54000')
        self.no_error(self.ready(sock, close(b'S', b's0') + wire.parse('SELECT 2', name=b'overflow')))
        self.assertEqual(self.rows(self.ready(sock, wire.bind(statement=b'overflow')
                                              + wire.execute())), [[b'2']])

    def test_portal_count_limit_and_error_reclaims_capacity(self):
        sock = self.connect()
        self.no_error(self.ready(sock, wire.parse('SELECT 1', name=b's')))
        frames = b''.join(wire.bind(statement=b's', portal=f'p{i}'.encode()) for i in range(64))
        result = self.ready(sock, frames + wire.bind(statement=b's', portal=b'overflow'))
        self.assertEqual(sum(tag == b'2' for tag, _ in result), 64)
        self.error(result, '54000')
        self.assertEqual(self.rows(self.ready(sock, wire.bind(statement=b's', portal=b'overflow')
                                              + wire.execute(portal=b'overflow'))), [[b'1']])

    def test_bound_values_have_an_aggregate_retention_limit(self):
        sock = self.connect()
        self.no_error(self.ready(sock, wire.parse('SELECT $1::text', name=b's')))
        value = b'x' * (900 * 1024)
        frames = b''.join(wire.bind([value], statement=b's', portal=f'p{i}'.encode()) for i in range(10))
        result = self.ready(sock, frames)
        self.assertEqual(sum(tag == b'2' for tag, _ in result), 9)
        self.error(result, '54000')
        self.assertEqual(self.rows(self.ready(sock, wire.bind([b'recovered'], statement=b's')
                                              + wire.execute())), [[b'recovered']])

    def test_closed_statements_pinned_by_portals_still_count_sql_bytes(self):
        sock = self.connect()
        query = 'SELECT 1' + ' ' * (700 * 1024)
        frames = b''
        for i in range(5):
            name = f's{i}'.encode()
            frames += (wire.parse(query, name=name)
                       + wire.bind(statement=name, portal=f'p{i}'.encode())
                       + close(b'S', name))
        result = self.ready(sock, frames + wire.parse(query, name=b'overflow'))
        self.assertEqual(sum(tag == b'1' for tag, _ in result), 5)
        self.error(result, '54000')
        # Aborting the cycle releases portal references and their SQL charges.
        self.assertEqual(self.rows(self.ready(sock, wire.parse(query, name=b'overflow')
                                              + wire.bind(statement=b'overflow') + wire.execute())), [[b'1']])

    def test_failed_explicit_block_retains_only_portal_descriptions_until_rollback(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE named_failed (n int)')
        self.no_error(self.ready(sock, wire.parse('BEGIN') + wire.bind() + wire.execute(), b'T'))
        self.no_error(self.ready(sock, wire.parse('SELECT 1', name=b'select')
                                 + wire.parse('INSERT INTO named_failed VALUES (1)', name=b'insert')
                                 + wire.bind(statement=b'select', portal=b'rows')
                                 + wire.bind(statement=b'insert', portal=b'no_rows'), b'T'))
        self.error(self.ready(sock, wire.parse('SELECT missing', name=b'bad'), b'E'), '42703')
        self.error(self.ready(sock, describe(b'P', b'rows'), b'E'), '25P02')
        self.assertEqual(self.ready(sock, describe(b'P', b'no_rows'), b'E'),
                         [(b'n', b''), (b'Z', b'E')])
        self.error(self.ready(sock, describe(b'P', b'missing'), b'E'), '34000')
        self.error(self.ready(sock, wire.bind(statement=b'select', portal=b'rows'), b'E'), '25P02')
        self.no_error(self.ready(sock, close(b'P', b'rows'), b'E'))
        self.error(self.ready(sock, describe(b'P', b'rows'), b'E'), '34000')
        self.no_error(self.ready(sock, wire.parse('ROLLBACK') + wire.bind() + wire.execute()))
        self.error(self.ready(sock, describe(b'P', b'no_rows')), '34000')
        self.assertEqual(self.query(sock, 'SELECT n FROM named_failed'), [])
        self.assertEqual(self.rows(self.ready(sock, wire.bind(statement=b'select', portal=b'rows')
                                              + wire.execute(portal=b'rows'))), [[b'1']])

    def test_named_statement_revalidates_after_drop_and_recreate(self):
        sock = self.connect()
        observer = self.connect()
        self.query(sock, 'CREATE TABLE named_schema (n int)')
        self.query(sock, 'INSERT INTO named_schema VALUES (1)')
        self.no_error(self.ready(sock, wire.parse('SELECT n FROM named_schema', name=b'query')))
        self.query(observer, 'DROP TABLE named_schema')
        self.error(self.ready(sock, describe(b'S', b'query')), '42P01')
        self.error(self.ready(sock, wire.bind(statement=b'query', portal=b'read')), '42P01')
        self.query(observer, 'CREATE TABLE named_schema (n bigint)')
        self.error(self.ready(sock, describe(b'S', b'query')), '0A000')
        self.error(self.ready(sock, wire.bind(statement=b'query', portal=b'read')), '0A000')
        self.query(observer, 'DROP TABLE named_schema')
        self.query(observer, 'CREATE TABLE named_schema (n int)')
        self.query(observer, 'INSERT INTO named_schema VALUES (2)')
        self.assertEqual(self.rows(self.ready(sock, wire.bind(statement=b'query', portal=b'read')
                                              + wire.execute(portal=b'read'))), [[b'2']])

    def test_select_portal_snapshot_is_taken_at_bind_before_first_execute(self):
        for explicit in [False, True]:
            with self.subTest(explicit=explicit):
                sock = self.connect()
                table = f'named_snapshot_{int(explicit)}'
                self.query(sock, f'CREATE TABLE {table} (n int)')
                self.query(sock, f'INSERT INTO {table} VALUES (1), (2)')
                if explicit:
                    self.no_error(self.ready(sock, wire.parse('BEGIN') + wire.bind()
                                             + wire.execute(), b'T'))
                frames = (wire.parse(f'SELECT n FROM {table} ORDER BY n', name=b'select')
                          + wire.bind(statement=b'select', portal=b'before_insert'))
                if explicit:
                    self.no_error(self.ready(sock, frames, b'T'))
                    self.query(sock, f'INSERT INTO {table} VALUES (3)')
                    result = self.ready(sock, wire.execute(portal=b'before_insert'), b'T')
                else:
                    result = self.ready(sock, frames
                                        + wire.parse(f'INSERT INTO {table} VALUES (3)', name=b'insert')
                                        + wire.bind(statement=b'insert', portal=b'writer')
                                        + wire.execute(portal=b'writer')
                                        + wire.execute(portal=b'before_insert'))
                self.assertEqual(self.rows(result), [[b'1'], [b'2']])
                if explicit:
                    self.no_error(self.ready(sock, wire.parse('COMMIT') + wire.bind()
                                             + wire.execute()))
                result = self.ready(sock, wire.bind(statement=b'select', portal=b'after_insert')
                                    + wire.execute(portal=b'after_insert'))
                self.assertEqual(self.rows(result), [[b'1'], [b'2'], [b'3']])

    def test_bound_select_portal_blocks_drop_until_close(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE named_drop_bound (n int)')
        result = self.ready(sock, wire.parse('SELECT n FROM named_drop_bound', name=b'read')
                            + wire.bind(statement=b'read', portal=b'holding')
                            + wire.parse('DROP TABLE public.named_drop_bound', name=b'drop')
                            + wire.bind(statement=b'drop', portal=b'ddl')
                            + wire.execute(portal=b'ddl'))
        self.error(result, '55006')
        self.assertEqual(self.query(sock, 'SELECT n FROM named_drop_bound'), [])
        result = self.ready(sock, wire.bind(statement=b'read', portal=b'holding')
                            + close(b'P', b'holding')
                            + wire.bind(statement=b'drop', portal=b'ddl')
                            + wire.execute(portal=b'ddl'))
        self.no_error(result)
        self.assertIn((b'C', b'DROP TABLE\0'), result)
        self.error(self.ready(sock, wire.bind(statement=b'read')), '42P01')

    def test_completed_select_portal_still_blocks_simple_query_drop(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE named_drop_completed (n int)')
        self.query(sock, 'INSERT INTO named_drop_completed VALUES (1)')
        self.no_error(self.ready(sock, wire.parse('BEGIN') + wire.bind() + wire.execute(), b'T'))
        result = self.ready(sock, wire.parse('SELECT n FROM public.named_drop_completed', name=b'read')
                            + wire.bind(statement=b'read', portal=b'holding')
                            + wire.execute(portal=b'holding'), b'T')
        self.assertEqual(self.rows(result), [[b'1']])
        sock.sendall(packet(b'Q', b'DROP TABLE named_drop_completed\0'))
        result = wire.until_ready(sock)
        self.error(result, '55006')
        self.assertEqual(result[-1], (b'Z', b'E'))
        self.no_error(self.ready(sock, wire.parse('ROLLBACK') + wire.bind() + wire.execute()))
        self.no_error(self.ready(sock, wire.parse('BEGIN') + wire.bind() + wire.execute(), b'T'))
        self.no_error(self.ready(sock, wire.bind(statement=b'read', portal=b'holding')
                                 + wire.execute(portal=b'holding')
                                 + close(b'P', b'holding'), b'T'))
        self.query(sock, 'DROP TABLE named_drop_completed')
        self.no_error(self.ready(sock, wire.parse('COMMIT') + wire.bind() + wire.execute()))
        self.error(self.ready(sock, wire.bind(statement=b'read')), '42P01')


if __name__ == '__main__':
    unittest.main()
