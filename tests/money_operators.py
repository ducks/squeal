"""PostgreSQL money operators, C monetary locale and durable table comparisons."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            meta = [(c["oid"], c["modifier"]) for e in events if e['tag'] == 'T'
                    for c in e['columns']]
            messages = [e['fields']['M'] for e in events if e['tag'] == 'E']
            records.append((sql, code, messages, None if code else meta, rows(events)))

        if not restart:
            check("CREATE TABLE prices (amount money)")
            check("""INSERT INTO prices VALUES ('-92233720368547758.08'),('-1000'),
                ('-9.45'),('0'),('1.01'),('2'),('100'),('110'),('119.11'),('121'),
                ('1000'),('999999999.99'),('92233720368547758.07'),(NULL)""")
            check("INSERT INTO prices VALUES (500),(10001::int8),(1.005::numeric)")
            for ty in ('int2','int4','int8','float4','float8'):
                check(f"SELECT '-1.03'::money / 2::{ty}, 2::{ty} * '4.12'::money")
                check(f"SELECT '0.01'::money / 2::{ty}, '0.03'::money / 2::{ty}")
                check(f"SELECT '3'::money / 0::{ty}", '22012')
                check(f"SELECT '92233720368547758.07'::money * 2::{ty}", '22003')
            check("SELECT '1.23'::money / '3.21'::money")
            check("SELECT '1.23'::money / '0'::money", '22012')
            check("SELECT '1'::money * 'NaN'::float8", '22003')
            check("SELECT '1'::money * 'infinity'::float4", '22003')
            check("SELECT '-92233720368547758.08'::money / (-1)::int8", '22003')
            check("SELECT '92233720368547758.07'::money + '0.01'", '22003')
            check("SELECT '-92233720368547758.08'::money - '0.01'", '22003')
            check("SELECT 9223372036854775807::money", '22003')
            check("SELECT 1.005::numeric::money, (-1.005)::numeric::money")
            check("SELECT '123.45'::money::numeric(6,1), 123::int8::money")
            check("SELECT NULL::money + '1', NULL::money * 2, 2 * NULL::money")
        check("SELECT amount, amount::numeric AS decimal_value, cash_words(amount) FROM prices ORDER BY amount")
        check("""SELECT cashlarger(amount,'1'), cashsmaller(amount,'1'),
              amount < '1', amount > '1', amount = '1' FROM prices ORDER BY amount""")
        check("SELECT amount + '0.01' FROM prices WHERE amount = '2'")
    return records


def main():
    with tempfile.TemporaryDirectory() as root:
        base = Path(root)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
            for a, b in zip(actual, expected, strict=True):
                assert a == b, (a, b)
        finally:
            db.kill()
        db = Server(base / 'native', base)
        try:
            restored = observe(db.port, True)
            assert restored == expected[-len(restored):], restored
        finally:
            db.kill()
        print(len(actual), 'money comparisons and restart passed')


if __name__ == '__main__':
    main()
