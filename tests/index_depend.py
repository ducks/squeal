"""Compare index_depend with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE invoices(k int, item text)")
        check("CREATE UNIQUE INDEX bill_id ON invoices(k)")
        check("CREATE INDEX by_item ON invoices(item)")
        check("CREATE UNIQUE INDEX folded ON invoices(lower(item))")
        check("CREATE INDEX repeated ON invoices(k,k,item)")
        check("ALTER TABLE invoices ADD PRIMARY KEY USING INDEX bill_id")
        check("CREATE MATERIALIZED VIEW bill_copy AS SELECT * FROM invoices")
        deps = """SELECT pg_describe_object(classid,objid,objsubid) AS owner_obj,
                 pg_describe_object(refclassid,refobjid,refobjsubid) AS parent_obj,
                 deptype FROM pg_depend WHERE classid='pg_class'::regclass AND
                 objid IN ('invoices'::regclass,'bill_id'::regclass,'by_item'::regclass,
                 'folded'::regclass,'repeated'::regclass,'bill_copy'::regclass) ORDER BY 1,2"""
        check(deps)
        check("REINDEX INDEX CONCURRENTLY folded")
        check(deps)
        check("REINDEX TABLE CONCURRENTLY invoices")
        check(deps)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-prepare-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'index_depend observations matched PostgreSQL')


if __name__ == '__main__':
    main()
