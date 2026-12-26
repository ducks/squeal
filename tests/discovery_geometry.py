"""Compare native geometric input and canonical text with PostgreSQL."""
from contextlib import closing
import json
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


GOOD = {
    'point': ['1,2', ' ( -1.25, +2e1 ) ', '(NaN,Infinity)', '(-0,0)', '(.000001,3.141592653589793)'],
    'lseg': ['[(1,2),(3,4)]', '((1,2),(3,4))', '(1,2),(3,4)', '(1,2,3,4)', '1,2,3,4'],
    'box': ['(0,9),(6,1)', '((-10,-9),(0,2))', '(1,2,3,4)', '1,2,3,4', '(NaN,1),(2,Infinity)'],
    'polygon': ['(1,2)', '((0,1),(2,3),(4,5))', '1,2,3,4,5,6', '(1,2),(3,4)'],
    'path': ['[ (1,2), (3,4) ]', '1,2', '(1,2,3,4)', '((1,2),(3,4))', '[1,2,3,4]'],
    'line': ['{1,2,-3.5}', ' (1,2),(3,4)', '[(1,0),(1,3)]', '1,3,4,3',
             '((1,0),(1.0000001,4))', '(0,0),(10,-2)', '(3,-6),(-1,-9)'],
    'circle': ['<(1,2),3>', '((1,2), 3)', '(1,2),3', '1,2,3', '<1,2,NaN>', '(1,2) 0'],
}
BAD = {
    'point': ['(1)', '(1,2,3)', '1,2)', '((1,2))', '(a,0)'],
    'lseg': ['(1,2)', '[(1,2),(3,4)', '1,2,3,4,5'],
    'box': ['[(1,2),(3,4)]', '1,2,3', '((1,2),x)'],
    'polygon': ['[(1,2),(3,4)]', '1,2,3', '()'],
    'path': ['[]', '[1,2,3]', '((1,2),)'],
    'line': ['{0,0,1}', '{1e-8,-1e-8,8}', '1,2,1,2', '[(1,2),(1.0000001,2)]', '{1,2}'],
    'circle': ['<(1,2),-1>', '1,2', '(1,2,3)', '<(1,2),3'],
}


def observe(port):
    results = []
    with closing(Client(port)) as client:
        for ty, good in GOOD.items():
            for value in [*good, *BAD[ty], '', '1,2,3,4 trailing']:
                sql = f"SELECT '{value}'::{ty} AS value"
                events = query(client, sql)
                code = error_code(events)
                assert code == (None if value in good else '22P02'), (sql, events)
                results.append((sql, code, rows(events)))
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-geometry-') as temporary:
        base = Path(temporary)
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
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(json.dumps(dict(comparisons=len(expected), upstream_pass_credit=0)))


if __name__ == '__main__':
    main()
