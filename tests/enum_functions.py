"""Compare enum-aware SQL and PL/pgSQL functions with PostgreSQL."""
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
            check("CREATE TYPE tone AS ENUM ('low','high')")
            check("CREATE TYPE pitch AS ENUM ('low','high')")
            check("CREATE FUNCTION describe_tone(anyenum) RETURNS text LANGUAGE plpgsql AS "
                  "$$ BEGIN RETURN $1::text || '!'; END $$")
            check("SELECT describe_tone('low'::tone), describe_tone('high'::pitch), describe_tone(NULL::tone)")
            check("SELECT describe_tone(2)", '42883')
            check("SELECT describe_tone('low')", '42883')
            check("CREATE FUNCTION describe_tone(tone) RETURNS text LANGUAGE plpgsql AS "
                  "$$ BEGIN RETURN 'tone:' || $1::text; END $$")
            check("SELECT describe_tone('high'::tone), describe_tone('high'::pitch)")
            check("DROP TYPE tone", '2BP01')
            check("BEGIN")
            check("DROP FUNCTION describe_tone(anyenum)")
            check("SELECT describe_tone('low')")
            check("ROLLBACK")
            check("CREATE FUNCTION same_tone(anyenum,anyenum) RETURNS bool LANGUAGE sql "
                  "AS $$SELECT $1=$2$$")
            check("CREATE FUNCTION pass_tone(anyenum) RETURNS anyenum LANGUAGE plpgsql STRICT "
                  "AS $$BEGIN RETURN $1; END;$$")
        check("SELECT describe_tone('high'::tone),describe_tone('low'::pitch)")
        check("SELECT same_tone('low'::tone, 'high'::tone), same_tone('low'::pitch, 'low'::pitch)")
        check("SELECT same_tone('low'::pitch, 'low'::tone)", '42883')
        check("SELECT pass_tone('high'::tone)::text, pass_tone(NULL::pitch)::text")
    return records


def unsupported(port):
    with closing(NamedClient(port)) as client:
        sql = "CREATE FUNCTION not_scalar(anyenum) RETURNS text LANGUAGE plpgsql AS $$BEGIN RETURN 'a'; END; SELECT 2;$$"
        assert error_code(query(client, sql)) == '0A000'


if __name__ == '__main__':
    compare(observe, unsupported)
