"""Compare TID point lookups and residual predicates with PostgreSQL."""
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
            results.append((sql, fields, rows(events), [e['command'] for e in events if e['tag']=='C'], code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)


        check("CREATE TABLE probes (n int)")
        check("INSERT INTO probes VALUES (6),(7),(8),(9)")
        check("DELETE FROM probes WHERE n=7")
        for predicate in (
            "ctid='(0,3)' OR '(0,1)'=ctid",
            "ctid = ANY (ARRAY['(0,1)','(0,4)']::tid[])",
            "ctid != ANY (ARRAY['(0,1)','(0,3)']::tid[])",
            "(n=6 AND ctid IN ('(0,1)','(0,3)')) OR (ctid='(0,4)' AND n=8)",
        ):
            sql = "SELECT ctid,* FROM probes WHERE " + predicate
            check("EXPLAIN (COSTS OFF) " + sql)
            check(sql)
        check("SELECT ctid FROM probes WHERE ctid IN ('(0,2)','(0,4)','(0,4)',NULL,'(0,1)')")
        check("SELECT ctid FROM probes WHERE ctid='(0,1)' OR n=9")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-cursors-') as temp:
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
        print(len(expected), 'TID probe observations matched PostgreSQL')


if __name__ == '__main__':
    main()
