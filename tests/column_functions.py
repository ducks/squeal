"""Compare column metadata function calls with PostgreSQL 18.7."""
from contextlib import closing
import json
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, code, rows(events)))

        for oid, modifiers in [
            (0, [-1]), (999999, [None]), (194, [-1]), (705, [None]),
            (23, [None, 7]), (22, [-1]), (30, [-1]), (1007, [-1]),
            (18, [-1]), (1042, [None, -1, 14]), (1043, [-1, 4, 259]),
            (1015, [259]), (1560, [None, -1, 0, 9]), (1562, [None, 8]),
            (1700, [None, -1, 655366, 657410]), (1231, [655366]),
            (1083, [6]), (1114, [None, 0]), (1184, [-1, 3]),
            (1186, [None, 2147418115, (0x1c08 << 16) + 2]),
            (12437, [-1]), (3904, [-1]),
        ]:
            for modifier in modifiers:
                n = 'NULL' if modifier is None else modifier
                check(f'SELECT pg_catalog.format_type({oid}, {n})')
        check('SELECT format_type(NULL, 1), format_type(23::int2, 1::int2)')
        check('SELECT format_type(1186, 3)', 'XX000')
        check('SELECT format_type(true, 0)', '42883')
        check('CREATE TABLE stored_nodes(tree pg_node_tree)')
        check('INSERT INTO stored_nodes VALUES (NULL)')
        check("CREATE TABLE node_source(i int DEFAULT 27)")
        check("CREATE TABLE saved_defaults AS SELECT adbin FROM pg_attrdef WHERE adrelid='node_source'::regclass")
        check("SELECT pg_get_expr(adbin, 0) FROM saved_defaults")
        check("INSERT INTO stored_nodes VALUES ('fake')", '0A000')
        check('CREATE TABLE copied_nodes AS SELECT relname,relpartbound FROM pg_class WHERE relkind = \'r\'')
        check("SELECT relname,relpartbound IS NULL FROM copied_nodes WHERE relname='pg_proc'")
        check('SELECT pg_get_expr(NULL::pg_node_tree, 0), pg_get_expr(NULL, NULL)')
        check("SELECT pg_get_expr('fake', 0)", '0A000')
        check("SELECT pg_get_expr('fake'::text, 0)", '42883')
        check('SELECT col_description(NULL, 1), col_description(0, NULL)')
        check("SELECT 'pg_get_expr'::regproc", '42725')
        check("SELECT 2509::regproc,1716::regproc")
        check("SELECT pg_get_expr(NULL, 0, true),pg_get_expr(NULL,0,NULL)")
        check("SELECT pg_get_expr(NULL, 0, 1)", '42883')
        expressions = ['a*2', 'a+b*2', 'a*(b+1)', 'a+b+1', 'a+(b+1)', 'a*(b*1)',
                       'a-b-1', 'a-(b-1)', '-a', 'a+-1', 'a/2%3', '"X"', 'a+(-b)', '+a', '42', '-1']
        fields = [f'd{i} int GENERATED ALWAYS AS ({expr}) STORED' for i, expr in enumerate(expressions)]
        check('CREATE TABLE formulas (a int, b int, "X" int, ' + ', '.join(fields)
              + ", v text DEFAULT '(x)', g int GENERATED ALWAYS AS (a+1) VIRTUAL)")
        check("SELECT adnum, pg_get_expr(adbin,adrelid), pg_catalog.pg_get_expr(adbin,adrelid,true), "
              "pg_get_expr(adbin,adrelid,false), pg_get_expr(adbin,adrelid,NULL), "
              "pg_get_expr(adbin,adrelid,adnum>9) FROM pg_attrdef "
              "WHERE adrelid='formulas'::regclass ORDER BY 1")
        check('CREATE TABLE notes (a int, b text)')
        check("COMMENT ON TABLE notes IS 'table'")
        check("COMMENT ON COLUMN notes.b IS 'column 雪'")
        lookup = ("SELECT pg_catalog.col_description('notes'::regclass, 0), "
                  "col_description('notes'::regclass, 1), col_description('notes'::regclass, 2), "
                  "col_description('notes'::regclass, -1)")
        check(lookup)
        check("SELECT col_description(oid, 2::int2) FROM pg_class WHERE relname = 'notes'")
        check('BEGIN')
        check("COMMENT ON COLUMN notes.b IS 'changed'")
        check(lookup)
        check('ROLLBACK')
        check(lookup)
        check('COMMENT ON COLUMN notes.b IS NULL')
        check(lookup)
        check('DROP TABLE notes')
        sql = 'SELECT format_type($1, 259) AS value'
        results.append((sql, _conversation(client, sql, 26, b'1043', 0, 0)))
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-column-functions-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 's', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 's', base)
        try:
            with closing(Client(server.port)) as client:
                assert rows(query(client, "SELECT pg_get_expr(adbin, 0) FROM saved_defaults")) == [['27']]
                assert rows(query(client, "SELECT relname FROM copied_nodes WHERE relname='pg_proc' AND relpartbound IS NULL")) == [['pg_proc']]
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
    print(json.dumps(dict(comparisons=len(expected), upstream_pass_credit=0)))


if __name__ == '__main__':
    main()
