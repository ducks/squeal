"""Compare PostgreSQL noncryptographic hash support functions with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields if not code else [], rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        cases = {
            "hash_range": "int4range(15,28)",
            "hash_multirange": "'{[10,20),[22,28],[16,21)}'::int4multirange",
            "jsonb_hash": """'{"value": [true, 4.25, "tag", null]}'::jsonb""",
            "hashint2": "(-33)::int2",
            "hashint4": "-573",
            "hashint8": "-5000000000",
            "hashoid": "4022338844::oid",
            "hashchar": """'x'::"char" """,
            "hashname": "'example'::name",
            "hashtext": "'PostgreSQL hashing'",
            "hashbpchar": "'trailing  '",
            "hashinet": "'192.168.1.9/25'::inet",
            "hashmacaddr": "'12:34:56:78:9a:bc'::macaddr",
            "hashmacaddr8": "'12:34:56:78:9a:bc:de:f0'::macaddr8",
            "hashoidvector": "'2 14 53'::oidvector",
            "hashfloat4": "'NaN'::float4",
            "hashfloat8": "'-0'::float8",
            "hash_numeric": "'-0.0000470'::numeric",
            "hash_array": "'{2,NULL,4}'::int4[]",
            "time_hash": "'02:15:16.58'::time",
            "timetz_hash": "'02:15:16.58+01'::timetz",
            "timestamp_hash": "'2016-12-07 18:51:37.12'::timestamp",
            "interval_hash": "'2 months 5 days'::interval",
            "uuid_hash": "'10927517-bd55-47f3-8da4-e1e70ea300d8'::uuid",
            "pg_lsn_hash": "'C/1BCDEF'::pg_lsn",
        }
        for name, value in cases.items():
            extended = name + ("_" if "_" in name else "") + "extended"
            for seed in (0, 1, -210465355833):
                check(f"SELECT {name}({value}), {extended}({value},{seed})")
        check("SELECT hash_array('{101}'::varbit[])", "42883")
        check("SELECT hash_array_extended('{101}'::varbit[],2)", "42883")
        check("CREATE TYPE hash_pair AS (id int, name text)")
        check("SELECT hash_record(row(15, 'z')::hash_pair), hash_record_extended(row(15, 'z')::hash_pair,1)")
        check("SELECT hash_aclitem(relacl[1]), hash_aclitem_extended(relacl[1], 1) FROM pg_class WHERE relname = 'pg_class'")
        check("SELECT v, hash_numeric(v) FROM (VALUES (1),(16.5),(3000000000)) t(v)")
        check("SELECT '2015-06-28 15:30:11-03'::timestamp")
        check("SELECT hashtext(NULL), hashtextExtended('x',NULL)")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-hash-functions-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'hash function observations matched PostgreSQL')


if __name__ == '__main__':
    main()
