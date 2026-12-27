"""Compare fixed-width SQL characters with PostgreSQL."""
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
            diagnostics = [tuple(e['fields'].get(k) for k in ('S', 'C', 'M', 'D'))
                           for e in events if e['tag'] in ('E', 'N')]
            tags = [e['command'] for e in events if e['tag'] == 'C']
            records.append((sql, [] if code else fields, parameters, rows(events), diagnostics, tags))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        select = "SELECT id, f, f::text, length(f), f::varchar FROM fixed_chars ORDER BY id"
        if read_only:
            check(select)
            return records

        check("SELECT char 'c' = char 'c' AS true")
        check("""SELECT 'a'::char, 'a'::"char", 'a'::character(3), 'a'::bpchar""")
        check("SELECT '測試語'::char(2), 'x'::char(3)::char(4), ''::char")
        check("SELECT char(2) 'abcd', character 'abc', 'ab'::char(2)='ab '::char(3)")
        check("SELECT 'a '::char(2)='a  ', 'a'::char(4)='a '::text, 'a '::char(4)<'b'")
        check("SELECT pg_input_is_valid('abcd  ', 'char(4)'), pg_input_is_valid('abcde','character(4)')")
        check("SELECT * FROM pg_input_error_info('abcde','char(4)')")
        check("SELECT 'a'::char(0)", "22023")
        check("SELECT 'a'::char(10485761)", "22023")
        check("CREATE TABLE fixed_chars(id int, f character(4))")
        check("INSERT INTO fixed_chars VALUES(1,'a'),(2,'ab'),(3,'abcd'),(4,'abcd    ')")
        check("INSERT INTO fixed_chars VALUES(5,''),(6,2),(7,'雪柳'),(8,NULL)")
        check("INSERT INTO fixed_chars VALUES(9,'abc'),(10,'abcde')", "22001")
        check("INSERT INTO fixed_chars VALUES(11,'測試語文長'::char(4))")
        check("UPDATE fixed_chars SET f='abcdx' WHERE id=1", "22001")
        check("UPDATE fixed_chars SET f='z' WHERE id=2")
        for op in ['=', '<>', '>', '<', '>=', '<=']:
            check(f"SELECT id FROM fixed_chars WHERE f {op} 'a  ' ORDER BY id")
        check(select)
        stmt = 'SELECT $1::char(3), f FROM fixed_chars WHERE f = $2 ORDER BY id'
        record('parse', client.named_parse(stmt, 'fixed'))
        record('describe', client.named_describe('fixed'))
        for values in [(b'X.yZ', b'a  '), (b'', b'2'), (None, b'abcd')]:
            record('bind', client.named_bind('fixed', values=values))
            record('execute', client.named_execute())
            client.sync()
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-character-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, read_only=True)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        db = Server(base / 'native', base)
        try:
            actual += observe(db.port, read_only=True)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'fixed character observations matched PostgreSQL')


if __name__ == '__main__':
    main()
