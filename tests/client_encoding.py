"""UTF-8 startup/settings aliases and actual byte validation on real servers."""
import json
import socket
import struct
import tempfile
from pathlib import Path

import copy_cases
from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


class EncodingClient(Client):
    def __init__(self, port, encoding):
        self.sock = socket.create_connection(('127.0.0.1', port), timeout=5)
        self.events = []
        data = (struct.pack('!I', 196608) + b'user\0tester\0database\0postgres\0'
                + b'client_encoding\0' + encoding.encode() + b'\0\0')
        try:
            self.sock.sendall(struct.pack('!I', len(data) + 4) + data)
            self.initial = self.read_until({'Z', 'E'})
        except BaseException:
            self.sock.close()
            raise
        self.events.clear()


def qualify():
    report = {'comparisons': [], 'startup_aliases': [], 'unsupported': [], 'invalid_input_checks': []}
    aliases = ['UTF8', 'utf-8', 'UNICODE', 'u_t_f_8', ' Utf 8 ', 'u.n.i.c.o.d.e', 'UTF8' + '-' * 59]
    value = 'café 東京 \U0001d11e'
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = None
        clients = []
        try:
            sq = Server(base / 'squeal', base)
            for alias in aliases:
                for port in (pg.port, sq.port):
                    client = EncodingClient(port, alias)
                    try:
                        assert error_code(client.initial) is None, (alias, client.initial)
                        statuses = [bytes.fromhex(e['body_hex']) for e in client.initial if e['tag'] == 'S']
                        expected = 'UNICODE' if alias == 'UNICODE' else 'UTF8'
                        assert statuses.count(b'client_encoding\0' + expected.encode() + b'\0') == 1, statuses
                        assert error_code(query(client, 'SHOW client_encoding')) is None
                    finally:
                        client.close()
                report['startup_aliases'].append(alias)
            for alias in ['LATIN1', 'SQL_ASCII', 'nonsense', 'UTF8' + '-' * 60]:
                client = EncodingClient(sq.port, alias)
                try:
                    assert error_code(client.initial) == '0A000'
                    assert client.sock.recv(1) == b''
                finally:
                    client.close()
            report['unsupported_startup_encodings_rejected'] = True
            clients = [Client(port) for port in (pg.port, sq.port)]

            def compare(sql):
                results = [query(client, sql) for client in clients]
                assert all(error_code(result) is None for result in results), (sql, results)
                assert normalized(results[0]) == normalized(results[1]), (sql, results)
                report['comparisons'].append(sql)

            compare('SHOW client_encoding')
            for alias in aliases:
                compare(f"SET client_encoding = '{alias}'")
                compare('SHOW client_encoding')
                compare(f"SELECT '{value}' AS value")
            for sql in ['BEGIN', "SET LOCAL client_encoding = 'UNICODE'", 'SHOW client_encoding',
                        'COMMIT', 'SHOW client_encoding', 'BEGIN', "SET client_encoding = 'utf-8'",
                        'ROLLBACK', 'SHOW client_encoding', 'RESET client_encoding',
                        'SET client_encoding = DEFAULT', "SET LOCAL client_encoding = 'UTF8'",
                        'RESET ALL', 'SHOW client_encoding']:
                compare(sql)
            for sql in ["SET client_encoding = 'UNICODE'", 'SHOW client_encoding', 'RESET client_encoding']:
                for phase in [lambda c: c.parse(sql), lambda c: c.describe('S'), lambda c: c.bind(),
                              lambda c: c.describe('P'), lambda c: c.execute(), lambda c: c.sync()]:
                    results = [phase(client) for client in clients]
                    assert all(error_code(result) is None for result in results), (sql, results)
                    assert normalized(results[0]) == normalized(results[1]), (sql, results)
                    report['comparisons'].append('extended: ' + sql)
            for alias in ['LATIN1', 'SQL_ASCII', 'WIN1252', 'nonsense', 'UTF8' + '-' * 60]:
                results = [query(client, f"SET client_encoding = '{alias}'") for client in clients]
                assert error_code(results[1]) == '0A000', results
                report['unsupported'].append({'alias': alias, 'postgres': normalized(results[0]),
                                               'squeal': normalized(results[1])})
                for client in clients:
                    assert error_code(query(client, 'RESET client_encoding')) is None
                compare('SHOW client_encoding')
            for phase in [lambda c: c.parse('SELECT $1::text AS value', [25]),
                          lambda c: c.bind([value.encode()], [0], [0]),
                          lambda c: c.describe('P'), lambda c: c.execute(), lambda c: c.sync()]:
                results = [phase(client) for client in clients]
                assert all(error_code(result) is None for result in results), results
                assert normalized(results[0]) == normalized(results[1]), results
            report['unicode_parameter_roundtrip'] = True
            for client in clients:
                client.send('Q', b"SELECT '\xff'\0")
                assert error_code(client.read_until({'Z'})) == '22021'
                assert error_code(client.parse('SELECT $1::text AS value', [25])) is None
                assert error_code(client.bind([b'\xff'], [0], [0])) == '22021'
                assert client.sync()[-1]['status'] == 'I'
            report['invalid_input_checks'].extend(['simple query UTF8 rejection', 'Bind UTF8 rejection and Sync recovery'])
            compare('SHOW client_encoding')
            compare('CREATE TABLE encoding_rows (value text)')
            for client in clients:
                assert error_code(copy_cases.copy(client, 'encoding_rows', (value + '\n').encode())) is None
                assert error_code(copy_cases.copy(client, 'encoding_rows', b'uncommitted\n\xff\n')) == '22021'
                result = query(client, 'SELECT * FROM encoding_rows')
                assert error_code(result) is None
                assert [e['value_hex'] for e in result if e['tag'] == 'D'] == [[value.encode().hex()]], result
            report['unicode_copy_roundtrip_and_failed_copy_atomicity'] = True
            report['invalid_input_checks'].append('COPY UTF8 rejection')
            compare('DROP TABLE encoding_rows')
            bad = clients[1]
            query(bad, 'BEGIN')
            assert error_code(query(bad, "SET client_encoding = 'LATIN1'")) == '0A000'
            assert error_code(query(bad, 'SELECT 1')) == '25P02'
            query(bad, 'ROLLBACK')
            compare('SHOW client_encoding')
            report['unsupported_setting_transaction_recovers'] = True
        finally:
            for client in clients:
                client.close()
            if sq is not None:
                sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
