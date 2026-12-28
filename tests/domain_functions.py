"""Compare domain-aware SQL and PL/pgSQL functions with PostgreSQL."""
from contextlib import closing

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from sql_functions import compare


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
            check("CREATE DOMAIN label_name AS text")
            check("CREATE FUNCTION echo_text(text) RETURNS text AS "
                  "'begin return $1; end' LANGUAGE plpgsql VOLATILE")
            check("CREATE FUNCTION make_label(text) RETURNS label_name AS "
                  "'begin return $1::label_name; end' LANGUAGE plpgsql VOLATILE")
            check("CREATE FUNCTION same_label(label_name,label_name) RETURNS boolean AS "
                  "'SELECT CASE $2::text WHEN $1::text THEN true ELSE false END' LANGUAGE sql")
            check("CREATE FUNCTION pack_pair(int,int) RETURNS int[] AS "
                  "'declare pair int[]; begin pair := array[$1,$2]; return pair; end' "
                  "LANGUAGE plpgsql VOLATILE")
            check("CREATE FUNCTION pairs_equal(int[],int[]) RETURNS boolean AS "
                  "'begin return array_eq($1,$2); end' LANGUAGE plpgsql")
            check("CREATE FUNCTION incremented(n int) RETURNS int LANGUAGE plpgsql STRICT "
                  "AS $$ BEGIN RETURN n + 1; END; $$")
            check("BEGIN")
            check("CREATE OR REPLACE FUNCTION incremented(n int) RETURNS int LANGUAGE plpgsql "
                  "AS $$ BEGIN RETURN n - 1; END; $$")
            check("SELECT incremented(5)")
            check("ROLLBACK")
        check("SELECT echo_text('ü'), echo_text(NULL), incremented(5), incremented(NULL)")
        check("SELECT CASE (CASE echo_text('bar') WHEN 'abc' THEN 'first' "
              "WHEN echo_text(NULL) THEN 'second' WHEN 'bar' THEN 'last' END) "
              "WHEN 'last' THEN 7 ELSE 8 END")
        check("SELECT make_label('a')::text, make_label(NULL)::text")
        check("SELECT same_label(make_label('a'),'a'::label_name), "
              "same_label(make_label('x'),make_label('b'))")
        check("SELECT pack_pair(3,8), pack_pair(NULL,2)")
        check("SELECT pairs_equal(pack_pair(3,8),array[3,8]), "
              "pairs_equal(pack_pair(3,NULL),array[3,NULL]), "
              "pairs_equal(pack_pair(3,8),NULL)")
        check("SELECT proname,provolatile,pronargs,prosrc,proisstrict FROM pg_proc "
              "WHERE proname IN ('pack_pair','same_label','incremented') ORDER BY proname")
    return records


def unsupported(port):
    with closing(NamedClient(port)) as client:
        for body in ["begin return 1; end; select 2;",
                     "declare a int; begin b := 1; return a; end",
                     "declare a int; begin a := 1; return b; end"]:
            sql = "CREATE FUNCTION invalid_scalar() RETURNS int LANGUAGE plpgsql AS $$" + body + "$$"
            assert error_code(query(client, sql)) == '0A000', sql
        assert error_code(query(client, "SELECT invalid_scalar()")) == "42883"


if __name__ == '__main__':
    compare(observe, unsupported)
