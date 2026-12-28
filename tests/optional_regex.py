"""Compare optional regex groups, predicates and replacements with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference

PLATFORM = 'p(ower)?pc64[^,]*-linux'
TEXTS = [
    'PostgreSQL 18.7 on powerpc64le-unknown-linux-gnu, compiled by gcc',
    'PostgreSQL 18.7 on ppc64-linux-gnu, compiled by gcc',
    'PostgreSQL 18.7 on x86_64-pc-linux-gnu',
    'powerpc64-apple-darwin, x86-linux',
    'pwerpc64-linux', 'ppc64-linux', 'powerpc64-linux', 'ppc64\n-linux',
    '', 'a', 'aa', 'ab', 'ac', 'abc', 'abbc', 'abbccc', 'bc', 'c',
    'ababc', 'é雪', 'éé雪', 'xy12z', 'xz', 'x123z', 'a(b)c', '(a)', 'aaaaab',
]
PATTERNS = [
    PLATFORM, '^a(b)?c$', '^(ab)?c$', '^((a)?b)?c$', '^(a(b)?c)?$', '^(a)?(bc)?$',
    '(aa)?a', '(ab*)?c', '(ab+)?c', '(ab?)?c', '(a)?a*', '(a)?$', '^(é+)?雪$',
    r'^x(y\d+)?z$', r'a(\(b\))?c', '([a-c]+)?c', '(a(b+)?c)?', '()?', '([()])?a',
]


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:2])
            results.append((sql, code, rows(events)))

        check("SELECT NULL ~ '(a)?', 'x' !~ NULL, regexp_replace(NULL,'(a)?','x','g')")
        for pattern in ['(ab', 'abc)', '(ab)?(', '(ab)?[c', '(ab)?*', '(ab)?+']:
            check(f"SELECT 'abc' ~ '{pattern}'", '2201B')
        check("CREATE TABLE samples (id integer, t text, p text)")
        pairs = [(t, p) for t in TEXTS for p in PATTERNS]
        for i in range(0, len(pairs), 50):
            check("INSERT INTO samples VALUES " + ','.join(
                f"({n},'{t}','{p}')" for n, (t, p) in enumerate(pairs[i:i+50], i)))
        for offset in range(0, len(pairs), 50):
            check("SELECT id,t ~ p,t !~ p,t::name ~ p,regexp_replace(t,p,'#','g'),"
                  f"regexp_replace(t,p,'#','') FROM samples ORDER BY id LIMIT 50 OFFSET {offset}")
        check("SELECT regexp_replace('ababcab', '(ab)?a|ab', '!', 'g')")
        for fmt in [0, 1]:
            assert error_code(client.parse("SELECT $1 ~ $2, $1 !~ $2")) is None
            events = client.describe('S')
            events += client.bind([TEXTS[0].encode(), PLATFORM.encode()], [fmt], [fmt])
            events += client.describe('P')
            events += client.execute()
            assert not error_code(events), events
            results.append(('prepared', frames(events)))
            client.sync()
        if native:
            for pattern in ['(ab)+', '(ab)*', '(ab)??', '(a|b)?', '(?=ab)?', r'(ab)?\1']:
                assert error_code(query(client, f"SELECT 'abc' ~ '{pattern}'")) == '0A000', pattern
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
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
        for left, right in zip(expected, actual, strict=True):
            if left != right:
                for x, y in zip(left[-1], right[-1], strict=True):
                    assert x == y, (x, y)
                raise AssertionError((left, right))
        print(len(TEXTS) * len(PATTERNS), 'optional regex pairs matched PostgreSQL')
