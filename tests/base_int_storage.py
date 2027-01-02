"""Differential tests for int4-backed base columns across restart."""
from contextlib import closing
from pathlib import Path
import shutil
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server, StorageTest
from transaction_timeout_reference import reference


def observe(port, restart, declaration):
    observed = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            observed.append((sql, rows(events), code, [e['command'] for e in events if e['tag'] == 'C']))
            return events

        if not restart:
            source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/expressions.sql'
            lines = source.read_text().splitlines()
            check(lines[141])
            check("CREATE TABLE incomplete (a myint)", "42704")
            check("BEGIN")
            check("\n".join(lines[142:144]))
            check("\n".join(lines[144:146]))
            check(lines[149] if declaration == "like" else
                  f"CREATE TYPE myint (input=myintin, output=myintout, {declaration})")
            for n in [152, 153, 198, 199]:
                check(lines[n - 1])
            check("COMMIT")
            check("INSERT INTO inttest VALUES ('-2147483648'), ('2147483647')")
            check("INSERT INTO inttest VALUES (2)", '42804')
            check("INSERT INTO inttest VALUES ('23'), ('2147483648')", '22003')
            check("INSERT INTO inttest VALUES ('foo')", '22P02')
            check("CREATE TABLE copied AS SELECT a FROM inttest")
            check("CREATE TYPE mystring")
            check("CREATE FUNCTION mystringin(cstring) RETURNS mystring "
                  "AS 'textin' LANGUAGE internal STRICT IMMUTABLE")
            check("CREATE FUNCTION mystringout(mystring) RETURNS cstring "
                  "AS 'textout' LANGUAGE internal STRICT IMMUTABLE")
            check("CREATE TYPE mystring (internallength=variable, input=mystringin, "
                  "output=mystringout, alignment=int4, default='zippo')")
            check("CREATE TABLE type_default (n int, v myint, s mystring)")
            check("INSERT INTO type_default DEFAULT VALUES")
            check("INSERT INTO type_default (n) VALUES (1)")
            check("INSERT INTO type_default VALUES (2, NULL, NULL), (3, DEFAULT, DEFAULT), (4, '0', 'abc')")
            check("UPDATE type_default SET v = DEFAULT WHERE n=4")
            check("BEGIN")
            check("INSERT INTO inttest VALUES (123::myint)")
            check("ROLLBACK")
        check("SELECT typdefault FROM pg_type WHERE typname='myint'")
        check("SELECT typdefault FROM pg_type WHERE typname='mystring'")
        check("SELECT attname, attlen, attbyval, attalign, attstorage FROM pg_attribute "
              "WHERE attrelid='type_default'::regclass AND attnum=3")
        check("INSERT INTO type_default (n) VALUES (5)")
        check("SELECT * FROM type_default ORDER BY n")
        identity = rows(check("SELECT oid FROM pg_type WHERE typname='myint'"))
        observed.pop()  # Each server assigns its own type OID.
        for table in ['inttest', 'copied']:
            events = check(f"SELECT a, a::int, a::text, a IS NULL FROM {table}")
            column = next(e['columns'][0] for e in events if e['tag'] == 'T')
            assert identity == [[str(column['oid'])]], (identity, column)
            assert column['length'] == 4, column
        assert not error_code(client.parse("SELECT a FROM inttest"))
        for target in ['S', 'P']:
            if target == 'P':
                assert not error_code(client.bind())
            description = client.describe(target)
            column = next(e['columns'][0] for e in description if e['tag'] == 'T')
            assert identity == [[str(column['oid'])]] and column['length'] == 4, column
        assert not error_code(client.execute())
        client.sync()
        check("SELECT attname, attlen, attbyval, attalign, attstorage FROM pg_attribute "
              "WHERE attrelid='inttest'::regclass AND attnum=1")
        check("SELECT objsubid, refobjid::regtype, deptype FROM pg_depend "
              "WHERE classid='pg_class'::regclass AND objid='inttest'::regclass "
              "AND refclassid='pg_type'::regclass")
        check("DROP TYPE myint", "2BP01")
        if restart:
            check("DROP TABLE type_default")
            check("DROP TYPE mystring CASCADE")
            check("DROP TABLE copied")
            check("DROP TABLE inttest")
            check("DROP TYPE myint CASCADE")
            check("SELECT typname FROM pg_type WHERE typname='myint'")
    return observed


def check_corruption(root):
    storage = StorageTest()
    for label, value in [('bad_text', {'Integer': 1}), ('wide', {'Integer': 2 ** 31}), ('wrong', {'Text': '0'})]:
        damaged = root / label
        shutil.copytree(root / 'append', damaged)

        def mutate(catalog):
            if label == 'bad_text':
                cell = catalog['tables']['type_default']['rows'][0]
                assert cell[2] == {'Text': 'zippo'}, cell
                cell[2] = value
                return
            cell = catalog['tables']['inttest']['rows'][1]
            assert cell == [{'Integer': 0}], cell
            cell[0] = value

        storage.rewrite_catalog_records(damaged, 'checkpoint', mutate)
        storage.fails_startup(damaged, 'stored value does not match column type')


def compare(declaration):
    with tempfile.TemporaryDirectory(prefix='squeal-base-int-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port, False, declaration) + observe(pg.port, True, declaration)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart, declaration))
                    if not restart:
                        with closing(NamedClient(server.port)) as client:
                            events = query(client, "DROP TYPE myint CASCADE")
                            assert error_code(events) == '0A000', events
                finally:
                    server.kill()
                if not restart and layout == 'append':
                    check_corruption(root)
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'base storage observations matched PostgreSQL')


if __name__ == '__main__':
    compare("like")
    compare("internallength=4, alignment=int4, passedbyvalue")
    compare("passedbyvalue, internallength=4")
    compare("internallength=4, default=42, passedbyvalue")
    compare("like=int4, default='-100'")
