"""Qualify actual plain-view reads; other view execution boundaries remain open."""
import json
import struct
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference
from view_evaluation_reference import observe
from wide_joins import qualify


def portal_cases():
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            for client in clients:
                for sql in ['CREATE TABLE items (id int)', 'INSERT INTO items VALUES (1),(2)',
                            'CREATE VIEW read_view AS SELECT id FROM items']:
                    assert error_code(query(client, sql)) is None
                assert error_code(client.named_parse('SELECT * FROM read_view', 'shape')) is None
                client.sync()
                assert error_code(query(client, 'CREATE OR REPLACE VIEW read_view AS SELECT id,1 AS extra FROM items')) is None
                assert error_code(client.named_bind('shape')) == '0A000'
                client.sync()

                def execute(limit):
                    client.send('E', b'held\0' + struct.pack('!I', limit))
                    client.send('H')
                    return client.read_until({'C', 's', 'E'})

                assert error_code(query(client, 'BEGIN')) is None
                assert error_code(client.named_parse('SELECT id FROM read_view ORDER BY id', 'scan')) is None
                assert error_code(client.named_bind('scan', portal='held')) is None
                assert error_code(query(client, 'INSERT INTO items VALUES (3)')) is None
                rest = execute(0)
                assert error_code(rest) is None and rows(rest) == [['1'], ['2']], rest
                assert error_code(query(client, 'COMMIT')) is None
                assert rows(query(client, 'SELECT id FROM read_view ORDER BY id')) == [['1'], ['2'], ['3']]

                assert error_code(query(client, 'BEGIN')) is None
                assert error_code(client.named_bind('scan', portal='held')) is None
                dropped = query(client, 'DROP VIEW read_view')
                assert error_code(dropped) is None, dropped
                rest = execute(0)
                assert error_code(rest) is None and rows(rest) == [['1'], ['2'], ['3']], rest
                assert error_code(query(client, 'ROLLBACK')) is None
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return {'engines': 2, 'result_shape_change': True, 'bind_snapshot': True,
            'drop_view_keeps_bound_portal': True, 'portal_suspension_qualified': False}


def main():
    report = qualify(stored_view=True)
    observations = observe()
    selected = [4, 5, 6, 7, 10, 11, 12]
    for index in selected:
        case = observations['cases'][index]
        assert case['postgres'] == case['squeal'], case
    report['evaluation_rows_and_sqlstates_compared'] = len(selected)
    report['portals'] = portal_cases()
    report['limitations'] = ['nested/joined view sources', 'ordered/limited/distinct/volatile view bodies']
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
