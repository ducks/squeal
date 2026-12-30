"""Compare PostgreSQL column hints and byte-bounded JSON error context."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    script = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/encoding.sql'
    ending = script.read_text().split('-- Levenshtein distance metric:')[1]
    upstream = [line for line in ending.splitlines() if line.startswith('SELECT ')]
    assert len(upstream) == 2
    yield upstream[0], '42703'
    yield upstream[1], '22P02'
    for name in ['cord', 'coörd', 'cost', 'cover', '雪雪', 'a', 'misleading',
                 'cords', 'road', 'curd', '"cord🙂"', 'x.cörd']:
        yield f'SELECT {name} FROM (SELECT 1,2,3,4) AS x(card,core,cold,雪)', '42703'
    for name in ['colum', 'colummn', 'colümn', 'col🙂m🌈', 'c']:
        yield f'SELECT "{name}_abc" FROM (SELECT 1) AS t(column_abc)', '42703'
    yield 'SELECT cort FROM (SELECT 1,2) AS v(cord,core)', '42703'
    yield 'SELECT real_name FROM (SELECT 1,2,3,4) AS v(raaa_name,rbba_name,rccc_name,rela_name)', '42703'
    yield 'SELECT mis FROM (SELECT 1,2,3,4) AS v(mad,mat,map,mix)', '42703'
    yield 'SELECT a FROM (SELECT 1) AS v(b)', '42703'
    yield 'SELECT 誤 FROM (SELECT 1) AS v(字)', '42703'
    for ch in ['w', '§', '雪', '🙂']:
        for length in [1, 12, 13, 17, 24, 25, 26, 29, 49, 50, 52, 53, 60]:
            yield f"SELECT repeat('{ch}', {length})::json", '22P02'
    for text in ['[12xyz, 2]', '1.2e+', '[\n 雪雪\n]', '{"x":§abc}', '[\n\n'+'🙂'*30+', 1]']:
        yield f"SELECT '{text}'::text::json", '22P02'


def observe(port):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for sql, expected_code in statements():
            events = query(client, sql)
            assert error_code(events) == expected_code, (sql, events)
            error, = [e['fields'] for e in events if e['tag'] == 'E']
            results.append((sql, tuple(error.get(k) for k in 'SCMPDHW')))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-unicode-diagnostics-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        diff = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        assert not diff, diff[:6]
        print(len(actual), 'missing-column and JSON errors matched PostgreSQL')
