"""Use explicit and session encodings for CSV export and import."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_directory import check
from copy_cases import query, error_code
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port, directory):
    results = []
    with closing(NamedClient(port)) as client:
        path = directory / 'encoded.csv'
        check(client, 'CREATE TABLE encoded (v text)')
        for setting, escape in [('LATIN1', '00e9'), ('EUC_JP', '3042')]:
            for explicit in [True, False]:
                if not explicit:
                    check(client, f'SET client_encoding = {setting}')
                opt = f", ENCODING '{setting}'" if explicit else ''
                args = f"'{path}' WITH (FORMAT csv{opt})"
                results.append(check(client, f"COPY (SELECT E'\\u{escape}') TO {args}"))
                results.append(path.read_bytes())
                results.append(check(client, f"COPY encoded FROM {args}"))
                check(client, 'RESET client_encoding')
        check(client, f"COPY (SELECT E'\\u3042') TO '{path}' WITH (FORMAT csv, ENCODING 'UTF8')")
        for explicit in [True, False]:
            if not explicit:
                check(client, 'SET client_encoding TO EUC_JP')
            opt = ", ENCODING 'EUC_JP'" if explicit else ''
            events = query(client, f"COPY encoded FROM '{path}' WITH (FORMAT csv{opt})")
            assert error_code(events) == '22021', events
            error = next(event['fields'] for event in events if event['tag'] == 'E')
            results.append((error['C'], error['M'], error['W']))
            check(client, 'RESET client_encoding')
        results.append(check(client, 'SELECT * FROM encoded ORDER BY v'))
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-roundtrip-') as temp:
        base = Path(temp)
        scratch = base / 'scratch'
        scratch.mkdir()
        pg = reference(base)
        try:
            expected = observe(pg.port, base)
        finally:
            pg.kill()
        db = Server(base / 'store', base, extra=['--copy-scratch-dir', scratch])
        try:
            actual = observe(db.port, scratch)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'CSV encoding round-trip observations matched PostgreSQL')


if __name__ == '__main__':
    main()
