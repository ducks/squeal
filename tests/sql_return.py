"""Compare overloaded SQL-standard RETURN routines and binary string operations."""
from contextlib import closing

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from sql_functions import compare


def observe(port, read_only=False):
    records = []
    with closing(NamedClient(port)) as c:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(col['name'], col['oid'], col['length'], col['modifier'])
                      for e in events if e['tag'] == 'T' for col in e['columns']]
            parameters = [e['parameter_oids'] for e in events if e['tag'] == 't']
            tags = [e['command'] for e in events if e['tag'] == 'C']
            records.append((sql, [] if code else fields, parameters, rows(events), code, tags))

        def check(sql, code=None):
            record(sql, query(c, sql), code)

        def identities():
            result = query(c, "SELECT oid FROM pg_proc WHERE proname='pick' ORDER BY oid")
            assert error_code(result) is None
            return [r[0] for r in rows(result)]

        if not read_only:
            check("""create function fipshash(bytea)
    returns text
    strict immutable parallel safe leakproof
    return substr(encode(sha256($1), 'hex'), 1, 32);""")
            check("""create function fipshash(text)
    returns text
    strict immutable parallel safe leakproof
    return substr(encode(sha256($1::bytea), 'hex'), 1, 32);""")
            check("CREATE FUNCTION pick(a int) RETURNS int LANGUAGE sql RETURN a+1")
            check("BEGIN")
            check("CREATE FUNCTION pick(a bigint) RETURNS bigint RETURN a+2")
            before = identities()
            check("ROLLBACK")
            check("CREATE FUNCTION pick(a bigint) RETURNS bigint RETURN a+2")
            after = identities()
            assert len(after) == 2 and before[0] == after[0] and before[1] != after[1]
            check("CREATE OR REPLACE FUNCTION pick(a bigint) RETURNS bigint RETURN a+5")
            assert identities() == after
            check("SELECT pick(NULL)", "42725")
            check("SELECT pick(1), pick(1::bigint)")
            check("DROP FUNCTION pick(int)")
            assert identities() == after[1:]
            check("SELECT pick(1)")
            check("CREATE FUNCTION pick(text) RETURNS text RETURN lower($1)")
            check("CREATE FUNCTION pick(bytea) RETURNS text RETURN encode($1, 'hex')")
            check("SELECT sha256('abc'::text)", "42883")
            check("SELECT substr('abc', 1, -1)", "22011")
            check("SELECT 'substr'::regproc", "42725")
            check("SELECT 'fipshash'::regproc", "42725")
            check("SELECT 'sha256'::regproc::oid, 'encode'::regproc::oid")
            check(r"SELECT encode('\x00ff'::bytea,'HEX'), sha256('abc'), substr('\x00aac1'::bytea,2,1)")
            check("SELECT substr('a雪柳',2),substr('abcdef',0,3),substr('abcd',-2,3)")
            check("SELECT sha256(NULL),encode(NULL,'hex'),substr(NULL,1,1)")
        check("SELECT pick('MiX'),pick('MiX'::bytea),pick(4)")
        check("SELECT public.fipshash('abc'::text),fipshash('雪柳'),fipshash(''),fipshash(NULL)")
        check(r"SELECT fipshash('\x00ff'::bytea), fipshash('\x00ff'::text)")
        check("""SELECT prosrc,proisstrict,proleakproof,proparallel,provolatile,proargtypes,oid::regproc::text
                 FROM pg_proc WHERE proname='fipshash' ORDER BY oid""")
        stmt = 'SELECT fipshash($1), sha256($2), pick($3)'
        record('parse', c.named_parse(stmt, 'hash'))
        record('describe', c.named_describe('hash'))
        for values in [(b'abc', b'abc', b'Yo'), (None, None, None)]:
            record('bind', c.named_bind('hash', values=values))
            record('execute', c.named_execute())
            c.sync()
    return records


def unsupported(port):
    with closing(NamedClient(port)) as c:
        assert error_code(query(c, "SELECT encode('abc'::bytea,'base64')")) == '0A000'
        for sql in ["CREATE FUNCTION invalid(int) RETURNS int LANGUAGE plpgsql RETURN 1",
                    "CREATE FUNCTION invalid(int) RETURNS int RETURN 1 FROM pg_proc",
                    "CREATE FUNCTION invalid(int) RETURNS int AS 'SELECT 1' RETURN 2"]:
            assert error_code(query(c, sql)) in ('0A000', '42601'), sql


if __name__ == '__main__':
    compare(observe, unsupported)
