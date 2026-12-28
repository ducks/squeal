"""Compare registered names, role snapshots, signatures and alias I/O."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields if code is None else None, rows(events), code))

        if not restarted:
            check('CREATE ROLE "Report User"')
            check("CREATE ROLE analyst")
            check("BEGIN")
            check("DROP ROLE analyst")
            check("SELECT to_regrole('analyst')")
            check("ROLLBACK")
            check("SELECT regrole('unknownrole')", "42704")
            check("SELECT regoperator('++(integer,integer)')", "42883")
            check("SELECT to_regoperator('++(integer,integer)'), to_regrole('no.role')")
            check("SELECT to_regprocedure('nosuch(integer)'), to_regtype('nope')")
            check("SELECT to_regnamespace('pg_catalog'), regclass('pg_class')")
            check("SELECT to_regtypemod('varchar(24)'), to_regtypemod('timestamp(3)')")
            check("SELECT to_regtype('integer'), regtype('pg_catalog.text')")
            check("SELECT regproc('now'), regprocedure('abs(float8)')")
            check("SELECT regoperator('+(int2,int2)'), regoper('|/')")
            check("SELECT regcollation('\"C\"'), 'simple'::regconfig, 'simple'::regdictionary")
            check("SELECT regprocedure('abs(int4)')::oid, regoperator('-(int8,int8)')::oid")
            check("SELECT * FROM pg_input_error_info('nonsense','regrole')")
            check("SELECT * FROM pg_input_error_info('bad()','regprocedure')")
            check("SELECT * FROM pg_input_error_info('+','regoper')")
            for oid, text, number in [(2204,b'+(int4,int4)',551),(2202,b'abs(numeric)',1705),
                                      (4191,b'"POSIX"',951),(3734,b'simple',3748)]:
                for fmt, value in [(0,text),(1,number.to_bytes(4,'big'))]:
                    assert not error_code(client.parse('SELECT $1', [oid]))
                    assert not error_code(client.bind([value], [fmt], [fmt]))
                    events = client.execute()
                    assert not error_code(events), events
                    seen.append([e['value_hex'] for e in events if e['tag']=='D'])
                    client.sync()
            check("SELECT pg_input_is_valid('analyst','regrole')")
        check("SELECT regrole('ANALYST'), to_regrole('\"Report User\"')")
        check("SELECT rolname FROM pg_roles WHERE oid = regrole('analyst')")
        check("SELECT rolname, oid::regrole FROM pg_roles WHERE rolname = 'analyst'")
        if restarted:
            check("DROP ROLE analyst")
            check('DROP ROLE "Report User"')
            check("SELECT to_regrole('analyst')")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-reg-aliases-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in [False, True]:
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart))
            finally:
                db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'registered alias observations matched PostgreSQL')


if __name__ == '__main__':
    main()
