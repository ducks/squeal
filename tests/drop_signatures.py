"""Check missing argument types and executable bigint XOR operators."""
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
            records.append((sql, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("DROP FUNCTION IF EXISTS gone(missing_type)")
            check("DROP AGGREGATE IF EXISTS gone(missing_schema.missing_type)")
            check("DROP CAST IF EXISTS (integer AS missing_type)")
            check("DROP CAST IF EXISTS (missing_type AS text)")
            check("DROP OPERATOR IF EXISTS missing_schema.+ (integer,integer)")
            check("DROP OPERATOR IF EXISTS + (missing_type,missing_type)")
            check("DROP OPERATOR IF EXISTS # (NONE, missing_schema.missing_type)")
            check("DROP OPERATOR IF EXISTS @#@ (int, int)")
            check("CREATE OPERATOR @#@ (leftarg=bigint,rightarg=bigint,function=int8xor)")
            check("SELECT 123456789012::bigint @#@ 9::bigint")
        else:
            check("SELECT 45::bigint @#@ (-13)::bigint")
            check("SELECT NULL::bigint @#@ 4::bigint")
            check("BEGIN")
            check("DROP OPERATOR IF EXISTS @#@ (bigint,bigint)")
            check("ROLLBACK")
            check("SELECT 4::bigint @#@ 6::bigint")
            check("DROP OPERATOR @#@ (bigint,bigint)")
            check("DROP OPERATOR IF EXISTS @#@ (bigint,bigint)")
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
            print(layout, len(actual), 'operator signature observations matched PostgreSQL')
