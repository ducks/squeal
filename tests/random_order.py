"""Compare random result metadata, volatility and top-N ordering with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier']) for event in events
                      if event['tag'] == 'T' for c in event['columns']]
            data = rows(events)
            results.append((sql, fields, len(data)))
            return data

        check('CREATE TABLE topics (id int, visible boolean)')
        check('INSERT INTO topics VALUES ' + ','.join(f'({i},true)' for i in range(32))
              + ',(100,false)')
        samples = check('SELECT random() FROM topics ORDER BY random()')
        values = [float(row[0]) for row in samples]
        assert values == sorted(values) and len(set(values)) > 1
        assert all(0 <= float(v) < 1 for row in samples for v in row)
        pairs = check('SELECT random(), pg_catalog.random() AS other FROM topics')
        assert any(a != b for a, b in pairs)
        sql = 'SELECT id FROM topics WHERE visible = TRUE ORDER BY RANDOM() LIMIT 8'
        first, second = check(sql), check(sql)
        for selection in (first, second):
            ids = {int(row[0]) for row in selection}
            assert len(ids) == 8 and ids <= set(range(32))
        assert first != second
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-random-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'random query shapes matched PostgreSQL')


if __name__ == '__main__':
    main()
