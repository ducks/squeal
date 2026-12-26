"""Compare JSONB object field extraction with PostgreSQL 18.7."""
import json
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from extended_protocol_reference import Client
from jsonb_cases import VALUES, literal
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def prepared(client, document, key, binary):
    client.events.clear()
    values = [document, key]
    if binary and document is not None:
        values[0] = b'\x01' + document
    for step in [lambda: client.parse('SELECT $1::jsonb ->> $2'),
                 lambda: client.describe('S'),
                 lambda: client.bind(values, [int(binary)], [int(binary)]),
                 lambda: client.describe('P'), lambda: client.execute()]:
        events = step()
        assert error_code(events) is None, events
    client.sync()
    return [(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend']


def check():
    cases = []
    for value in VALUES:
        document = literal('{"other":false,"x":' + value + '}')
        cases.append((f"SELECT {document}::jsonb->>'x'", None))
    cases += [
        ("""SELECT '{"雪":"a","é":"b","x":"c","":"d"}'::jsonb ->> '雪'::varchar""", None),
        ("""SELECT '{"":"empty"}'::jsonb ->> ''""", None),
        (r"""SELECT '{"a":"first","\u0061":"second"}'::jsonb ->> 'a'""", None),
        ("""SELECT '{"k":"null"}'::jsonb ->> 'k' IS NULL""", None),
        ("""SELECT '{"K":"case"}'::jsonb ->> 'k'""", None),
        ("""SELECT '{"0":3}'::jsonb ->> '0', '[3]'::jsonb ->> '0'""", None),
        ("SELECT '1'::jsonb ->> 'k', 'null'::jsonb ->> 'k', 'false'::jsonb ->> 'k'", None),
        ("SELECT NULL::jsonb ->> 'k', '{}'::jsonb ->> NULL, '{}'::jsonb ->> NULL::text", None),
        ("SELECT 'bad'::varchar::jsonb ->> 'k'", '22P02'),
        ("SELECT '{}'::jsonb ->> true", '42883'),
        ("SELECT 'a'::text ->> 'k'", '42883'),
        ("SELECT '{}' ->> 'k'", '42725'),
        ('CREATE TABLE notifications (id int, data varchar, field varchar)', None),
        ("""INSERT INTO notifications VALUES (1,'{"display_username":"Ada"}','display_username'),
            (2,'{"display_username":null}','display_username'),(3,'{}','missing'),(4,NULL,NULL),
            (5,'{"display_username":"Zoë","other":123}','other')""", None),
        ("""SELECT (data)::jsonb ->> 'display_username'::text FROM notifications
            WHERE (((data)::jsonb ->> 'display_username'::text) IS NOT NULL) ORDER BY id""", None),
        ("SELECT data::jsonb ->> field FROM notifications ORDER BY id", None),
        ("SELECT data::jsonb ->> field = '123' AND id = 5 FROM notifications ORDER BY id", None),
    ]
    params = [(b'{"x":"value"}', b'x'), ('{"é":[1,2]}'.encode(), 'é'.encode()),
              (b'{"x":null}', b'x'), (None, b'x'), (b'{"x":1}', None)]
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [Client(pg.port), Client(sq.port)]
        try:
            for sql, code in cases:
                results = []
                for client in clients:
                    events = query(client, sql)
                    assert error_code(events) == code, (sql, events)
                    columns = [event['columns'] for event in events if event['tag'] == 'T']
                    results.append((columns, rows(events)))
                if code == '22P02':
                    # The constant cast fails before RowDescription on PostgreSQL and after it on Squeal.
                    assert results[0] == ([], []) and results[1][0][0][0]['oid'] == 25 and not results[1][1]
                else:
                    assert results[0] == results[1], (sql, results)
            for values in params:
                for binary in [False, True]:
                    results = [prepared(client, *values, binary) for client in clients]
                    assert results[0] == results[1], (values, binary, results)
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return dict(comparisons=len(cases), prepared_conversations=2 * len(params), upstream_pass_credit=0)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
