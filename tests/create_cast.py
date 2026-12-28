"""Compare base type I/O, cast methods, dependencies, rollback and recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        def reject(sql, code):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            records.append((sql, [], code))

        if not restart:
            check("CREATE TYPE words")
            check("CREATE FUNCTION words_in(cstring) RETURNS words AS 'textin' LANGUAGE internal STRICT IMMUTABLE")
            check("CREATE FUNCTION words_out(words) RETURNS cstring AS 'textout' LANGUAGE internal STRICT IMMUTABLE")
            check("CREATE TYPE words (input=words_in, output=words_out, internallength=variable)")
            check("CREATE FUNCTION measure(words) RETURNS text AS $$ SELECT $1::text $$ LANGUAGE sql")
            check("SELECT measure('test'::text)", '42883')
            check("CREATE CAST (text AS words) WITHOUT FUNCTION AS IMPLICIT")
            check("CREATE CAST (int AS words) WITHOUT FUNCTION", '42P17')
            check("CREATE CAST (int AS words) WITH INOUT")
            check("SELECT 321::words, measure('hello'::text), NULL::words")
            check("DROP CAST (int AS words)")
            check("CREATE FUNCTION label_int(integer) RETURNS text AS $$ SELECT 'n'::text || $1::text $$ LANGUAGE sql")
            check("CREATE CAST (int AS words) WITH FUNCTION label_int(int) AS IMPLICIT")
            check("CREATE TYPE packed")
            check("CREATE FUNCTION pack(cstring) RETURNS packed LANGUAGE internal IMMUTABLE STRICT AS 'int4in'")
            check("CREATE FUNCTION unpack(packed) RETURNS cstring LANGUAGE internal IMMUTABLE STRICT AS 'int4out'")
            check("CREATE TYPE packed (input=pack, output=unpack, like=real)")
            for source, target in [('real','packed'), ('packed','real'), ('int','packed'), ('packed','int')]:
                check(f"CREATE CAST ({source} AS {target}) WITHOUT FUNCTION")
        check("SELECT 123::words, measure(9), measure('xyz'::text), NULL::packed")
        check("SELECT 1065353216::packed::real, '1.5'::real::packed::int, '-1'::packed::int")
        check("""SELECT pg_describe_object(refclassid,refobjid,refobjsubid), deptype
                 FROM pg_depend WHERE classid='pg_cast'::regclass AND
                 objid=(SELECT oid FROM pg_cast WHERE castsource='int4'::regtype
                 AND casttarget='words'::regtype) ORDER BY refclassid""")
        reject("DROP FUNCTION label_int(integer)", '2BP01')
        reject("DROP CAST (text AS words)", '2BP01')
        reject("DROP FUNCTION words_in(cstring)", '2BP01')
        check("BEGIN")
        check("DROP FUNCTION label_int(integer) CASCADE")
        check("SELECT 3::words", '42846')
        check("ROLLBACK")
        check("SELECT 3::words")
        if restart:
            check("DROP TYPE packed CASCADE")
            check("DROP FUNCTION label_int(integer) CASCADE")
            check("SELECT measure('end'::text)")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-casts-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'cast observations matched PostgreSQL')
