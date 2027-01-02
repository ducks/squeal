"""Compare multi-column assignments against PostgreSQL."""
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
        def run(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            errors = [tuple(e['fields'].get(k) for k in ('C', 'M'))
                      for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), errors, events[-1]['status'],
                            [e['command'] for e in events if e['tag'] == 'C']))

        run("CREATE TABLE offers(id int PRIMARY KEY, a int, b int default 9, c text)")
        run("INSERT INTO offers VALUES(1,10,20,'first')")
        run("UPDATE offers SET (a,b)=(b,a), c='swap' RETURNING id,a,b,c")
        run("UPDATE offers SET (a,b)=ROW(a+3,DEFAULT) RETURNING id,a,b,c")
        run("UPDATE offers SET (a,c)=(DEFAULT,DEFAULT) RETURNING id,a,b,c")
        run("UPDATE offers SET (a,b)=(1,2,3)", "42601")
        run("SELECT * FROM offers")
        prefix = "INSERT INTO offers AS dst VALUES(1,33,44,'later') ON CONFLICT(id) DO UPDATE SET "
        run(prefix+"(b,a)=(excluded.a,excluded.b) RETURNING *")
        run(prefix+"(a,b,c)=ROW(dst.b,dst.a,excluded.c) RETURNING *")
        run(prefix+"(a,b)=(NULL,excluded.b) WHERE dst.id=1 RETURNING *")
        run("SELECT * FROM offers")
        assign = prefix + "a=excluded.a,b=excluded.b,c=excluded.c WHERE "
        run(assign+"dst.* != excluded.* RETURNING *")
        run(assign+"dst.* != excluded.* RETURNING *")
        run(assign+"dst.* = excluded.* RETURNING *")
        run(prefix+"c=excluded.*::text RETURNING *")
        run(prefix+"c=dst.*::text RETURNING *")
        nullable = "INSERT INTO offers AS dst VALUES(1,NULL,44,NULL) ON CONFLICT(id) DO UPDATE SET "
        run(nullable+"a=NULL,c=NULL WHERE dst.* <> excluded.* RETURNING *")
        run(nullable+"c='equal' WHERE dst.* = excluded.* RETURNING *")
        run(prefix+"a=1 WHERE missing.* = excluded.*", "42P01")
        run(prefix+"(id,a,b,c)=ROW(excluded.*) RETURNING *")
        run(nullable+"(id,a,b,c)=ROW(excluded.*) RETURNING *")
        run(prefix+"(id,a,b,c)=ROW(dst.*) RETURNING *")
        run(prefix+"(a,b,c)=ROW(excluded.*)", "42601")
        run("UPDATE offers AS src SET (id,b,a,c)=ROW(src.*) RETURNING id,a,b,c")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-row-assignment-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'store', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'Row assignment observations matched PostgreSQL')
