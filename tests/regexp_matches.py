"""Compare regex capture and split functions with pinned PostgreSQL."""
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
    block = source.split('-- return all matches from regexp')[1].split('-- change NULL-display back')[0]
    upstream = [s for s in block.splitlines() if s.startswith('SELECT ')]
    assert len(upstream) == 35, len(upstream)
    yield from upstream
    yield "SELECT regexp_match('aaa', 'b'), regexp_match('é😀', '(.)(.)')"
    yield "SELECT regexp_match('foo', '(f)(o+)(bar)?()'), regexp_match('ab', '(?:a)(b)')"
    yield "SELECT regexp_match('foo', 'bar|(foo)'), regexp_match('a', '((b)|(a))')"
    yield "SELECT regexp_match('a', '(a)', 'g')"
    yield "SELECT regexp_match('a', '(a)', 'z')"
    yield "SELECT regexp_match('ab', '(a){4,3}')"
    yield "SELECT regexp_match('ab', 'a{5,2}')"
    yield "SELECT regexp_match('ab', 'a{256}')"
    yield "SELECT regexp_match('ab', 'a{1,1}')"
    yield "SELECT regexp_match(NULL,'x'),regexp_match('a',NULL),regexp_split_to_array('a','x',NULL)"
    yield "SELECT regexp_matches('ab',NULL,'g')"
    yield "SELECT regexp_matches('aaa', '(a)(b)?', 'g') AS result"
    yield "SELECT regexp_matches('😀aé', '', 'g')"
    yield "SELECT * FROM regexp_matches('foo FOo', '(f)(o+)', 'gi') AS m(parts)"
    yield "SELECT * FROM regexp_matches('ab', 'x') AS m"
    yield "SELECT regexp_split_to_table(NULL, ',')"
    yield "SELECT regexp_split_to_table('a,b,,c,', ',') AS field"
    yield "SELECT regexp_split_to_array('a,,b,', '(,)'),regexp_split_to_array('漢字é😀','(?:)')"
    yield "SELECT regexp_split_to_array('aaa','a*'),regexp_split_to_array('','')"
    yield "SELECT regexp_split_to_array(' abc   ', ' *'),regexp_split_to_array('abc','^|$')"
    yield "CREATE TABLE search_input(id int, s text, p text)"
    yield "INSERT INTO search_input VALUES (1,'ab,ba','(b)'),(2,'x','()'),(3,'az','z'),(4,NULL,'x')"
    yield "SELECT id,regexp_match(s,p),regexp_split_to_array(s,p) FROM search_input ORDER BY id"
    yield "SELECT id,m FROM search_input, LATERAL regexp_matches(s,p,'g') AS m ORDER BY id"
    yield "SELECT id,f FROM search_input, regexp_split_to_table(s,p) AS t(f) ORDER BY id,f"
    inputs = ['', 'a', 'aa', 'aba', 'bbb', 'b a ', '漢éa', '😀,a', 'a\nb', 'NULL']
    patterns = ['(.)', 'a*', '(a)?(b)?', '(b)|(a)', '(a*)b', '((a)?b)?',
                '()', '(?:a|b)', 'a|ab', r'\s*', '^|$', '(.+)', '(.*)']
    pairs = [(s,p) for s in inputs for p in patterns]
    yield "DELETE FROM search_input"
    for start in range(0,len(pairs),40):
        yield "INSERT INTO search_input VALUES " + ','.join(
            f"({i},'{s}','{p}')" for i,(s,p) in enumerate(pairs[start:start+40],start))
    yield "SELECT id,regexp_match(s,p),regexp_split_to_array(s,p) FROM search_input ORDER BY id"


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
        for name, tail in [
            ('regexp_match', [b'i']), ('regexp_matches', [b'gi']),
            ('regexp_split_to_array', []), ('regexp_split_to_table', [b'i']),
        ]:
            values = [b'aaXAA', b'(a+)', *tail]
            args = ','.join(f'${i}' for i in range(1, len(values)+1))
            sql = f'SELECT {name}({args})'
            events = client.parse(sql)
            assert not error_code(events), events
            record(sql, events + client.describe('S'))
            record(values, client.bind(values) + client.execute() + client.sync())
        if native:
            for sql in [
                "SELECT regexp_match('a','" + '()'*13 + "')",
                "SELECT regexp_matches(repeat('a',10000),'','g')",
                "SELECT regexp_split_to_array(repeat('a',10001),'')",
            ]:
                assert error_code(query(client, sql)) == '54000', sql
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-regexp-') as tmp:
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
        print(len(actual), 'capture and split observations matched PostgreSQL')
