"""Check source spelling and character offsets against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import subprocess
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import PSQL, Server
from transaction_timeout_reference import reference


def statements():
    yield from [
        'delete from;', 'drop table;', 'alter table rename;',
        'drop index;', 'drop index 314159;', 'drop function ();',
        'drop function 314159();', 'drop type;', 'drop type 314159;',
        'drop rule;', 'drop rule 314159;', 'drop tuple rule nonesuch;',
        'drop instance rule nonesuch on noplace;', 'drop rewrite rule nonesuch;',
        'xxx;', 'CREATE foo;', 'CREATE TABLE ;', 'CREATE TABLE',
        'INSERT INTO foo VALUES(123) foo;', 'INSERT INTO 123\nVALUES(123);',
        'INSERT INTO foo\nVALUES(123) 123\n;',
    ]
    for separator in [' ', '\n', '\n\t', '\n' * 12]:
        for temporary in ['', 'TEMPORARY ']:
            yield (f'CREATE {temporary}TABLE foo (id INT4 UNIQUE NOT NULL, '
                   f'id2 TEXT NOT NULL PRIMARY KEY,{separator}id3 INTEGER NOT NUL, '
                   'id4 INT4 UNIQUE NOT NULL, id5 TEXT UNIQUE NOT NULL);')
    yield from [
        '/* π */ DrOp RuLe 3_141_59 /* tail */;',
        'drop function 0xFf();',
        'create table "雪"(a integer NOT MiSsInG/* tail */);',
        'DROP RULE "two words" AT public.t;',
        'DROP TYPE \'Not An Identifier\';',
        'CREATE TABLE /* missing name */  ',
        'SELECT 1; /* é */ INSERT INTO test VALUES (1) Unexpected;',
    ]


def rendered(port):
    # Exercise psql's long-line truncation and tab handling as well as the
    # wire diagnostics. Send statements missing a terminator with \g.
    script = ''.join(sql + ('\n' if sql.endswith(';') else '\n\\g\n') for sql in statements())
    return subprocess.run(
        [PSQL, '-X', '-q', '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres'],
        input=script.encode(), check=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        timeout=20,
    ).stdout


def observe(port):
    results = []
    with closing(Client(port)) as client:
        for sql in statements():
            events = query(client, sql)
            assert error_code(events) == '42601', (sql, events)
            fields = next(e['fields'] for e in events if e['tag'] == 'E')
            results.append((sql, fields['M'], fields['P']))
        assert error_code(query(client, 'drop rule nonesuch on noplace;')) == '42P01'
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-syntax-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
            expected_rendering = rendered(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
            assert rendered(server.port) == expected_rendering
            with closing(Client(server.port)) as client:
                for sql in ['MERGE INTO dest USING src ON false WHEN MATCHED THEN DO NOTHING',
                            'INSERT INTO dest VALUES (1) ORDER BY 1']:
                    assert error_code(query(client, sql)) == '0A000', sql
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'syntax error messages and positions matched PostgreSQL')
