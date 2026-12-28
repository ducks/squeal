"""Compare regtype resolution, enum order functions and catalog-local identities."""
from contextlib import closing
from pathlib import Path
import struct
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def inspect(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            errors = [tuple(e['fields'].get(k) for k in 'CMDHP') for e in events if e['tag'] == 'E']
            records.append((sql, fields if not errors else [], rows(events), errors))
            return rows(events)

        if not restart:
            check("CREATE TYPE rainbow AS ENUM ('red','orange','yellow','green','blue','purple')")
            check("CREATE TYPE empty AS ENUM ()")
            check("""CREATE TYPE "Mixed.Type" AS ENUM ('z','a,b','null','a b')""")
            check("CREATE TABLE ids (id regtype, labels rainbow[])")
            check("INSERT INTO ids VALUES ('rainbow', '{red,green}'), ('int4', NULL)")
        ids = {}
        for name in ('rainbow', '_rainbow', 'empty', '_empty', 'Mixed.Type', '_Mixed.Type'):
            oid, = rows(query(client, f"SELECT oid FROM pg_type WHERE typname = '{name}'"))[0]
            assert int(oid) >= 16384
            ids[int(oid)] = name
        assert len(ids) == 6
        by_name = {name: oid for oid, name in ids.items()}
        binary = (struct.pack('!iiIii', 1, 0, by_name['rainbow'], 2, 1)
                  + struct.pack('!i', 3) + b'red' + struct.pack('!i', 5) + b'green')
        for fmt, value in [(0, b'{red,green}'), (1, binary)]:
            assert not error_code(client.parse('SELECT $1', [by_name['_rainbow']]))
            events = client.bind([value], [fmt], [1])
            assert not error_code(events), events
            events = client.execute()
            assert [e['value_hex'] for e in events if e['tag'] == 'D'] == [[binary.hex()]], events
            client.sync()
        check('SELECT id, id::text, labels FROM ids ORDER BY id::text')
        check("SELECT count(*) FROM pg_enum WHERE enumtypid='rainbow'::regtype")
        check("SELECT enumlabel, enumsortorder FROM pg_enum WHERE enumtypid='rainbow'::regtype ORDER BY 2")
        check("SELECT enumlabel FROM pg_enum WHERE enumtypid='rainbow'::regtype ORDER BY enumlabel::rainbow")
        check("SELECT oid::regtype, typelem::regtype FROM pg_type WHERE oid='rainbow[]'::regtype")
        check("SELECT 'rainbow'::regtype, 'public.rainbow'::regtype::text, 'rainbow[]'::regtype")
        check("""SELECT '"Mixed.Type"'::regtype, '"Mixed.Type"[]'::regtype""")
        check("SELECT min(enumlabel::rainbow), max(enumlabel::rainbow) FROM pg_enum WHERE enumtypid='rainbow'::regtype")
        check("SELECT enum_first(NULL::rainbow), enum_last('green'::rainbow)")
        for args in ["NULL::rainbow", "'orange'::rainbow,'green'::rainbow", "NULL,'green'::rainbow",
                     "'orange'::rainbow,NULL", "NULL::rainbow,NULL", "'blue'::rainbow,'red'::rainbow",
                     "'red'::rainbow,'red'::rainbow", 'NULL::"Mixed.Type"', 'NULL::empty']:
            check(f"SELECT enum_range({args})")
        check("SELECT '{red,green,blue}'::rainbow[]")
        check("SELECT ('{red,green,blue}'::rainbow[])[2]")
        check("SELECT 'red' = ANY ('{red,green,blue}'::rainbow[])")
        check("SELECT 'red' = ALL ('{red,green,blue}'::rainbow[])")
        check("SELECT enum_first(NULL::empty)", '55000')
        check("SELECT enum_last(NULL::empty)", '55000')
        check("SELECT enum_range(NULL)", '42883')
        check("SELECT enum_range(NULL::rainbow,NULL::empty)", '42883')
        check("SELECT enum_last(1)", '42883')
        check("SELECT 'no_such_enum'::regtype", '42704')
        check("SELECT 'nowhere.rainbow'::regtype", '3F000')
        for name in ['-', '0', '23', '4294967295', 'pg_catalog.int4', 'integer', 'integer[]',
                     'character(8)', 'numeric(10,3)', 'boolean', 'text[]', 'varchar(3)', 'timestamp',
                     'time with time zone', 'regtype', 'unknown', '"char"', 'void', 'record']:
            check(f"SELECT '{name}'::regtype, '{name}'::regtype::oid")
        check("SELECT 23::regtype::int4, (-1)::regtype::int8, 0::oid::regtype, NULL::regtype")
        check("SELECT regtypein('int4'), format_type('int8'::regtype, NULL)")
        check("SET search_path TO ''")
        check("SELECT 'public.rainbow'::regtype, 'public.rainbow[]'::regtype")
        check("SELECT 'rainbow'::regtype", '42704')
        check("SET search_path TO public")
        for fmt, value in [(0,b'rainbow'), (1,struct.pack('!I',23))]:
            assert not error_code(client.parse('SELECT $1::regtype', [2206]))
            assert not error_code(client.bind([value], [fmt], [fmt]))
            events=client.execute()
            assert not error_code(events)
            records.append([e['value_hex'] for e in events if e['tag']=='D'])
            client.sync()
    return records, ids


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-regtype-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected, pg_ids = inspect(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual, native_ids = inspect(db.port)
        finally:
            db.kill()
        for records, ids in [(expected, pg_ids), (actual, native_ids)]:
            for record in records:
                if isinstance(record, tuple):
                    record[1][:] = [(name, ids.get(oid, oid), length, modifier)
                                    for name, oid, length, modifier in record[1]]
        differences = [(a, b) for a,b in zip(expected,actual,strict=True) if a != b]
        assert not differences, differences
        db = Server(base / 'native', base)
        try:
            restored, restored_ids = inspect(db.port, True)
            assert restored_ids == native_ids
            for record in restored:
                if isinstance(record, tuple):
                    record[1][:] = [(name, native_ids.get(oid, oid), length, modifier)
                                    for name, oid, length, modifier in record[1]]
            assert restored == actual[5:]
        finally:
            db.kill()
        print(len(actual), 'regtype/enum comparisons, catalog-relative identities and restart passed')


if __name__ == '__main__':
    main()
