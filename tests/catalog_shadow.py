"""Check catalog shadow."""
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
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE base(a int PRIMARY KEY,b text)")
            check("CREATE TABLE pg_attrdef(LIKE base INCLUDING ALL)")
            check("INSERT INTO public.pg_attrdef VALUES (1,'mine')")
            check("CREATE TABLE public.pg_class(n int)")
            check("INSERT INTO public.pg_class VALUES (7)")
        check("SELECT a,b FROM public.pg_attrdef")
        check("SELECT n FROM public.pg_class")
        check("SELECT relname,relkind,pg_table_is_visible(oid) FROM pg_class WHERE relname='pg_attrdef' ORDER BY oid")
        check("SELECT 'public.pg_attrdef'::regclass::text,'pg_attrdef'::regclass::text")
        if restart:
            check("DROP TABLE public.pg_attrdef")
            check("DROP TABLE public.pg_class")
            check("SELECT relname,relkind FROM pg_class WHERE relname='pg_attrdef'")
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
            print(layout, len(actual), 'catalog shadow observations matched PostgreSQL')
