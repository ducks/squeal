"""Check SQL void select actions."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, rows(events), details, fields if not code else []))

        check("CREATE FUNCTION no_result() RETURNS void LANGUAGE SQL AS $$SELECT 'hello'::text$$")
        check("SELECT no_result()")
        check("CREATE FUNCTION checked_divisor(n int) RETURNS void LANGUAGE SQL AS $$SELECT 88 / n$$")
        check("SELECT checked_divisor(2)")
        check("SELECT checked_divisor(NULL)")
        check("SELECT checked_divisor(0)", "22012")
        check("DROP FUNCTION checked_divisor(int)")
        check("DROP FUNCTION no_result()")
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
            print(layout, len(actual), 'SQL void select observations matched PostgreSQL')
