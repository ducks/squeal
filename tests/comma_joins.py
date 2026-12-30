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
        check("SELECT i.id,j.id,t.t FROM items i,items j,tags t WHERE i.id=t.a AND j.id=t.b "
              "AND (i.id<4 OR j.id>158) ORDER BY 1,2,3")
        check("SELECT i.id,j.id,t.t FROM items i,items j,tags t,items k,items m "
              "WHERE k.id=i.id AND j.id=t.b AND m.id=t.a AND t.a=k.id "
              "AND (t.a=2 OR j.id=160) ORDER BY 1,2,3")
        check("SELECT x.id,i.id,t.t FROM (SELECT id,unnest(ARRAY[id,id+1]) AS k FROM items) x,"
              "items i,tags t WHERE x.id=t.a AND x.k=i.id AND (t.t='b' OR i.id=159) ORDER BY 1,2,3")
        check("SELECT x.id,i.id,t.t FROM (SELECT id,unnest(ARRAY[id]) AS k FROM items WHERE id<0) x,"
              "items i,tags t WHERE x.id=t.a AND x.k=i.id AND (t.t='b' OR i.id=159)")
        check("SELECT i.id FROM (SELECT unnest(ARRAY[1,NULL]) AS k) x,items i,tags t "
              "WHERE x.k=i.id AND i.id=t.a AND (t.t='a' OR t.t='b') ORDER BY 1")
        check("CREATE TABLE pairs (a int,b int)")
        check("INSERT INTO pairs SELECT 1,id FROM items")
        check("SELECT x.b,i.id FROM (SELECT a,b FROM pairs) x,pairs p,items i "
              "WHERE x.a=p.a AND p.b=x.b AND i.id=p.b AND (i.id<4 OR x.b=160) ORDER BY 1")
        check("CREATE TABLE words(id int, word text, keyname name)")
        check("INSERT INTO words SELECT i,i::text,i::text::name FROM generate_series(1,120) i")
        check("INSERT INTO words VALUES (121,'8','8'),(122,'8','8'),(123,NULL,NULL)")
        for column in ("word", "keyname"):
            check("SELECT x.id,y.id FROM words x JOIN words y "
                  f"ON x.{column}=y.{column} WHERE x.id<>y.id ORDER BY 1,2")
            check("SELECT count(*) FROM words x LEFT JOIN words y "
                  f"ON y.{column}=x.{column}")
            check(f"SELECT x.id,y.id FROM words x, words y WHERE x.id<y.id "
                  f"AND y.{column}=x.{column} ORDER BY 1,2")
        check("SELECT p.oid,q.oid FROM pg_proc p, pg_proc q WHERE p.oid<>q.oid "
              "AND p.proname=q.proname AND p.pronargs=q.pronargs AND p.proargtypes=q.proargtypes")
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
            with closing(Client(sq.port)) as client:
                for sql in [
                    "SELECT 1 FROM items i,items j,links l WHERE l.a=i.id AND l.b=j.id AND 1/0>0",
                    "SELECT 1 FROM items i,items j,tags t WHERE 1/(i.id-j.id)>0 AND i.id=t.a AND j.id=t.b",
                    "SELECT 1 FROM words a,words b WHERE 1/(a.id-b.id)>0 AND a.word=b.word",
                    "SELECT 1 FROM words a,words b WHERE a.word=b.word AND 1/(a.id-b.id)>0",
                ]:
                    assert error_code(query(client, sql)) == "54000", sql
                assert error_code(query(client, "UPDATE words SET word='same'")) is None
                assert error_code(query(client, "SELECT 1 FROM words a,words b WHERE a.word=b.word")) == "54000"

        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'comma joins observations matched PostgreSQL')
