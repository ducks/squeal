"""Compare regex.sql expressions, variable captures and zero-width constraints."""
from contextlib import closing
from pathlib import Path
import subprocess
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import PSQL, ROOT, Server
from transaction_timeout_reference import reference


def statements():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/regex.sql'
    lines = [line for line in path.read_text().splitlines() if line and not line.startswith('--')]
    parts = '\n'.join(lines).split(';')
    counted = 0
    for part in parts:
        sql = '\n'.join(line for line in part.splitlines() if not line.strip().startswith('--')).strip()
        if sql:
            counted += 1
            yield sql
    assert counted == 105, counted
    yield r"SELECT regexp_match('aÄÄx','(.)\1'),regexp_match('ababab','^(ab)+$')"
    yield r"SELECT regexp_match('aaab','(a+?)(a*)b'),regexp_match('xx','(x)+')"
    yield r"SELECT regexp_matches('axbaxxb', '(?<=a)x+(?=b)', 'g')"
    yield r"SELECT regexp_match('abc', '(?<=a+)b'), regexp_match('aaa', '(?!a).')"
    yield r"SELECT regexp_replace('aAaa', '(a+)\1', '<\1>', 'gi')"
    yield r"SELECT regexp_instr('ééx', '(?<=é)x'), regexp_substr('ééx','(?<=é)x')"
    yield r"SELECT regexp_count('aβγ', '(?=.)'), regexp_count('aβγ','(?<=.)')"
    yield r"SELECT 'aa' ~ '$()|^\1', 'a' ~ '()$|\1', 'a' ~ 'a()|\1', '' ~ '$()|^\1'"
    yield r"SELECT 'z' ~ '\1', 'a' ~ 'a'"
    yield r"SELECT 'aa' ~ '^(a+)\1$', 'ab' ~ '^(a+)\1$'"
    yield r"SELECT 'A' ~ '\x41', ' ' ~ '\s', '_x' ~ '\m\w+\M'"


    query = "SELECT proname FROM pg_proc WHERE proname ~ '{}' ORDER BY proname"
    yield query.format('^sqpattern')
    for name in ('sqpattern_a', 'sqpattern_aa', 'sqpattern_b', 'xsqpattern_a'):
        yield f"CREATE FUNCTION {name}(integer) RETURNS integer LANGUAGE sql AS 'SELECT $1'"
    for pattern in ('^sqpattern', '^sqpattern_a$', '^sqpattern_a+$', '^sqpattern_(?=a)a$',
                    '^(sqpattern_)(aa|b)$', '^(x)?sqpattern_a$', '^sqpattern_a$|^xsqpattern_a$'):
        yield query.format(pattern)
    yield "DROP FUNCTION sqpattern_a(integer)"
    yield query.format('^sqpattern_a')
    yield "CREATE TABLE indexed_text (label text)"
    yield "INSERT INTO indexed_text VALUES ('a'), ('aa'), ('ab'), ('ab'), ('a.b'), ('áb'), ('é'), ('😄'), (NULL)"
    yield "CREATE INDEX by_label ON indexed_text(label)"
    for pattern in ('^a', '^a$', '^a+b$', r'^a\.', '^á', '^😄', '^(a|á)b$', '^a|é', '^a(?=b)'):
        yield f"SELECT label FROM indexed_text WHERE label ~ '{pattern}' ORDER BY label"


def observe(port):
    result = []
    with closing(NamedClient(port)) as client:
        for sql in statements():
            events = query(client, sql)
            diagnostics = [tuple(e['fields'].get(k) for k in 'CMDHPW')
                           for e in events if e['tag'] == 'E']
            columns = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            result.append((sql, columns if not diagnostics else [], rows(events), diagnostics))
    return result


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-regex-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            regress = ROOT / '.cache/reference/postgresql-18.7/src/test/regress'
            output = subprocess.run(
                [str(PSQL), '-Xaqw', '-h', '127.0.0.1', '-p', str(server.port), '-U', 'tester', '-d', 'postgres'],
                input=(regress / 'sql/regex.sql').read_bytes(), check=True, stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT, timeout=30)
            assert output.stdout == (regress / 'expected/regex.out').read_bytes(), output.stdout
            actual = observe(server.port)
            with closing(NamedClient(server.port)) as client:
                for pattern in ('(?:'*30 + 'x' + ')'*30, '(?<=x)y'):
                    sql = f"SELECT repeat('a',1000) ~ '{pattern}'"
                    assert error_code(query(client, sql)) == '54000', sql
                assert rows(query(client, "SELECT 1")) == [['1']]
        finally:
            server.kill()
        diff = [(a,b) for a,b in zip(expected,actual,strict=True) if a != b]
        for pair in diff[:10]:
            print(pair)
        assert not diff, len(diff)
        print(len(actual), 'regex observations matched PostgreSQL')
