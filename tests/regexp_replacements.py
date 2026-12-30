"""Compare captures, replacement escapes and extended regexp_replace calls."""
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
    block = source.split('-- Test backslash escapes in regexp_replace')[1].split('--  regexp_count tests')[0]
    upstream = [s for s in block.splitlines() if s.startswith('SELECT ')]
    assert len(upstream) == 20, len(upstream)
    yield from upstream
    yield r"SELECT regexp_replace('aa','(a+)\1','x','g')"
    yield r"SELECT regexp_replace('aaa', '(a)', '<\1>\&\\\9\Y\', 'g')"
    yield r"SELECT regexp_replace('étéé', '(.)\1', '[\1]', 'g')"
    yield r"SELECT regexp_replace('aAäÄ', '(.)\1', '(\1:\&)', 'gi')"
    yield r"SELECT regexp_replace('abab abx abca', '(..)\1', '!\1!', 'g')"
    yield r"SELECT regexp_replace('12a12 34a56', '(\d{2})a\1', '!\1!', 'g')"
    yield r"SELECT regexp_replace('abbbc ax', '((a)(b+))c', '\3\2[\1]', 'g')"
    yield r"SELECT regexp_replace('ab ac', 'a(b)?', 'X\1Y', 'g')"
    yield r"SELECT regexp_replace('ababc', '(a)|(ab)', '\2:\1', 'g')"
    yield r"SELECT regexp_replace('aab', '(a*)(a*)', '\1:\2', 'g')"
    yield r"SELECT regexp_replace('aaa', 'a*', '<\&>', 'g')"
    yield r"SELECT regexp_replace('abc', '^|$', '\&!', 'g')"
    yield r"SELECT regexp_replace('ab', '', 'X\\Y', 'g')"
    yield r"SELECT regexp_replace('', '', 'Z\&\1', 'g')"
    yield r"SELECT regexp_replace('Xxx', 'x', 'Y', 'gic'), regexp_replace('xAaX', '[^x]', '-', 'gi')"
    yield r"SELECT regexp_replace('Xxx', 'x', 'Y', 'gci')"
    yield r"SELECT regexp_replace('aabbaa', '(a)\1', '(\1)', 2, 0)"
    yield r"SELECT regexp_replace('é😀a😀b', '😀', '#', 3, 1)"
    yield r"SELECT regexp_replace('aaaaa', 'aa', 'X', 1, 2)"
    yield r"SELECT regexp_replace('aaaaa', 'aa', 'X', 1, 3)"
    yield r"SELECT regexp_replace('abc', '^|$', 'X', 2, 0), regexp_replace('abc', '', 'X', 4)"
    yield r"SELECT regexp_replace('abc', 'abc', 'X', 999999)"
    yield r"SELECT regexp_replace('a', 'a', 'b', NULL::int), regexp_replace('a', 'a', 'b', 1, NULL)"
    yield r"SELECT regexp_replace('a', 'a', 'b', 1, 0, NULL)"
    yield r"SELECT regexp_replace('a', 'a', 'b', 0)"
    yield r"SELECT regexp_replace('a', 'a', 'b', '1g')"
    yield r"SELECT regexp_replace('a', 'a', 'b', 1, 0, '1')"
    yield "CREATE TABLE replacements(id int, s text, p text, r text)"
    yield r"INSERT INTO replacements VALUES (1,'fooobbar','(.)\1','\1'),(2,'AB12','([A-Z]{2})(\d+)','\2\1'),(3,NULL,'x','y')"
    yield "SELECT regexp_replace(s,p,r,'g') FROM replacements ORDER BY id"
    inputs = ['', 'abc', 'aa', 'aaaa', 'aaabbb', 'bbba', 'aabb', 'abaabb',
              'aAAbb', 'éé漢漢漢', '21a21', '123321', 'a\nb', '   ab   ']
    patterns = [r'(.)\1', r'(..)\1', r'(\d{2})a\1', r'(\s+)', r'([a-c]{2})',
                r'^(a*)(b*)', r'(a)?(b)?', r'((ab)?a)', r'(.?)(.)',
                r'(a+)(b+)', r'(a)|(ab)', r'(.+)(.*)$', r'(a*)(a+)',
                r'(.)\1\1', r'(a?)(a*)', r'((a)?b)?']
    yield 'DELETE FROM replacements'
    pairs = [(s,p) for s in inputs for p in patterns]
    for start in range(0, len(pairs), 40):
        yield 'INSERT INTO replacements VALUES ' + ','.join(
            rf"({i},'{s}','{p}','[\1|\2|\3|\&]')"
            for i,(s,p) in enumerate(pairs[start:start+40], start))
    yield ("SELECT id,regexp_replace(s,p,r,'g'),regexp_replace(s,p,r,1,2,'i') "
           "FROM replacements ORDER BY id")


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
        for tail, parameters in [
            (',$4', [b'g']), (',$4::int', [b'2']),
            (',$4,$5', [b'1', b'0']), (',$4,$5,$6', [b'1', b'2', b'i']),
        ]:
            sql = f'SELECT regexp_replace($1,$2,$3{tail})'
            events = client.parse(sql)
            assert not error_code(events), events
            record(sql, events + client.describe('S'))
            values = [b'foofooxX', rb'(.)\1', rb'>\1<', *parameters]
            record(values, client.bind(values) + client.execute() + client.sync())
        if native:
            for pattern, code in [('a{255}' * 20, '54000')]:
                sql = f"SELECT regexp_replace('aa','{pattern}','x','g')"
                assert error_code(query(client, sql)) == code, sql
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
        print(len(actual), 'regexp_replace observations matched PostgreSQL')
