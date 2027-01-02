"""Compare COPY stream aliases with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        def stream(source, data, code=None):
            client.send('Q', f'COPY items FROM {source}'.encode() + b'\0')
            initial = client.read_until({'G', 'E'})
            assert initial[-1]['tag'] == 'G', initial
            for byte in data:
                client.send('d', bytes([byte]))
            client.send('c')
            events = client.read_until({'Z'})
            assert error_code(events) == code, events
            results.append((source, data, [e['command'] for e in events if e['tag'] == 'C'],
                            [e['fields']['M'] for e in events if e['tag'] == 'N']))

        if not restart:
            check("CREATE TABLE items(a int,b text) PARTITION BY LIST(a)")
            check("CREATE TABLE low PARTITION OF items FOR VALUES IN(1)")
            check("CREATE TABLE high(b text,a int)")
            check("CREATE FUNCTION skip_row() RETURNS trigger LANGUAGE plpgsql "
                  "AS $$BEGIN RAISE NOTICE 'item: %', NEW.b; RETURN NULL; END$$")
            check("CREATE TRIGGER skip_insert BEFORE INSERT ON high "
                  "FOR EACH ROW EXECUTE FUNCTION skip_row()")
            check("ALTER TABLE items ATTACH PARTITION high FOR VALUES IN (2)")
            stream("stdin", b'1\tfirst\n')
            stream("stdout", b'1\tsecond\n2\tskipped\n')
            stream("stdout", b'1\tthird\n3\tmissing\n', '23514')
            check("BEGIN")
            stream("stdout", b'1\trollback\n')
            check("ROLLBACK")
        stream("stdout", b'2\ta\n2\tb\n')
        check("SELECT * FROM items ORDER BY b")
        if restart:
            check("DROP TABLE items")
            check("DROP FUNCTION skip_row()")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'COPY stream observations matched PostgreSQL')
