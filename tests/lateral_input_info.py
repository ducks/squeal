"""Compare array scans and lateral input diagnostics with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            results.append((sql, code if code else frames(events)))

        for datatype, inputs in [
            ('integer', "'1'::text,'1X','-42','2147483648',NULL"),
            ('smallint', "'-32768'::text,'32768','1.5'"),
            ('bool', "'true'::text,'no','maybe'"),
            ('numeric(3,2)', "'1.23'::text,'9.995','x'"),
            ('jsonpath', r"""'$'::text,'$.test','"\ud800"','"\u0000"'"""),
        ]:
            check(f"SELECT str AS sample, pg_input_is_valid(str,'{datatype}') AS ok, "
                  f"errinfo.sql_error_code, errinfo.message, errinfo.detail, errinfo.hint "
                  f"FROM unnest(ARRAY[{inputs}]) str, "
                  f"LATERAL pg_input_error_info(str,'{datatype}') AS errinfo")
        check("SELECT * FROM pg_catalog.unnest(ARRAY[3,NULL,-2,4]) AS u(n)")
        check("SELECT * FROM unnest(ARRAY[[1,2],[3,4]])")
        check("SELECT * FROM unnest(NULL::text[])")
        check("SELECT * FROM unnest('{}'::int[])")
        check("SELECT t.n FROM unnest('[4:5]={7,8}'::int[]) t(n)")
        check("SELECT i, x FROM generate_series(1,3) i, LATERAL unnest(ARRAY[i,-i]) AS t(x) ORDER BY i,x")
        check("SELECT t.v, t.ty, e.* FROM (VALUES ('bad','int'),('yes','bool'),('42','bool')) t(v,ty), "
              "pg_catalog.pg_input_error_info(t.v,t.ty) AS e(msg,info,advice,code)")
        check("SELECT e.* FROM pg_input_error_info('bad','int') AS e(msg)")
        check("SELECT s, e.sql_error_code FROM unnest(ARRAY['12','a','1x']::text[]) AS s, "
              "pg_input_error_info(s,'integer') e WHERE e.message IS NOT NULL")
        diagnostic = ("SELECT x, e.message FROM unnest(ARRAY['integer','nosuchtype']) x, "
                      "LATERAL pg_input_error_info('1',x) e")
        check(diagnostic + " LIMIT 1")
        check(diagnostic + " WHERE x = 'integer'")
        check(diagnostic + " OFFSET 1 LIMIT 1", '42704')
        guarded = " FROM generate_series(0,2) i, unnest(ARRAY[4/i]) x"
        check("SELECT i,x" + guarded + " WHERE i <> 0")
        check("SELECT i,x" + guarded + " WHERE 0 < i ORDER BY x")
        check("SELECT count(*)" + guarded + " WHERE i > 0")
        check("SELECT i,x" + guarded + " WHERE x <> 0", '22012')
        lateral = " FROM generate_series(1,3) i, unnest(ARRAY[i,10/(3-i)]) x"
        check("SELECT i,x" + lateral + " LIMIT 1 OFFSET 2")
        check("SELECT i,x" + lateral + " WHERE x > 5 LIMIT 1")
        check("SELECT i,x" + lateral + " WHERE x > 10 LIMIT 1", '22012')
        check("SELECT i,x" + lateral + " ORDER BY x LIMIT 1", '22012')
        check("SELECT count(*)" + lateral + " LIMIT 1", '22012')
        check("SELECT * FROM unnest(1)", '42883')
        check("SELECT * FROM unnest(ARRAY[1]) a(x,y)", '42P10')
        check("SELECT * FROM unnest(ARRAY[1]) s, pg_input_error_info(s,'int') e", '42883')
        check("SELECT * FROM unnest(ARRAY[1]) s, unnest(ARRAY[2]) s", '42712')
        check("SELECT * FROM unnest(ARRAY[1]) s, LATERAL pg_input_error_info(missing,'int') e", '42703')
        sql = "SELECT x, e.* FROM unnest($1) a(x), LATERAL pg_input_error_info(x,'int') e"
        for fmt in (0, 1):
            results.append((sql, _conversation(client, sql, 1009, b'{2,foo,NULL,3}', 0, fmt)))
    return results


def limits(port):
    with closing(Client(port)) as client:
        for source, code in [
            ("unnest(ARRAY[1],ARRAY[2])", "0A000"),
            ("generate_series(1,5001) i, unnest(ARRAY[i,-i]) x", "54000"),
        ]:
            assert error_code(query(client, 'SELECT count(*) FROM ' + source)) == code, source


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
        print(len(actual), 'array and diagnostic checks matched PostgreSQL and Squeal limits passed')
