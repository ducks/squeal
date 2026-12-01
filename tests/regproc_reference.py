"""PostgreSQL-only evidence for the pending regproc type, not Squeal passes."""
from extended_protocol_reference import Client
from settings_reference import main


QUERIES = [
    "SELECT oid, proname, proargtypes::text, prorettype::regtype::text FROM pg_proc WHERE oid IN (60, 84, 6210, 6211) ORDER BY oid",
    "SELECT '-'::regproc, '0'::regproc, '60'::regproc, '84'::regproc, '4294967295'::regproc",
    "SELECT 'booleq'::regproc::oid, 'BOOLNE'::regproc::oid, 'pg_catalog.booleq'::regproc::oid",
    'SELECT \'"pg_catalog"."booleq"\'::regproc::oid',
    "SELECT ' booleq '::regproc::oid",
    "SELECT '060'::regproc::oid",
    "SELECT '08'::regproc",
    "SELECT '+60'::regproc",
    "SELECT '-1'::regproc",
    "SELECT ' 60 '::regproc",
    "SELECT '0x3c'::regproc",
    "SELECT '4294967296'::regproc",
    "SELECT ''::regproc",
    "SELECT 'pg_catalog.'::regproc",
    'SELECT \'"BOOLNE"\'::regproc',
    "SELECT 'no_such_proc'::regproc",
    "SELECT 'no_such_schema.booleq'::regproc",
    "SELECT 'public.booleq'::regproc",
    "SELECT 'abs'::regproc",
    "SELECT 'booleq(boolean,boolean)'::regproc",
    "SELECT (-1)::int::regproc, (-1)::bigint::regproc",
    "SELECT (-1)::int::regproc, 4294967295::bigint::regproc",
    "SELECT '4000000000'::regproc",
    "SELECT '4294967295'::regproc::int, '4294967295'::regproc::bigint",
    "SELECT true::regproc",
    "SELECT NULL::bool::regproc",
    "SELECT 'booleq'::regproc::text, 'booleq'::regproc::name",
    "SELECT 'booleq'::regproc = 60, 'booleq'::regproc = 60::oid",
    "SELECT COALESCE(NULL::regproc, 60::oid), COALESCE(NULL::oid, 'booleq'::regproc)",
    "SELECT NULLIF('booleq'::regproc, 60::oid), 'booleq'::regproc IN (60::oid, 84::oid)",
    "SELECT 'booleq'::regproc < 'boolne'::regproc",
]


def run(port):
    client = Client(port)
    try:
        cases = []
        for sql in QUERIES:
            client.send('Q', sql.encode() + b'\0')
            events = client.read_until({'Z'})
            rows = [[None if v is None else bytes.fromhex(v).decode()
                     for v in e['value_hex']] for e in events if e['tag'] == 'D']
            cases.append({'sql': sql, 'rows': rows,
                          'columns': [e['columns'] for e in events if e['tag'] == 'T'],
                          'errors': [e['fields'] for e in events if e['tag'] == 'E']})
        assert cases[0]['rows'] == [
            ['60', 'booleq', '16 16', 'boolean'],
            ['84', 'boolne', '16 16', 'boolean'],
            ['6210', 'pg_input_is_valid', '25 25', 'boolean'],
            ['6211', 'pg_input_error_info', '25 25', 'record'],
        ]
        return {'engine': 'reference', 'server_version': 180007,
                'squeal_qualified': False, 'cases': cases}
    finally:
        client.close()


if __name__ == '__main__':
    main(run)
