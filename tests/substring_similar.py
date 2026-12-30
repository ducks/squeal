"""Exercise substring, SQL regex predicates, capture groups and filter plans."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    source = path.read_text()
    block = source.split('-- E021-06 substring expression')[1].split('-- Test backslash escapes')[0]
    upstream = [s for s in block.splitlines() if s.startswith(('SELECT ', 'EXPLAIN '))]
    assert len(upstream) == 39, len(upstream)
    yield "CREATE TABLE text_tbl(f1 text)"
    yield from upstream
    yield "INSERT INTO text_tbl VALUES ('abc'),('a_c'),('a%c'),('é😊!'),(NULL),('aaa')"
    yield "SELECT f1 FROM text_tbl WHERE f1 SIMILAR TO '_[_[:alpha:]_]_' ORDER BY f1"
    yield "SELECT f1 FROM text_tbl WHERE f1 NOT SIMILAR TO 'a#%c' ESCAPE '#' ORDER BY f1"
    yield """SELECT f1, substring(f1 SIMILAR '_#"_#"_' ESCAPE '#') FROM text_tbl ORDER BY f1"""
    yield "SELECT substring('foobar' FROM 'foo(bar)?'), substring('foo' FROM 'foo(bar)?')"
    yield "SELECT substring('f' FROM 'f(a*)?'), substring('b' FROM '(a)?b')"
    yield """SELECT substring('aaabbc', 'a*#"(a|b)*#"c', '#')"""
    yield """SELECT substring('ab', 'a#"#"b', '#')"""
    yield """SELECT substring('ab', 'aé"bé"', 'é')"""
    yield """SELECT substring('abc' SIMILAR 'a#"%#"c' ESCAPE '!!')"""
    yield """SELECT substring('abc' SIMILAR 'a#"a|b#"c' ESCAPE '#')"""
    yield "SELECT 'f.b' SIMILAR TO 'f.b', 'f$b' SIMILAR TO 'f$b', 'f^b' SIMILAR TO 'f^b'"
    yield r"SELECT E'a\nb' SIMILAR TO 'a_b', 'ab' SIMILAR TO '(a|x)b'"
    yield "SELECT NULL::text NOT SIMILAR TO '%', 'x' NOT SIMILAR TO NULL"
    yield "SELECT '♠%' SIMILAR TO '_é%' ESCAPE 'é', 'a' SIMILAR TO 'a#' ESCAPE '#'"
    yield "SELECT 'abc' SIMILAR TO '['"
    yield "SELECT 'abc' SIMILAR TO '('"
    yield "SELECT 'abc' SIMILAR TO '[z-a]'"
    yield "SELECT 'abc' SIMILAR TO 'a' ESCAPE '++'"
    yield "SELECT substring('é😊!' FOR 2), substring('abc' FOR '2'), substring('abcd' FOR 2 FROM 2)"
    yield "SELECT substring('abc' FROM 2 FOR 1), substring('abc'::bytea FROM 1 FOR 2)"


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            columns = [(c['name'], c['oid']) for e in events
                       if e['tag'] == 'T' for c in e['columns']]
            diagnostics = [tuple(e['fields'].get(k) for k in 'CMDHPW')
                           for e in events if e['tag'] == 'E']
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            results.append((sql, columns, rows(events), diagnostics, params))

        for sql in statements():
            record(sql, query(client, sql))
        for sql in ['SELECT substring($1 SIMILAR $2 ESCAPE $3)',
                    'SELECT $1 SIMILAR TO $2 ESCAPE $3']:
            record(sql, client.parse(sql) + client.describe('S'))
            for args in [[b'abcdef', b'a#"%#"f', b'#'], [b'z', b'%', b''], [None, b'%', b'!']]:
                record(args, client.bind(args) + client.execute() + client.sync())
        if native:
            for sql in [
                "SELECT 'x' SIMILAR TO '" + 'x' * 4097 + "'",
                """SELECT substring('""" + 'a' * 2000 + """' SIMILAR '%#"b#"%' ESCAPE '#')""",
            ]:
                assert error_code(query(client, sql)) == '54000', sql[:60]
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-similar-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port, native=True)
        finally:
            sq.kill()
        diff = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for pair in diff:
            print(pair)
        assert not diff, len(diff)
        print(len(actual), 'substring and SQL pattern observations matched PostgreSQL')
