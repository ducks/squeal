"""Exercise named UPDATE and DELETE on PostgreSQL and recover both Squeal WAL layouts."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def prepare(client, name, sql, parameters, columns):
    parsed = client.named_parse(sql, name)
    assert [e['tag'] for e in parsed] == ['1'], (sql, parsed)
    description = client.named_describe(name)
    assert [e['tag'] for e in description] == ['t', 'T'], description
    assert description[0]['parameter_oids'] == parameters, description
    assert [(c['name'], c['oid']) for c in description[1]['columns']] == columns, description
    assert client.sync()[-1]['status'] == 'I'


def execute(client, name, values, expected, status='T'):
    bound = client.named_bind(name, values=values)
    assert [e['tag'] for e in bound] == ['2'], bound
    result = client.named_execute()
    if status == 'E':
        assert error_code(result) == '23505' and not rows(result), result
    else:
        assert [e['tag'] for e in result] == ['D'] * len(expected) + ['C'], result
        assert result[-1]['command'] == f'{name} {len(expected)}', result
        assert rows(result) == expected, result
    ready = client.sync()
    assert [e['tag'] for e in ready] == ['Z'] and ready[0]['status'] == status, ready


def check_rows(client, expected):
    result = client.query('SELECT id,n FROM ledger ORDER BY id')
    assert rows(result) == expected, result


def update(client):
    client.query('CREATE TABLE ledger (id int, n bigint, tags int[], created_at timestamp)')
    client.query('ALTER TABLE ledger ADD CONSTRAINT ledger_pk PRIMARY KEY (id)')
    client.query('CREATE UNIQUE INDEX by_n ON ledger (n)')
    client.query('CREATE INDEX covered ON ledger (n DESC) INCLUDE (id) WHERE n > 0')
    client.query('CREATE INDEX by_tag ON ledger USING gin (tags)')
    client.query('CREATE INDEX by_time ON ledger USING brin (created_at)')
    client.query("INSERT INTO ledger VALUES (1,10,'{1}','2025-01-01'),"
                 "(2,20,'{2}','2025-01-02'),(3,30,'{3}','2025-01-03')")
    prepare(client, 'UPDATE', 'UPDATE ledger SET n=$1 WHERE id=$2 RETURNING id,n',
            [20, 23], [('id', 23), ('n', 20)])
    prepare(client, 'DELETE', 'DELETE FROM ledger WHERE id=$1 RETURNING n', [23], [('n', 20)])
    original = [['1', '10'], ['2', '20'], ['3', '30']]
    client.query('BEGIN')
    execute(client, 'UPDATE', (None, b'2'), [['2', None]])
    execute(client, 'DELETE', (b'2',), [[None]])
    check_rows(client, [original[0], original[2]])
    client.query('ROLLBACK')
    check_rows(client, original)

    client.query('BEGIN')
    execute(client, 'DELETE', (b'3',), [['30']])
    execute(client, 'UPDATE', (b'10', b'2'), [], status='E')
    client.query('ROLLBACK')
    check_rows(client, original)

    client.query('BEGIN')
    execute(client, 'UPDATE', (b'99', b'9'), [])
    execute(client, 'UPDATE', (b'5000000000', b'2'), [['2', '5000000000']])
    client.query("UPDATE ledger SET tags='{2,4}', created_at='2026-01-01' WHERE id=2")
    client.query('COMMIT')


def delete(client):
    check_rows(client, [['1', '10'], ['2', '5000000000'], ['3', '30']])
    result = client.query('SELECT tags,created_at FROM ledger WHERE id=2')
    assert rows(result) == [['{2,4}', '2026-01-01 00:00:00']], result
    prepare(client, 'DELETE', 'DELETE FROM ledger WHERE id=$1 RETURNING n', [23], [('n', 20)])
    client.query('BEGIN')
    execute(client, 'DELETE', (b'1',), [['10']])
    execute(client, 'DELETE', (b'1',), [])
    client.query('COMMIT')


def verify(client):
    check_rows(client, [['2', '5000000000'], ['3', '30']])
    client.query('INSERT INTO ledger (id,n) VALUES (1,10),(4,20)')
    check_rows(client, [['1', '10'], ['2', '5000000000'], ['3', '30'], ['4', '20']])


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-mutations-') as temp:
        base = Path(temp)
        stages = (update, delete, verify)
        pg = reference(base)
        try:
            for stage in stages:
                with closing(NamedClient(pg.port)) as client:
                    stage(client)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            for checkpoint in (1, 1000):
                root = base / f'{layout}-{checkpoint}'
                for stage in stages:
                    server = Server(root, base, layout=layout, checkpoint=checkpoint)
                    try:
                        with closing(NamedClient(server.port)) as client:
                            stage(client)
                    finally:
                        server.kill()
                print(f'{layout} checkpoint={checkpoint}: UPDATE and DELETE passed through restart')


if __name__ == '__main__':
    main()
