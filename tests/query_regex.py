"""Compare bounded regexp_replace calls and prepared executions against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql[:300], events[:2])
            results.append((sql, code, rows(events)))

        check(r"SELECT pg_catalog.regexp_replace('''red'':* <-> ''pepper'' <12> ''oil''', '<->|<\d+>', '&', 'g')")
        check("SELECT regexp_replace('aba','a','X'), regexp_replace('a[bb]a','[a].*a','x')")
        check("SELECT regexp_replace(NULL,'a','b','g'), regexp_replace('a',NULL,'b','g'), "
              "regexp_replace('a','a',NULL,'g'), regexp_replace('a','a','b',NULL)")
        check("SELECT regexp_replace('aaa','a','','gcst')")
        check("SELECT regexp_replace('x','*','x','g')", '2201B')
        check("SELECT regexp_replace('x','a','b','z')", '22023')
        check("SELECT regexp_replace(1,'a','b','g')", '42883')
        check("SELECT 'regexp_replace'::regproc", '42725')
        check("SELECT 2285::regproc")
        check("CREATE TABLE probes (seq integer, input varchar, pattern text)")
        inputs = ['', 'a', 'aaa', 'ababa', 'bba', 'cba', '雪é', 'a\nb', '|', '١', '13<-><0><12>']
        patterns = ['', '^', '$', '^$', '.', 'a*', 'a+', 'a?a', 'a.*a', 'a|ab', 'b$|^a',
                    'aa|a+', 'a*|b', '|a', 'a|', '.*', r'\d+', r'\|', r'<->|<\d+>', '[a-c]+', '[^a-z0-9]', '[]-]']
        pairs = [(t, p) for t in inputs for p in patterns]
        for start in range(0, len(pairs), 50):
            check("INSERT INTO probes VALUES " + ','.join(
                f"({i},'{t}','{p}')" for i, (t, p) in enumerate(pairs[start:start+50], start)))
        check("SELECT seq,regexp_replace(input,pattern,'&','g'),regexp_replace(input,pattern,'é','') "
              "FROM probes ORDER BY seq")
        for binary in [False, True]:
            assert error_code(client.parse("SELECT regexp_replace($1,$2,$3,$4)")) is None
            events = client.describe('S')
            assert events[0]['parameter_oids'] == [25]*4, events
            fmt = [int(binary)]
            events += client.bind([b'one <2> two <-> three', rb'<->|<\d+>', b'&', b'g'], fmt, fmt)
            events += client.describe('P')
            events += client.execute()
            assert error_code(events) is None, events
            results.append(('prepared', frames(events)))
            client.sync()
        if native:
            for pattern, replacement, flags, code in [
                ('[[:alpha:]]', 'x', 'g', '0A000'), (r'(a+)\1', r'\&', 'g', '0A000'),
                ('a', 'b', 'x', '0A000'), ('a'*4097, 'b', 'g', '54000'),
            ]:
                sql = f"SELECT regexp_replace('a','{pattern}','{replacement}','{flags}')"
                assert error_code(query(client, sql)) == code, sql
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-query-regex-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            for left, right in zip(expected, observe(sq.port, native=True), strict=True):
                assert left == right, (left, right)
        finally:
            sq.kill()
        print(len(expected), 'regexp_replace observations matched PostgreSQL')
