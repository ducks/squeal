"""Check array ordinality, lateral inputs and checked bigint subscripts."""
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
            columns = [[(col['name'], col['oid']) for col in e['columns']] for e in events if e['tag'] == 'T']
            results.append((sql, columns if code is None else [], rows(events), details))

        if not restart:
            check("SELECT * FROM unnest(ARRAY[10,NULL,20]) WITH ORDINALITY")
            check("SELECT * FROM unnest(ARRAY[[1,2],[3,4]]) WITH ORDINALITY AS p(num,pos)")
            check("SELECT u, ordinality FROM unnest('[3:4]={a,b}'::text[]) WITH ORDINALITY AS u")
            check("SELECT * FROM unnest(NULL::int[]) WITH ORDINALITY")
            check("SELECT * FROM unnest('{}'::text[]) WITH ORDINALITY AS s")
            check("SELECT (ARRAY['first','second'])[2::bigint]")
            check("SELECT (ARRAY[1])[2147483648::bigint]", "22003")
            check("CREATE TABLE groups(id int, names text[], sizes int[])")
            check("INSERT INTO groups VALUES (1, '{red,NULL,blue}', '{7,8,9}'),"
                  "(2,'{}','{}'),(3,NULL,NULL),(4,'{green,white}','{2}')")
        check("SELECT id, color, ordinality, sizes[ordinality] "
              "FROM groups, unnest(names) WITH ORDINALITY AS color ORDER BY id, ordinality")
        check("SELECT id, c.val, c.n, sizes[c.n] "
              "FROM groups, LATERAL unnest(names) WITH ORDINALITY AS c(val,n) ORDER BY id,c.n")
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
            print(layout, len(actual), 'Array ordinality observations matched PostgreSQL')
