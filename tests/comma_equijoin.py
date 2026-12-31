"""Compare large comma joins with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE t_left (k smallint, i integer)")
        check("CREATE TABLE t_right (k integer, j integer)")
        for table in ["t_left", "t_right"]:
            values = ",".join(f"({i % 64},{i})" for i in range(110))
            check(f"INSERT INTO {table} VALUES {values}")
        check("SELECT i,j FROM t_left l,t_right r WHERE r.k=l.k AND i<j ORDER BY i,j")
        check("SELECT count(*) FROM t_left l,t_right r WHERE l.k=r.k")
        check("INSERT INTO t_left VALUES (NULL, 999)")
        check("SELECT count(*) FROM t_left l,t_right r WHERE l.k=r.k")
        check("SELECT count(*) FROM t_left l,t_right r WHERE i < j AND l.k=r.k")
        if native:
            for predicate in ["l.k <> r.k", "l.k=r.k AND i < j"]:
                events = query(client, f"SELECT count(*) FROM t_left l,t_right r WHERE {predicate}")
                assert error_code(events) == '54000', events
        check("""SELECT t1.oid, t1.typname, p1.oid, p1.proname
FROM pg_type AS t1, pg_proc AS p1
WHERE t1.typinput = p1.oid AND NOT
    ((p1.pronargs = 1 AND p1.proargtypes[0] = 'cstring'::regtype) OR
     (p1.pronargs = 2 AND p1.proargtypes[0] = 'cstring'::regtype AND
      p1.proargtypes[1] = 'oid'::regtype) OR
     (p1.pronargs = 3 AND p1.proargtypes[0] = 'cstring'::regtype AND
      p1.proargtypes[1] = 'oid'::regtype AND
      p1.proargtypes[2] = 'int4'::regtype));""")
        check("""SELECT t1.oid, t1.typname, p1.oid, p1.proname
FROM pg_type AS t1, pg_proc AS p1
WHERE t1.typinput = p1.oid AND p1.provolatile NOT IN ('i', 's');""")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-comma-equijoin-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'comma join observations matched PostgreSQL')


if __name__ == '__main__':
    main()
