"""Compare registered hash classes and their support dependencies with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference

SETUP = (ROOT / '.cache/postgresql-18.7/src/test/regress/sql/test_setup.sql').read_text()
NAMES = "('part_test_int4_ops','part_test_text_ops','extra_ops')"
MEMBERS = f"""SELECT c.opcname,p.amproclefttype,p.amprocrighttype,p.amprocnum,p.amproc,
                     f.proname,f.prorettype
              FROM pg_opclass c JOIN pg_amproc p ON c.opcfamily=p.amprocfamily
              JOIN pg_proc f ON p.amproc::oid=f.oid
              WHERE c.opcname IN {NAMES} ORDER BY c.opcname"""


def observe(port, restart=False, native=False):
    records = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            tags = [e['command'] for e in events if e['tag'] == 'C']
            records.append((sql, fields, rows(events), code, tags))

        if not restart:
            for fn, cls in [('part_hashint4_noop','part_test_int4_ops'),
                            ('part_hashtext_length','part_test_text_ops')]:
                start = SETUP.index(f'create function {fn}')
                split = SETUP.index(f'create operator class {cls}', start)
                check(SETUP[start:split].strip())
                check(SETUP[split:SETUP.index(';', split)+1])
            check(MEMBERS)
            prefix = 'CREATE OPERATOR CLASS extra_ops FOR TYPE int4 USING hash AS '
            support = 'FUNCTION 2 public.part_hashint4_noop(int4,bigint)'
            definition = prefix + support + ', OPERATOR 1 = (int4,int4)'
            check('BEGIN')
            check(definition)
            check(MEMBERS)
            check('ROLLBACK')
            check(MEMBERS)
            check(prefix + 'OPERATOR 1 =, FUNCTION 2 missing_hash(int4,int8)', '42883')
            check(prefix + 'OPERATOR 2 =, ' + support, '42P17')
            check(prefix + 'OPERATOR 1 =, OPERATOR 1 =, ' + support, '42P17')
            check(prefix + 'OPERATOR 1 =, ' + support + ', ' + support, '42P17')
            check('CREATE FUNCTION bad_hash(int4,int8) RETURNS int4 LANGUAGE SQL AS $$SELECT $1$$')
            check(prefix + 'OPERATOR 1 =, FUNCTION 2 bad_hash(int4,int8)', '42P17')
            if native:
                for members in ['OPERATOR 1 <>, ' + support, 'OPERATOR 1 =',
                                'OPERATOR 1 =, FUNCTION 2 part_hashtext_length(text,int8)']:
                    events = query(client, prefix + members)
                    assert error_code(events) == '0A000', events
            check(definition)
            check(definition, '42710')
        check("SELECT part_hashint4_noop(11,33), part_hashtext_length('abc',100)")
        check(f"""SELECT c.opcname,c.opcintype,c.opcnamespace,c.opcdefault,c.opckeytype,c.opcmethod,
                         f.opfname,f.opfmethod,f.opfnamespace
                  FROM pg_catalog.pg_opclass c JOIN pg_opfamily f ON c.opcfamily=f.oid
                  WHERE c.opcname IN {NAMES} ORDER BY c.opcname""")
        check(f"""SELECT c.opcname,o.amoplefttype,o.amoprighttype,o.amopstrategy,
                         o.amoppurpose,o.amopopr,o.amopmethod,o.amopsortfamily
                  FROM pg_opclass c JOIN pg_amop o ON c.opcfamily=o.amopfamily
                  WHERE c.opcname IN {NAMES} ORDER BY c.opcname""")
        check(MEMBERS)
        validation = f"SELECT opcname, amvalidate(oid) FROM pg_opclass WHERE opcname IN {NAMES} ORDER BY opcname"
        check(validation)
        check("BEGIN")
        check("DROP FUNCTION part_hashint4_noop(int4,int8)")
        check(validation)
        check(MEMBERS)
        check(f"SELECT opcname FROM pg_opclass WHERE opcname IN {NAMES} ORDER BY opcname")
        check("ROLLBACK")
        check(validation)
        check(MEMBERS)
        events = client.parse(MEMBERS) + client.bind() + client.execute()
        assert not error_code(events) and rows(events) == records[-1][2], events
        client.sync()
        identities = query(client, f"""SELECT c.oid,c.opcfamily,o.oid,p.oid,p.amproc::oid
            FROM pg_opclass c JOIN pg_amop o ON c.opcfamily=o.amopfamily
            JOIN pg_amproc p ON p.amprocfamily=c.opcfamily
            WHERE c.opcname IN {NAMES} ORDER BY c.opcname""")
        assert not error_code(identities) and len(rows(identities)) == 3, identities
    return records, rows(identities)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected, ids = observe(pg.port)
            after, same = observe(pg.port, True)
            assert ids == same
            expected += after
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    records, ids = observe(server.port, restart, True)
                    actual += records
                    if restart:
                        assert ids == before
                    else:
                        before = ids
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
        print(len(expected), 'hash class comparisons matched PostgreSQL per WAL layout')
