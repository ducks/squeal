"""Compare lateral VALUES on live PostgreSQL and Squeal servers."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, code if code else frames(events)))

        source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/numeric.sql'
        sql = source.read_text()
        start = sql.index("SELECT oper, low, high, cnt, width_bucket")
        check(sql[start:sql.index(';', start) + 1])
        check("SELECT i,x,y FROM generate_series(-2,2) i, "
              "LATERAL (VALUES (i,i+1), (i*2, i-5)) AS r(x,y) ORDER BY i,x,y")
        check("SELECT t.n,v.a,v.column2 FROM (VALUES (3),(-4),(NULL)) t(n), "
              "LATERAL (VALUES (t.n,1.25), (NULL,t.n)) v(a) ORDER BY t.n,a,column2")
        check("SELECT x,y FROM (SELECT 1 AS i) t, LATERAL (VALUES (i,'abc'), "
              "(4::bigint,NULL)) r(x,y)")
        check("SELECT a,b,c FROM (VALUES (10),(20)) t(a), LATERAL (VALUES (a+1),(a+2)) u(b), "
              "LATERAL (VALUES (a*b),(b)) v(c) WHERE c > 30 ORDER BY a,b,c")
        check("SELECT count(*) FROM generate_series(1,0) i, LATERAL (VALUES (10/i)) v(x)")
        check("SELECT * FROM LATERAL (VALUES (1,'red'),(2,'blue')) s")
        check("CREATE TABLE bounds (lo int, hi int)")
        check("INSERT INTO bounds VALUES (1,5), (5,10)")
        check("SELECT v.n FROM bounds b, LATERAL (VALUES (b.hi),(b.lo),(hi-lo)) v(n) ORDER BY n")
        check("SELECT * FROM bounds b, LATERAL (VALUES (lo)) v(a,b)", "42P10")
        check("SELECT * FROM bounds b, LATERAL (VALUES (lo)) b(a)", "42712")
        check("SELECT * FROM bounds b, LATERAL (VALUES (missing)) v(x)", "42703")
        check("SELECT * FROM bounds b, (VALUES (lo)) v(x)", "42703")
        check("SELECT * FROM bounds b, LATERAL (VALUES (lo),(lo,hi)) v(x)", "42601")
        check("SELECT * FROM bounds b, LATERAL (VALUES (lo),(true)) v(x)", "42804")
        check("SELECT * FROM bounds b, LATERAL (VALUES (1/(hi-hi))) v(x)", "22012")
        check("SELECT * FROM bounds b, bounds c, LATERAL (VALUES (hi)) v(x)", "42702")
        sql = "SELECT x FROM bounds b, LATERAL (VALUES (lo+$1),(hi-$1)) v(x) ORDER BY x"
        for fmt in (0, 1):
            results.append((sql, _conversation(client, sql, 23, b'3', 0, fmt)))
    return results


def limits(port):
    with closing(Client(port)) as client:
        def check(sources, code):
            sql = 'SELECT count(*) FROM ' + sources
            assert error_code(query(client, sql)) == code, sql

        check("bounds b, LATERAL (VALUES (random()+lo)) v(x)", "0A000")
        check("bounds b, LATERAL (VALUES ((SELECT 1))) v(x)", "0A000")
        check("generate_series(1,512) i, LATERAL (VALUES (repeat('x',65536))) v(t)", "54000")
        check("generate_series(1,5001) i, LATERAL (VALUES (i),(i+1)) v(a)", "54000")
        check("bounds b, LATERAL (VALUES " + ','.join(['(lo)'] * 513) + ") v(x)", "54000")


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
            limits(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'lateral VALUES checks matched PostgreSQL and Squeal limits passed')
