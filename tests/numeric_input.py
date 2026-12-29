"""Check numeric input on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                fields = next(e['fields'] for e in events if e['tag'] == 'E')
                results.append((sql, code, fields['M'], fields.get('P'), events[-1]['status']))
            else:
                results.append((sql, frames(events)))

        source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/numeric.sql'
        sql = source.read_text()
        section = sql[sql.index('CREATE TABLE num_input_test'):sql.index('SELECT * FROM num_input_test;')]
        check("CREATE TABLE num_input_test (n1 numeric)")
        good, bad = section.split('-- bad inputs')
        for block, code in ((good, None), (bad, "22P02")):
            inserts = re.findall(r"^INSERT INTO num_input_test.*?;", block, re.M)
            assert inserts
            for statement in inserts:
                check(statement, code)
        check("SELECT n1::text FROM num_input_test")
        check("CREATE TABLE bounded (v numeric(4,4))")
        check("INSERT INTO bounded VALUES ('x')", "22P02")
        check("INSERT INTO bounded VALUES ('0.99995')", "22003")
        for text in ("0x", "0b_", "0o__1", "0x+1", "0x_+1", "-_2", "1_e3", "9e+_3", "._1", "0B1.0", "0xＦ"):
            check(f"SELECT '{text}'::numeric", "22P02")
        for text in ("+0X_0", "-0b_1_1", "0o_7_6", "0x1e10", "-1_2.3_4e-0_1", "0x" + "f" * 512):
            check(f"SELECT '{text}'::numeric")
        check("SELECT '0x_ff'::numeric(6,2), '0b_11'::numeric(4,1)")
        check("SELECT pg_input_is_valid('0x_ff','numeric'), pg_input_is_valid('1._0','numeric')")
        check("SELECT round((1.5 * 10 ^ i)::numeric, -i), round((2.5 * 10 ^ i)::numeric, -i) "
              "FROM generate_series(-5,5) AS t(i)")
        check("SELECT '123.455'::float8::numeric(6,2), NULL::float4::numeric")
        for value in ("0", "-0", "0.1", "-0.00000001234", "999999.5", "1.2345678901234567",
                      "1e30", "1e-30", "NaN", "Infinity", "-Infinity"):
            check(f"SELECT '{value}'::float4::numeric, '{value}'::float8::numeric")
        for value in ("1.7976931348623157e308", "2.2250738585072014e-308"):
            check(f"SELECT '{value}'::float8::numeric")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'numeric input checks matched PostgreSQL')
