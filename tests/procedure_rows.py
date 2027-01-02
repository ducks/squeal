"""Compare composite outputs, row identity and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            fields = [(f['name'], f['oid']) for e in events if e['tag'] == 'T'
                      for f in e['columns']]
            records.append((sql, fields, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE coordinate(x bigint, y bigint)")
            check("BEGIN")
            check("CREATE PROCEDURE point_at(INOUT p coordinate) LANGUAGE SQL AS $$ SELECT ROW(1,2); $$")
            check("ROLLBACK")
            check("CALL point_at(NULL)", "42883")
            check("CREATE PROCEDURE point_at(INOUT p coordinate) LANGUAGE SQL AS $$ SELECT ROW(4,7); $$")
        check("DROP TABLE coordinate", "2BP01")
        type_id, relation_id = rows(query(client, "SELECT oid, typrelid FROM pg_type WHERE typname='coordinate'"))[0]
        assert type_id != relation_id
        assert rows(query(client, "SELECT oid, reltype FROM pg_class WHERE relname='coordinate'")) == [[relation_id, type_id]]
        assert rows(query(client, "SELECT proargtypes FROM pg_proc WHERE proname='point_at'")) == [[type_id]]
        check("SELECT pg_get_function_arguments(oid) FROM pg_proc WHERE proname='point_at'")
        check("CALL point_at(NULL)")
        assert records[-1][1] == [('p', int(type_id))]
        records[-1][1].clear()
        if restart:
            check("DROP PROCEDURE point_at(coordinate)")
            check("DROP TABLE coordinate")
            check("SELECT typname FROM pg_type WHERE typname='coordinate'")
    return records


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
            print(layout, len(actual), 'procedure row observations matched PostgreSQL')
