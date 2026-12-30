"""Compare three-way joins and left join filters with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T'
                      for c in e['columns']]
            messages = [(e['tag'], e['fields']['M'], e['fields'].get('P')) for e in events
                        if e['tag'] in ('E', 'N')]
            results.append((sql, fields, rows(events), messages))

        check("CREATE TABLE items(id int)")
        check("CREATE TABLE links(a int,b int)")
        check('CREATE TABLE tags(a int,b int,t "char")')
        check("INSERT INTO items SELECT i FROM generate_series(1,160) i")
        check("INSERT INTO links SELECT i,i+1 FROM generate_series(1,160) i")
        check("INSERT INTO tags SELECT i,i+1,'a' FROM generate_series(1,160) i")
        check("INSERT INTO tags VALUES (2,3,'b'),(2,3,'x')")
        check("INSERT INTO links VALUES (5,4),(NULL,NULL),(2,3)")
        for n in (2, 5, 160, 161):
            check("SELECT i.id,k.id,t.t FROM items i, items k, links l LEFT JOIN tags t "
                  "ON (t.a=l.a AND t.b=l.b AND t.t IN ('a','b')) "
                  f"WHERE i.id={n} AND i.id=l.a AND k.id=l.b ORDER BY 1,2,3")
        check("SELECT count(*) FROM items i, links l, items k WHERE i.id=l.a AND l.b=k.id")
        for op in ("!=", "<>", "<", ">", "<=", ">="):
            check("SELECT l.a,l.b FROM links l,items i,items j "
                  f"WHERE l.a=i.id AND l.b=j.id AND i.id {op} j.id ORDER BY 1,2")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-comma-joins-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'comma joins observations matched PostgreSQL')
