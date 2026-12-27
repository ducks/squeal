"""Compare durable scalar SQL functions with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, read_only=False):
    records = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            parameters = [e['parameter_oids'] for e in events if e['tag'] == 't']
            tags = [e['command'] for e in events if e['tag'] == 'C']
            records.append((sql, [] if code else fields, parameters, rows(events), code, tags))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not read_only:
            check("CREATE FUNCTION invalid_body() RETURNS int AS 'SELECT 1', 'link' LANGUAGE SQL", "42P13")
            check("CREATE FUNCTION invalid_body() RETURNS int LANGUAGE SQL AS 'SELECT 1', 'link'", "42P13")
            check("""create function part_hashint4_noop(value int4, seed int8)
    returns int8 as $$
    select value + seed;
    $$ language sql strict immutable parallel safe;""")
            check("""create function part_hashtext_length(value text, seed int8)
    returns int8 as $$
    select length(coalesce(value, ''))::int8
    $$ language sql strict immutable parallel safe;""")
            check("CREATE FUNCTION fallback(text) RETURNS text STABLE PARALLEL RESTRICTED LANGUAGE SQL AS $$SELECT coalesce($1,'missing')$$")
            check("CREATE FUNCTION plus(a int, b int) RETURNS int LANGUAGE SQL AS 'SELECT a + $2'")
            check("CREATE FUNCTION plus(text) RETURNS text AS 'SELECT $1' LANGUAGE SQL")
            check("SELECT plus('hello'), plus(2,4)")
            check("DROP FUNCTION plus(text)")
            check("CREATE TABLE samples(n int, t text)")
            check("INSERT INTO samples VALUES(4,'four'),(-1,''),(1,NULL)")
            check("CREATE FUNCTION plus(a int,b int) RETURNS int LANGUAGE SQL AS 'SELECT a'", "42723")
            check("CREATE OR REPLACE FUNCTION plus(a int,b int) RETURNS text LANGUAGE SQL AS 'SELECT a::text'", "42P13")
            check("CREATE FUNCTION dup(a int,a int) RETURNS int LANGUAGE SQL AS 'SELECT 1'", "42P13")
            check("CREATE FUNCTION badref(int) RETURNS int LANGUAGE SQL AS 'SELECT $2'", "42P02")
            check("SELECT plus(1)", "42883")
            check("SELECT pg_catalog.plus(1,2)", "42883")
            check("CREATE FUNCTION skip_danger(integer, integer) RETURNS int LANGUAGE SQL STRICT AS 'SELECT $1+$1'")
            check("SELECT skip_danger(2147483647,NULL)")
            check("DROP FUNCTION skip_danger(int,int)")
            check("DROP FUNCTION plus(int,text)", "42883")
            check("SELECT part_hashint4_noop(1,9223372036854775807)", "22003")
            check("BEGIN")
            check("CREATE OR REPLACE FUNCTION plus(a int,b int) RETURNS int LANGUAGE SQL AS 'SELECT a'")
            check("SELECT plus(3,7)")
            check("ROLLBACK")
            check("CREATE SCHEMA helpers")
            check("CREATE FUNCTION helpers.twice(int) RETURNS int LANGUAGE SQL AS 'SELECT $1+$1'")
            check("SELECT helpers.twice(12)")
            check("DROP FUNCTION helpers.twice(int)")
            check("SELECT helpers.twice(12)", "42883")
        check("SELECT part_hashint4_noop(2,4000000000), public.part_hashtext_length('雪Ø',0)")
        check("SELECT part_hashint4_noop(NULL,1), part_hashtext_length('abc',NULL), fallback(NULL)")
        check("SELECT part_hashtext_length('',5), plus(3,7)")
        check("SELECT part_hashint4_noop(n,3), part_hashtext_length(t,n) FROM samples ORDER BY n")
        check("""SELECT proname,prorettype,pronargs,provolatile,proisstrict,proparallel,prosrc
                 FROM pg_proc WHERE proname IN ('part_hashint4_noop','part_hashtext_length','fallback','plus')
                 ORDER BY proname""")
        stmt = 'SELECT part_hashint4_noop($1,$2), part_hashtext_length($3,$2)'
        record('parse', client.named_parse(stmt, 'func'))
        record('describe', client.named_describe('func'))
        for values in [(b'42', b'-10', b'abc'), (b'3', None, b'x')]:
            record('bind', client.named_bind('func', values=values))
            record('execute', client.named_execute())
            client.sync()
    return records


def unsupported(port):
    with closing(NamedClient(port)) as client:
        for options in ["AS 'testlib', 'unsafe_fn' LANGUAGE C STRICT STABLE PARALLEL SAFE",
                        "LANGUAGE C AS 'testlib', 'unsafe_fn'", "LANGUAGE C AS 'testlib'"]:
            events = query(client, f"CREATE FUNCTION unsafe_fn() RETURNS int {options}")
            assert error_code(events) == '0A000', events
            assert [e['fields']['M'] for e in events if e['tag'] == 'E'] == [
                'LANGUAGE C requires PostgreSQL binary module support']
        for sql in [
                "CREATE FUNCTION unsafe_fn() RETURNS int AS 'SELECT 1 FROM pg_proc' LANGUAGE SQL",
                "CREATE FUNCTION unsafe_fn() RETURNS int AS 'SELECT 1,2' LANGUAGE SQL",
                "CREATE FUNCTION unsafe_fn() RETURNS int AS 'SELECT 1 WHERE false' LANGUAGE SQL",
                "CREATE FUNCTION unsafe_fn() RETURNS int AS 'DELETE FROM samples' LANGUAGE SQL",
                "CREATE FUNCTION unsafe_fn() RETURNS int AS 'SELECT 1' LANGUAGE SQL SECURITY DEFINER",
                "CREATE VIEW dependent AS SELECT plus(1,2) AS total"]:
            assert error_code(query(client,sql)) == '0A000', sql
        assert error_code(query(client, "SELECT unsafe_fn()")) == '42883'
        args = ','.join(['int'] * 17)
        sql = f"CREATE FUNCTION too_many({args}) RETURNS int AS 'SELECT 1' LANGUAGE SQL"
        assert error_code(query(client,sql)) == '54000'


def compare(observe, unsupported):
    with tempfile.TemporaryDirectory(prefix='squeal-sql-functions-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, read_only=True)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
            unsupported(db.port)
        finally:
            db.kill()
        db = Server(base / 'native', base)
        try:
            actual += observe(db.port, read_only=True)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'SQL function observations matched PostgreSQL')


if __name__ == '__main__':
    compare(observe, unsupported)
