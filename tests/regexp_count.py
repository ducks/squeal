"""Compare scalar regex search functions with pinned PostgreSQL."""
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
    block = source.split('--  regexp_count tests')[1].split('-- set so we can tell NULL')[0]
    upstream = [s for s in block.splitlines() if s.startswith('SELECT ')]
    assert len(upstream) == 57, len(upstream)
    yield from upstream
    yield "SELECT regexp_count('aéa', ''), regexp_count('aa', 'a*'), regexp_count('', '')"
    yield "SELECT regexp_count('é😀abcabc', 'abc', 4), regexp_count('aaaaa','aa')"
    yield "SELECT regexp_count('ab','^',2), regexp_count('ab','$',3), regexp_count('ab','$',4)"
    yield "SELECT regexp_instr('é😀3é😀4', '😀(.)', 1, 2, 1, '', 1)"
    yield "SELECT regexp_substr('X', '(x)', 1, 1, 'i', 1), regexp_substr('a', '()a', 1, 1, '', 1)"
    yield "SELECT regexp_instr('b', '(a)?b', 1, 1, 0, '', 1), regexp_instr('b', '()b', 1, 1, 0, '', 1)"
    yield "SELECT regexp_substr('abcdef', '(a)|(b)(c)', 1, 2, '', 3)"
    yield "SELECT regexp_substr('abcdefghij', '(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)', 1, 1, '', 10)"
    yield "SELECT regexp_substr('Stephen','^Ste(v|ph)en$',1,1,'',1)"
    yield "SELECT regexp_substr('ab', '((z)|(ab)|(d))', 1, 1, '', 3)"
    yield "SELECT regexp_substr('a', '((x)|(a))', 1, 1, '', 2)"
    yield "SELECT regexp_substr('abc', '(a|ab|abc)', 1, 1, '', 1)"
    yield "SELECT regexp_like('a bc', 'a [ ] b # comment\n c', 'x')"
    for flag in ['m','p','w','n','s','ns','sn']:
        yield (f"SELECT regexp_like('a\nb','a[^c]b','{flag}'), "
               f"regexp_count('a\nb','^|$',1,'{flag}')")
    yield r"SELECT regexp_replace('Stephen Steven', 'Ste(v|ph)en', '<\1>', 'g')"
    yield "SELECT regexp_like(NULL,'x'),regexp_count('abc',NULL),regexp_substr('a','a',1,NULL)"
    yield "SELECT regexp_count('abc','abc',1,'g')"
    yield "SELECT regexp_like('abc','abc','z')"
    yield "SELECT chr(128512), chr(233), chr(1114111), chr(NULL)"
    for code in [-1,0,55296,1114112]:
        yield f"SELECT chr({code})"
    yield "CREATE TABLE searches(id int,s text,p text)"
    yield "INSERT INTO searches VALUES (1,'aa','(a)'), (2,'éb','(a|é)b'), (3,NULL,'x'), (4,'x',NULL)"
    yield ("SELECT regexp_count(s,p), regexp_like(s,p), regexp_instr(s,p,1,1,1), "
           "regexp_substr(s,p,1,1,'',1) FROM searches ORDER BY id")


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
            ('regexp_like', [b'i']), ('regexp_count', [b'1', b'i']),
            ('regexp_instr', [b'1', b'2', b'1', b'i', b'1']),
            ('regexp_substr', [b'1', b'2', b'i', b'1']),
        ]:
            values = [b'aaXAA', b'(a+)', *tail]
            args = ','.join(f'${i}' for i in range(1, len(values)+1))
            sql = f'SELECT {name}({args})'
            events = client.parse(sql)
            assert not error_code(events), events
            record(sql, events + client.describe('S'))
            record(values, client.bind(values) + client.execute() + client.sync())
        if native:
            for pattern, code in [(r'(a+)\1', '0A000'), ('(a$|b)', '0A000'),
                                  ('a{255}' * 20, '54000')]:
                sql = f"SELECT regexp_count('aa','{pattern}')"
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
        print(len(actual), 'scalar regex observations matched PostgreSQL')
