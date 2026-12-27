"""Compare assignment error positions and soft input diagnostics with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            errors = [tuple(e['fields'].get(k) for k in ('C', 'M', 'P', 'D', 'H'))
                      for e in events if e['tag'] == 'E']
            records.append((sql, errors, rows(events)))

        for ty, invalid, overflow in [
            ('oid', '01XYZ', '4294967296'),
            ('oidvector', '01 01XYZ', '01 9999999999'),
            ('int2vector', '01 01XYZ', '01 32768'),
            ('smallint', '1.5', '32768'),
            ('integer', '1X', '2147483648'),
            ('bigint', '-', '9223372036854775808'),
        ]:
            check(f'CREATE TABLE inputs (label text, value {ty})')
            for value, code in [(invalid, '22P02'), (overflow, '22003')]:
                check(f"INSERT INTO inputs VALUES ('café','1'), ('two','{value}')", code)
                check(f"INSERT INTO inputs(value) VALUES ('{value}')", code)
                check(f"SELECT pg_input_is_valid('{value}', '{ty}')")
                check(f"SELECT * FROM pg_input_error_info('{value}', '{ty}')")
            check(f"SELECT pg_input_is_valid(' 1 ', '{ty}')")
            check('SELECT * FROM inputs')
            check('DROP TABLE inputs')
        check("SELECT pg_input_is_valid(' 1 2  4 ', 'oidvector')")
        check("SELECT * FROM pg_input_error_info(' 1 2  4 ', 'oidvector')")
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-oid-input-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'OID and integer input observations matched PostgreSQL')


if __name__ == '__main__':
    main()
