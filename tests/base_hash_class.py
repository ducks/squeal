"""Check hash support for user base types, linked catalogs and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def setup():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/expressions.sql'
    sql = source.read_text()
    block = sql[sql.index('create type myint;'):sql.index('create function myinteq(')]
    statements = [s.strip() + ';' for s in block.split(';') if s.strip()]
    assert len(statements) == 7
    return statements


SCRIPT = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/expressions.sql').read_text()
START = SCRIPT.index('create operator class myint_ops')
CLASS = SCRIPT[START:SCRIPT.index(';',START)]
MEMBERS = [
    """SELECT c.opcname, c.opcdefault, c.opcintype = 'myint'::regtype, c.opcmethod,
              c.opckeytype, f.opfname, f.opfmethod
       FROM pg_opclass c JOIN pg_opfamily f ON c.opcfamily=f.oid
       WHERE c.opcname='myint_ops'""",
    """SELECT o.amopstrategy,o.amoppurpose,o.amopmethod,op.oprname,
              o.amoplefttype=c.opcintype,o.amoprighttype=c.opcintype,op.oprcode
       FROM pg_opclass c JOIN pg_amop o ON c.opcfamily=o.amopfamily
       JOIN pg_operator op ON op.oid=o.amopopr WHERE c.opcname='myint_ops'""",
    """SELECT p.amprocnum,p.amproc,p.amproclefttype=c.opcintype,p.amprocrighttype=c.opcintype,
              f.proname,f.prorettype,f.proisstrict,f.provolatile
       FROM pg_opclass c JOIN pg_amproc p ON c.opcfamily=p.amprocfamily
       JOIN pg_proc f ON f.oid=p.amproc::oid WHERE c.opcname='myint_ops'""",
]


def observe(port, restart, native):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, [e.get('fields') for e in result if e['tag']=='E'])
            fields = [(c['name'], c['oid'], c['modifier']) for e in result
                      if e['tag']=='T' for c in e['columns']]
            notices = [tuple(e['fields'].get(k) for k in 'CMP') for e in result if e['tag']=='N']
            tags = [e['command'] for e in result if e['tag']=='C']
            records.append((sql, fields, rows(result), code, notices, tags))

        if not restart:
            for sql in setup():
                check(sql)
            check(CLASS, '42883')
            check("""CREATE FUNCTION same_num(myint,myint) RETURNS bool LANGUAGE SQL
                     STRICT IMMUTABLE AS 'SELECT $1::int4 = $2::int4'""")
            check('CREATE OPERATOR = (LEFTARG=myint, RIGHTARG=myint, PROCEDURE=same_num, COMMUTATOR = =)')
            check(CLASS.replace('myinthash','missing_hash'), '42883')
            check(CLASS.replace('myinthash','myintout'), '42P17')
            check('BEGIN')
            check(CLASS)
            for sql in MEMBERS:
                check(sql)
            check('ROLLBACK')
            check(MEMBERS[0])
            check(CLASS)
            check(CLASS, '42710')
            check(CLASS.replace('myint_ops','duplicate_ops'), '42710')
            if native:
                for bad in [CLASS.replace('function    1','function    2'),
                            CLASS.replace('myinthash(myint)','myinthash(int4)'),
                            CLASS + ', FUNCTION 1 myinthash(myint)']:
                    assert error_code(query(client, bad)) == '42P17', bad
                for sig in ['(myint) RETURNS bigint', '(int) RETURNS integer']:
                    bad = f"CREATE FUNCTION bad_hash{sig} LANGUAGE internal STRICT IMMUTABLE AS 'hashint4'"
                    assert error_code(query(client, bad)) == '0A000', bad
        for sql in MEMBERS:
            check(sql)
        check('DROP FUNCTION myinthash(myint)', '2BP01')
        check('DROP OPERATOR = (myint,myint)', '2BP01')
        for n in ['-2147483648', '-1', '0', '1', '1241029', '2147483647', 'NULL']:
            check(f'SELECT myinthash(({n})::int4::myint), hashint4(({n})::int4)')
        identity = query(client, """SELECT c.oid,c.opcfamily,o.oid,o.amopopr,p.oid,p.amproc::oid
                           FROM pg_opclass c JOIN pg_amop o ON c.opcfamily=o.amopfamily
                           JOIN pg_amproc p ON p.amprocfamily=c.opcfamily WHERE c.opcname='myint_ops'""")
        assert not error_code(identity) and len(rows(identity)) == 1, identity
        return records,rows(identity)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-base-hash-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            before, ids = observe(pg.port, False, False)
            after, same = observe(pg.port, True, False)
            assert ids == same
        finally:
            pg.kill()
        for layout,checkpoint in [('append',1),('preallocated',1000)]:
            for restart in [False,True]:
                sq = Server(base/layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual, current = observe(sq.port, restart, True)
                finally:
                    sq.kill()
                expected = after if restart else before
                diff = [(a,b) for a,b in zip(expected,actual,strict=True) if a!=b]
                assert not diff, diff[:3]
                if restart:
                    assert current == saved
                else:
                    saved = current
            print(layout,len(before)+len(after),'hash comparisons and persistent identities matched')
