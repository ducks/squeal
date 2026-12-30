"""Session settings and transactional setting changes through real TCP frames."""
import socket
import struct
import unittest

import extended_wire as wire
from wire_server import packet, until_ready


def statuses(messages):
    result = []
    for tag, data in messages:
        if tag == b'S':
            name, value, end = data.split(b'\0')
            if end:
                raise AssertionError('invalid ParameterStatus terminator')
            result.append((name.decode(), value.decode()))
    return result


class SettingsWireTest(unittest.TestCase):
    setUpClass = classmethod(wire.ExtendedWireTest.setUpClass.__func__)
    tearDownClass = classmethod(wire.ExtendedWireTest.tearDownClass.__func__)
    connect = wire.ExtendedWireTest.connect
    ready = wire.ExtendedWireTest.ready
    no_error = wire.ExtendedWireTest.no_error
    error = wire.ExtendedWireTest.error
    flushed = wire.ExtendedWireTest.flushed
    silent = wire.ExtendedWireTest.silent

    def simple(self, sock, sql, status=b'I'):
        sock.sendall(packet(b'Q', sql.encode() + b'\0'))
        result = until_ready(sock)
        self.assertEqual(result[-1], (b'Z', status), result)
        return result

    def command(self, sock, sql, status=b'I'):
        result = self.simple(sock, sql, status)
        self.no_error(result)
        return result

    def show(self, sock, name, expected, status=b'I'):
        result = self.command(sock, f'SHOW {name}', status)
        self.assertEqual([wire.row_values(data) for tag, data in result if tag == b'D'],
                         [[expected.encode()]])
        description = next(data for tag, data in result if tag == b'T')
        self.assertEqual([(c[3], c[6]) for c in wire.columns(description)], [(25, 0)])
        self.assertIn((b'C', b'SHOW\0'), result)
        return result

    def test_defaults_and_set_show_reset(self):
        sock = self.connect()
        settings = [
            ('client_min_messages', 'notice', 'warning', 'warning'),
            ('standard_conforming_strings', 'on', 'off', 'off'),
            ('escape_string_warning', 'on', 'off', 'off'),
            ('IntervalStyle', 'postgres', 'iso_8601', 'iso_8601'),
            ('TimeZone', 'UTC', "'America/Los_Angeles'", 'America/Los_Angeles'),
            ('DateStyle', 'ISO, MDY', "'Postgres, MDY'", 'Postgres, MDY'),
            ('search_path', '"$user", public', 'public', 'public'),
        ]
        for name, default, assignment, changed in settings:
            with self.subTest(setting=name):
                self.show(sock, name, default)
                self.command(sock, f'SET {name} TO {assignment}')
                self.show(sock, name, changed)
                self.command(sock, f'RESET {name}')
                self.show(sock, name, default)

    def test_reset_restores_startup_defaults(self):
        sock = socket.create_connection(('127.0.0.1', self.port), timeout=5)
        self.addCleanup(sock.close)
        data = (struct.pack('!I', 196608) + b'user\0tester\0database\0postgres\0'
                b'timezone\0America/Los_Angeles\0datestyle\0Postgres, MDY\0'
                b'options\0-c intervalstyle=postgres_verbose\0\0')
        sock.sendall(struct.pack('!I', len(data) + 4) + data)
        initial = statuses(until_ready(sock))
        for name, expected, changed in [
            ('TimeZone', 'America/Los_Angeles', 'UTC'),
            ('DateStyle', 'Postgres, MDY', 'ISO'),
            ('IntervalStyle', 'postgres_verbose', 'iso_8601'),
        ]:
            self.assertIn((name, expected), initial)
            self.show(sock, name, expected)
            self.command(sock, f"SET {name} = '{changed}'")
            restored = self.command(sock, f'RESET {name}')
            self.assertIn((name, expected), statuses(restored))
            self.show(sock, name, expected)

    def test_setting_and_row_changes_rollback_together(self):
        sock = self.connect()
        self.command(sock, 'CREATE TABLE settings_rows (id integer)')
        self.command(sock, 'BEGIN', b'T')
        self.command(sock, 'INSERT INTO settings_rows VALUES (1)', b'T')
        self.command(sock, "SET TimeZone = 'America/Los_Angeles'", b'T')
        failed = self.simple(sock, 'SELECT missing_column', b'E')
        self.assertTrue(any(tag == b'E' for tag, _ in failed))
        self.assertIn(('TimeZone', 'UTC'), statuses(failed))
        self.command(sock, 'ROLLBACK')
        self.show(sock, 'TimeZone', 'UTC')
        rows = self.command(sock, 'SELECT id FROM settings_rows')
        self.assertFalse(any(tag == b'D' for tag, _ in rows))

    def test_parameter_status_reports_changes_and_reset(self):
        sock = self.connect()
        for name, assignment, changed, default in [
            ('standard_conforming_strings', 'off', 'off', 'on'),
            ('IntervalStyle', 'postgres_verbose', 'postgres_verbose', 'postgres'),
            ('TimeZone', "'America/Los_Angeles'", 'America/Los_Angeles', 'UTC'),
            ('DateStyle', "'Postgres, MDY'", 'Postgres, MDY', 'ISO, MDY'),
        ]:
            result = self.command(sock, f'SET {name} = {assignment}')
            self.assertEqual(statuses(result), [(name, changed)])
            self.assertEqual(statuses(self.command(sock, f'SET {name} = {assignment}')), [])
            self.assertEqual(statuses(self.command(sock, f'RESET {name}')), [(name, default)])
        self.assertEqual(statuses(self.command(sock, 'SET standard_conforming_strings = on')), [])
        self.assertEqual(statuses(self.command(sock, 'SET client_min_messages = warning')), [])
        self.assertEqual(statuses(self.command(sock, 'SET search_path = public')), [('search_path', 'public')])

    def test_settings_are_isolated_between_connections(self):
        owner, observer = self.connect(), self.connect()
        self.command(owner, "SET TIME ZONE 'America/Los_Angeles'")
        self.command(owner, 'SET SESSION search_path = public')
        self.show(owner, 'TimeZone', 'America/Los_Angeles')
        self.show(owner, 'search_path', 'public')
        self.show(observer, 'TimeZone', 'UTC')
        self.show(observer, 'search_path', '"$user", public')

    def test_explicit_set_commits_but_rollback_restores_previous_value(self):
        sock = self.connect()
        self.command(sock, 'BEGIN', b'T')
        self.command(sock, 'SET IntervalStyle = postgres_verbose', b'T')
        self.show(sock, 'IntervalStyle', 'postgres_verbose', b'T')
        self.command(sock, 'COMMIT')
        self.show(sock, 'IntervalStyle', 'postgres_verbose')
        self.command(sock, 'BEGIN', b'T')
        self.command(sock, 'SET IntervalStyle = iso_8601', b'T')
        result = self.command(sock, 'ROLLBACK')
        self.assertIn(('IntervalStyle', 'postgres_verbose'), statuses(result))
        self.show(sock, 'IntervalStyle', 'postgres_verbose')

    def test_local_override_restores_session_set_on_commit(self):
        sock = self.connect()
        self.command(sock, 'BEGIN', b'T')
        self.command(sock, 'SET IntervalStyle = postgres_verbose', b'T')
        self.command(sock, 'SET LOCAL IntervalStyle = iso_8601', b'T')
        self.show(sock, 'IntervalStyle', 'iso_8601', b'T')
        result = self.command(sock, 'COMMIT')
        self.assertIn(('IntervalStyle', 'postgres_verbose'), statuses(result))
        self.show(sock, 'IntervalStyle', 'postgres_verbose')
        self.command(sock, 'BEGIN', b'T')
        self.command(sock, 'SET LOCAL IntervalStyle = sql_standard', b'T')
        self.command(sock, 'SET IntervalStyle = iso_8601', b'T')
        self.command(sock, 'COMMIT')
        self.show(sock, 'IntervalStyle', 'iso_8601')

    def test_local_and_session_changes_are_discarded_after_explicit_error(self):
        sock = self.connect()
        self.command(sock, 'SET IntervalStyle = postgres_verbose')
        self.command(sock, 'BEGIN', b'T')
        self.command(sock, 'SET IntervalStyle = iso_8601', b'T')
        self.command(sock, "SET LOCAL TimeZone = 'America/Los_Angeles'", b'T')
        failed = self.simple(sock, 'SELECT missing', b'E')
        self.error(failed, '42703')
        restored = statuses(failed) + statuses(self.command(sock, 'ROLLBACK'))
        self.assertIn(('IntervalStyle', 'postgres_verbose'), restored)
        self.assertIn(('TimeZone', 'UTC'), restored)
        self.show(sock, 'IntervalStyle', 'postgres_verbose')
        self.show(sock, 'TimeZone', 'UTC')

    def test_implicit_extended_set_commits_at_sync_and_error_rolls_it_back(self):
        sock = self.connect()
        result = self.ready(sock, wire.parse('SET IntervalStyle = postgres_verbose')
                            + wire.bind() + wire.execute())
        self.no_error(result)
        self.assertIn(('IntervalStyle', 'postgres_verbose'), statuses(result))
        self.show(sock, 'IntervalStyle', 'postgres_verbose')
        result = self.ready(sock, wire.parse('SET IntervalStyle = iso_8601')
                            + wire.bind() + wire.execute()
                            + wire.parse('SELECT missing'))
        self.error(result, '42703')
        self.assertEqual(statuses(result), [])
        self.show(sock, 'IntervalStyle', 'postgres_verbose')

    def test_parse_and_describe_settings_do_not_execute(self):
        sock = self.connect()
        result = self.ready(sock, wire.parse('SET IntervalStyle = iso_8601', name=b'set_style')
                            + packet(b'D', b'Sset_style\0'))
        self.no_error(result)
        self.assertEqual(statuses(result), [])
        self.assertIn((b'n', b''), result)
        self.show(sock, 'IntervalStyle', 'postgres')
        result = self.ready(sock, wire.bind(statement=b'set_style') + wire.execute())
        self.no_error(result)
        self.show(sock, 'IntervalStyle', 'iso_8601')
        result = self.ready(sock, wire.parse('SHOW IntervalStyle', name=b'show_style')
                            + packet(b'D', b'Sshow_style\0'))
        self.no_error(result)
        self.assertFalse(any(tag == b'D' for tag, _ in result))
        description = next(data for tag, data in result if tag == b'T')
        self.assertEqual([(c[0], c[3]) for c in wire.columns(description)], [('IntervalStyle', 25)])
        result = self.ready(sock, wire.bind(statement=b'show_style')
                            + packet(b'D', b'P\0') + wire.execute())
        self.no_error(result)
        self.assertEqual([wire.row_values(data) for tag, data in result if tag == b'D'], [[b'iso_8601']])

    def test_numeric_locale_is_session_local_and_transactional(self):
        sock = self.connect()
        self.show(sock, 'lc_numeric', 'C')
        self.command(sock, "SET lc_numeric = 'POSIX'")
        self.show(self.connect(), 'lc_numeric', 'C')
        self.command(sock, 'BEGIN', b'T')
        self.command(sock, "SET LOCAL lc_numeric = 'C'", b'T')
        self.show(sock, 'lc_numeric', 'C', b'T')
        self.command(sock, 'COMMIT')
        self.show(sock, 'lc_numeric', 'POSIX')
        self.command(sock, 'BEGIN', b'T')
        self.command(sock, 'RESET lc_numeric', b'T')
        self.show(sock, 'lc_numeric', 'C', b'T')
        self.command(sock, 'ROLLBACK')
        self.error(self.simple(sock, "SET lc_numeric = 'missing_locale'"), '22023')
        self.show(sock, 'lc_numeric', 'POSIX')
        self.command(sock, 'RESET lc_numeric')
        self.show(sock, 'lc_numeric', 'C')

    def test_client_min_messages_filters_warnings_but_never_errors(self):
        sock = self.connect()
        self.assertTrue(any(tag == b'N' for tag, _ in self.command(sock, 'COMMIT')))
        self.command(sock, 'SET client_min_messages = error')
        self.assertFalse(any(tag == b'N' for tag, _ in self.command(sock, 'COMMIT')))
        self.error(self.simple(sock, 'SELECT missing'), '42703')
        self.command(sock, 'RESET client_min_messages')
        self.assertTrue(any(tag == b'N' for tag, _ in self.command(sock, 'COMMIT')))

    def test_unsupported_behavior_is_rejected_without_changing_settings(self):
        sock = self.connect()
        self.command(sock, "SET TimeZone = 'Europe/Paris'")
        self.show(sock, 'TimeZone', 'Europe/Paris')
        self.command(sock, 'RESET TimeZone')
        for sql in ["SET TimeZone = 'Europe/NoSuchCity'", 'SET search_path = another_schema, third_schema, public']:
            with self.subTest(sql=sql):
                self.error(self.simple(sock, sql), '0A000')
        self.show(sock, 'standard_conforming_strings', 'on')
        self.show(sock, 'TimeZone', 'UTC')
        self.show(sock, 'search_path', '"$user", public')
        self.error(self.simple(sock, 'SET made_up_setting = 1'), '42704')

    def test_reset_all_restores_supported_defaults(self):
        sock = self.connect()
        self.command(sock, 'SET IntervalStyle = iso_8601')
        self.command(sock, "SET TimeZone = 'America/Los_Angeles'")
        self.command(sock, 'SET client_min_messages = error')
        self.command(sock, 'SET search_path = public')
        result = self.command(sock, 'RESET ALL')
        self.assertIn(('IntervalStyle', 'postgres'), statuses(result))
        self.assertIn(('TimeZone', 'UTC'), statuses(result))
        self.show(sock, 'IntervalStyle', 'postgres')
        self.show(sock, 'TimeZone', 'UTC')
        self.show(sock, 'client_min_messages', 'notice')
        self.show(sock, 'search_path', '"$user", public')

    def test_local_without_transaction_warns_and_has_no_persistent_effect(self):
        sock = self.connect()
        result = self.command(sock, 'SET LOCAL client_min_messages = warning')
        notices = [data for tag, data in result if tag == b'N']
        self.assertEqual(len(notices), 1, result)
        self.assertIn(b'C25P01\0', notices[0])
        self.show(sock, 'client_min_messages', 'notice')

    def test_setting_assignment_errors_are_deferred_until_execute(self):
        sock = self.connect()
        for index, (sql, code) in enumerate([
            ('SET made_up_setting = 1', '42704'),
            ('RESET made_up_setting', '42704'),
            ('SET IntervalStyle = invalid_style', '22023'),
        ]):
            name = f'setting{index}'.encode()
            result = self.ready(sock, wire.parse(sql, name=name) + packet(b'D', b'S' + name + b'\0'))
            self.no_error(result)
            self.assertIn((b'n', b''), result)
            result = self.ready(sock, wire.bind(statement=name) + wire.execute())
            self.error(result, code)
            self.assertEqual(result[0], (b'2', b''))
        self.error(self.ready(sock, wire.parse('SHOW made_up_setting')), '42704')

    def test_extended_status_is_reported_at_sync_not_flush(self):
        sock = self.connect()
        result = self.flushed(sock, wire.parse('SET IntervalStyle = iso_8601')
                              + wire.bind() + wire.execute())
        self.no_error(result)
        self.assertEqual(statuses(result), [])
        self.silent(sock)
        result = self.ready(sock, b'')
        self.assertEqual(statuses(result), [('IntervalStyle', 'iso_8601')])
        self.assertEqual([tag for tag, _ in result], [b'S', b'Z'])

    def test_implicit_local_visible_within_cycle_but_not_after_sync(self):
        sock = self.connect()
        result = self.ready(sock, wire.parse("SET LOCAL TimeZone = 'America/Los_Angeles'")
                            + wire.bind() + wire.execute()
                            + wire.parse('SHOW TimeZone') + wire.bind() + wire.execute())
        self.no_error(result)
        self.assertEqual([wire.row_values(data) for tag, data in result if tag == b'D'],
                         [[b'America/Los_Angeles']])
        self.assertEqual(statuses(result), [])
        self.assertTrue(any(tag == b'N' and b'C25P01\0' in data for tag, data in result))
        self.show(sock, 'TimeZone', 'UTC')

    def test_begin_promotes_earlier_setting_changes_into_explicit_block(self):
        sock = self.connect()
        result = self.ready(sock, wire.parse("SET TimeZone = 'America/Los_Angeles'")
                            + wire.bind() + wire.execute()
                            + wire.parse('BEGIN') + wire.bind() + wire.execute(), b'T')
        self.no_error(result)
        self.assertEqual(statuses(result), [('TimeZone', 'America/Los_Angeles')])
        self.show(sock, 'TimeZone', 'America/Los_Angeles', b'T')
        result = self.ready(sock, wire.parse('ROLLBACK') + wire.bind() + wire.execute())
        self.no_error(result)
        self.assertEqual(statuses(result), [('TimeZone', 'UTC')])
        self.show(sock, 'TimeZone', 'UTC')


if __name__ == '__main__':
    unittest.main()
