"""Qualify partial SELECT results against a pinned PostgreSQL contract."""
import json
import tempfile
from pathlib import Path
import extended_wire as wire

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT
from transaction_timeout_reference import reference


def check(native=False):
    report = {'engine': 'Squeal' if native else 'PostgreSQL reference only', 'upstream_pass_credit': 0, 'cases': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        if native:
            from storage import Server
            server = Server(Path(temporary) / 'squeal', Path(temporary))
        else:
            server = reference(Path(temporary))
        client = NamedClient(server.port)
        try:
            for sql in ['CREATE TABLE input (id int, value text)',
                        "INSERT INTO input VALUES (1,'10'),(2,'bad')",
                        'CREATE VIEW risky AS SELECT id,value::int AS value FROM input']:
                assert error_code(query(client, sql)) is None
            for extended in [False, True]:
                for explicit in [False, True]:
                    if explicit:
                        assert error_code(query(client, 'BEGIN')) is None
                        assert error_code(query(client, "SET LOCAL bytea_output='escape'")) is None
                    sql = 'SELECT value FROM risky LIMIT 2'
                    if explicit:
                        sql = "SELECT '\\x6162'::bytea,value FROM risky LIMIT 2"
                    if extended:
                        name = f'partial_{explicit}'
                        assert error_code(client.named_parse(sql, name)) is None
                        assert error_code(client.named_bind(name)) is None
                        events = client.named_execute()
                        ready = client.sync()
                    else:
                        events = query(client, sql)
                        ready = events
                    assert error_code(events) == '22P02', events
                    assert rows(events) == ([['ab', '10']] if explicit else [['10']]), events
                    tags = [event['tag'] for event in events]
                    assert tags.index('D') < tags.index('E') and 'C' not in tags, events
                    assert ready[-1]['status'] == ('E' if explicit else 'I'), ready
                    recovery = query(client, 'SELECT 42')
                    if explicit:
                        assert error_code(recovery) == '25P02', recovery
                        assert error_code(query(client, 'ROLLBACK')) is None
                        recovery = query(client, 'SELECT 42')
                    assert error_code(recovery) is None and rows(recovery) == [['42']], recovery
                    report['cases'].append({'extended': extended, 'explicit': explicit,
                                            'events': events, 'ready': ready})
            assert error_code(client.named_parse('SELECT value FROM risky', 'binary')) is None
            client.sock.sendall(wire.bind(statement=b'binary', results=[1]))
            client.send('H')
            assert error_code(client.read_until({'2', 'E'})) is None
            events = client.named_execute()
            assert error_code(events) == '22P02', events
            assert [event['value_hex'] for event in events if event['tag'] == 'D'] == [['0000000a']], events
            assert [event['tag'] for event in events] == ['D', 'E'], events
            client.sock.sendall(wire.parse('SELECT 99', name=b'ignored_after_error'))
            ready = client.sync()
            assert [event['tag'] for event in ready] == ['Z'], ready
            assert ready[-1]['status'] == 'I', ready
            assert rows(query(client, 'SELECT 42')) == [['42']]
            report['binary_partial_and_discard_until_sync'] = {'events': events, 'ready': ready}
        finally:
            client.close()
            server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
