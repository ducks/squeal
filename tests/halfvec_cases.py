"""Real pgvector differential checks with catalog-relative extension wire OIDs."""
import json
from pathlib import Path
import random
import socket
import struct
import tempfile

import copy_cases
from extended_protocol_reference import Client
from halfvec_reference import reference, rows
from storage import ROOT, Server


def literal(value):
    return "'" + value.replace("'", "''") + "'"


TEXTS = [
    '[1,2,3]', '[-1,-2,-3]', '[1.,2.,3.]', ' [ 1,  2 ,    3  ] ',
    '[1.23456]', '[65519,-65519]', '[1e-8,-1e-8]', '[1e-46,1]',
    '[0,-0,0x1p-24,0x1.ffcp15]', '[1e-100,-1e-100]',
    '[1.00048828125,1.00146484375]', '[+0,-0,0.00006103515625]',
    '[0.0000000298023223876953125,0.0000000894069671630859375]',
    '[\t1\r,\n2\f,\v3 ]',
]
INVALID = [
    '[hello,1]', '[NaN,1]', '[nan(payload)]', '[Infinity,1]', '[-Infinity,1]',
    '[65520,-65520]', '[4e38,1]', '[1,2,3', '[1,2,3]9', '1,2,3', '',
    '[', '[ ', '[,', '[]', '[ ]', '[,]', '[1,]', '[1a]', '[1,,3]', '[1, ,3]',
    '[1]x', '[0x1p9999]', '[1\x00,2]',
]


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    counts = {'exact_conversations': 0, 'catalog_relative_conversations': 0,
              'error_checks': 0, 'phase_gaps': 0, 'planned_metadata_gaps': []}
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        installed = copy_cases.query(clients[1], 'CREATE EXTENSION vector')
        assert copy_cases.error_code(installed) is None, installed
        catalogs = [copy_cases.query(client, "SELECT oid,typinput FROM pg_type WHERE typname='halfvec'")
                    for client in clients]
        assert all(copy_cases.error_code(events) is None for events in catalogs), catalogs
        identities = [rows(events) for events in catalogs]
        assert all(len(value) == 1 for value in identities), identities
        oids = [int(value[0][0]) for value in identities]
        assert all(oid > 0 for oid in oids), oids

        def comparable(events, oid):
            assert copy_cases.error_code(events) is None, events
            output = []
            dynamic = False
            for event in events:
                if event['tag'] == 'T':
                    columns = []
                    for column in event['columns']:
                        column = dict(column)
                        if column['oid'] == oid:
                            assert column['length'] == -1, column
                            column['oid'] = 'halfvec-catalog-oid'
                            dynamic = True
                        columns.append(column)
                    output.append(('T', columns))
                elif event['tag'] == 't':
                    params = ['halfvec-catalog-oid' if value == oid else value
                              for value in event['parameter_oids']]
                    dynamic |= 'halfvec-catalog-oid' in params
                    output.append(('t', params))
                else:
                    output.append((event['tag'], event['body_hex']))
            return output, dynamic

        def compare(call):
            values = [comparable(call(client, oid), oid) for client, oid in zip(clients, oids)]
            assert values[0] == values[1], values
            counts['catalog_relative_conversations' if values[0][1] else 'exact_conversations'] += 1

        def query(sql):
            try:
                compare(lambda client, oid: copy_cases.query(client, sql))
            except AssertionError as error:
                raise AssertionError(f'{sql}\n{error}') from error

        def errors(call):
            values = []
            for client, oid in zip(clients, oids):
                events = call(client, oid)
                failures = [event['fields'] for event in events if event['tag'] == 'E']
                assert len(failures) == 1, events
                values.append(tuple(failures[0].get(key) for key in ('C', 'M', 'D')))
            assert values[0] == values[1], values
            counts['error_checks'] += 1

        def planned_metadata_gap(sql, reference_modifier, column_index=0):
            values = [comparable(copy_cases.query(client, sql), oid)
                      for client, oid in zip(clients, oids)]
            for (events, dynamic), expected in zip(values, (reference_modifier, -1)):
                descriptions = [columns for tag, columns in events if tag == 'T']
                assert dynamic and len(descriptions) == 1, values
                column = descriptions[0][column_index]
                assert column['oid'] == 'halfvec-catalog-oid', column
                assert column['modifier'] == expected, (sql, values)
                # This specific, asserted planner difference earns no metadata parity credit.
                column['modifier'] = 'explicitly-qualified-planner-gap'
            assert values[0] == values[1], (sql, values)
            counts['planned_metadata_gaps'].append({'sql': sql, 'column_index': column_index, 'postgres_modifier': reference_modifier, 'squeal_modifier': -1})

        for value in TEXTS:
            query('SELECT ' + literal(value) + '::halfvec AS value')
        for sql in [
            "SELECT '[1,2]'::text::halfvec,'[1,2]'::varchar::halfvec,'[1,2]'::name::halfvec",
            "SELECT '[1,2]'::halfvec::text,'[1,2]'::halfvec::name,'[1,2]'::halfvec::varchar(3)",
            "SELECT '[1,2]'::public.halfvec(2),NULL::halfvec(3)",
            "SELECT '[-0]'::halfvec='[0]'::halfvec,'[1,2]'::halfvec<'[1,2,0]'::halfvec,'[1,3]'::halfvec>'[1,2,9]'::halfvec",
            "SELECT COALESCE(NULL::halfvec,'[2]'),NULLIF('[0]'::halfvec,'[-0]'::halfvec)",
            "SELECT LEAST('[2]'::halfvec,'[1,9]'::halfvec),GREATEST('[2]'::halfvec,'[1,9]'::halfvec)",
            "SELECT '[2]'::halfvec IN ('[1]'::halfvec,'[2]'::halfvec)",
            "SELECT '[1]'::halfvec(1) IN ('[1,2]'::halfvec(2),'[1]'::halfvec(1))",
            "SELECT COALESCE('[1]'::halfvec(1),'[2]'::halfvec(1))",
            "SELECT CASE WHEN true THEN '[1]'::halfvec(1) ELSE '[2]'::halfvec(1) END",
            "SELECT GREATEST('[1]'::halfvec(1),'[2]'::halfvec(1))",
            "SELECT COALESCE(NULL::halfvec(1),'[1,2]')",
            "SELECT CASE WHEN false THEN NULL::halfvec(1) ELSE '[1,2]' END",
            "SELECT halfvec_in('[1,2]',0,2),halfvec_in(NULL,NULL,NULL)",
            "SELECT pg_input_is_valid('[1]','halfvec'),pg_input_is_valid(NULL,'halfvec'),pg_input_is_valid('[1]',NULL)",
            "SELECT * FROM pg_input_error_info('[1]','halfvec')",
            "SELECT * FROM pg_input_error_info(NULL,'halfvec')",
            "SELECT * FROM pg_input_error_info('[1]',NULL)",
        ]:
            query(sql)
        planned_metadata_gap("SELECT COALESCE(NULL::halfvec(2),'[1]'::halfvec(1))", 1)
        planned_metadata_gap("SELECT COALESCE('[1]'::halfvec(1),NULL)", 1)
        planned_metadata_gap("SELECT CASE WHEN false THEN '[1]'::halfvec(1) ELSE '[1,2]'::halfvec(2) END", 2)
        for value in INVALID:
            if '\x00' not in value:
                errors(lambda client, oid, value=value: copy_cases.query(client, 'SELECT ' + literal(value) + '::halfvec'))
        for sql in [
            "SELECT '[1,2,3]'::halfvec(2)", "SELECT '[1]'::halfvec(0)",
            "SELECT '[1]'::halfvec(16001)", "SELECT '[1]'::halfvec(3,2)",
            "SELECT '[1]'::halfvec(-1)",
            "SELECT halfvec_in('[1,2]',0,3)",
            "SELECT '[1]'::pg_catalog.halfvec",
            "SELECT '[1]'::missing_halfvec_schema.halfvec",
            "SELECT pg_input_is_valid('bad','halfvec')",
            "SELECT pg_input_is_valid('[1]','halfvec(2)')",
            "SELECT * FROM pg_input_error_info('bad','halfvec')",
            "SELECT * FROM pg_input_error_info('[1]','halfvec(2)')",
        ]:
            errors(lambda client, oid, sql=sql: copy_cases.query(client, sql))

        compare(lambda client, oid: client.parse('SELECT $1 AS value', [oid]))
        compare(lambda client, oid: client.describe('S'))
        for value in TEXTS + [None]:
            for output in (0, 1):
                compare(lambda client, oid: client.bind([None if value is None else value.encode()], results=[output]))
                compare(lambda client, oid: client.describe('P'))
                compare(lambda client, oid: client.execute())
                compare(lambda client, oid: client.sync())
        for value in INVALID:
            errors(lambda client, oid: client.bind([value.encode()]))
            compare(lambda client, oid: client.sync())

        # Every finite IEEE binary16 bit pattern, including both signed zeros.
        finite = [bits for bits in range(65536) if bits & 0x7c00 != 0x7c00]
        vectors = [finite[offset:offset + 16000] for offset in range(0, len(finite), 16000)]
        rng = random.Random(1870087)
        vectors += [[rng.choice(finite) for _ in range(rng.randrange(1, 9))] for _ in range(64)]
        for vector in vectors:
            payload = struct.pack('!hh', len(vector), 0) + struct.pack('!' + 'H' * len(vector), *vector)
            for output in (0, 1):
                compare(lambda client, oid: client.bind([payload], [1], [output]))
                compare(lambda client, oid: client.describe('P'))
                compare(lambda client, oid: client.execute())
                compare(lambda client, oid: client.sync())
        invalid_binary = [b'', b'\0', b'\0\1\0', struct.pack('!hh', 0, 0),
                          struct.pack('!hh', -1, 0), struct.pack('!hh', 16001, 0),
                          struct.pack('!hhH', 1, 1, 0), struct.pack('!hhH', 1, -1, 0),
                          struct.pack('!hh', 1, 0) + b'\0',
                          struct.pack('!hhH', 1, 0, 0x7e00), struct.pack('!hhH', 1, 0, 0x7c00),
                          struct.pack('!hhH', 1, 0, 0xfc00), struct.pack('!hhHH', 1, 0, 0x3c00, 0)]
        for payload in invalid_binary:
            errors(lambda client, oid: client.bind([payload], [1]))
            compare(lambda client, oid: client.sync())
        compare(lambda client, oid: client.parse('SELECT $1::halfvec(3) AS value', [oid]))
        compare(lambda client, oid: client.describe('S'))
        compare(lambda client, oid: client.bind([b'[1,2,3]']))
        compare(lambda client, oid: client.describe('P'))
        compare(lambda client, oid: client.execute())
        compare(lambda client, oid: client.sync())
        failures = []
        phases = []
        for client in clients:
            events = client.bind([b'[1,2]'])
            phase = 'Bind'
            if copy_cases.error_code(events) is None:
                events = client.execute()
                phase = 'Execute'
            failure = [event['fields'] for event in events if event['tag'] == 'E']
            assert len(failure) == 1, events
            failures.append(tuple(failure[0].get(key) for key in ('C', 'M', 'D')))
            phases.append(phase)
            client.sync()
        assert failures[0] == failures[1], failures
        counts['error_checks'] += 1
        counts['phase_gaps'] += int(phases[0] != phases[1])

        query("CREATE TABLE halfvec_rows(id int,value halfvec(2) DEFAULT '[1.23456,-0]'::halfvec)")
        query('INSERT INTO halfvec_rows(id) VALUES(1)')
        query("INSERT INTO halfvec_rows VALUES(2,'[2,3]'),(3,NULL),(4,'[1,0]')")
        planned_metadata_gap('SELECT COALESCE(id,NULL),COALESCE(value,NULL) FROM halfvec_rows ORDER BY value,id', 2, 1)
        query('SELECT COALESCE(id,NULL),COALESCE(value,NULL::halfvec(2)) FROM halfvec_rows ORDER BY value,id')
        query('SELECT DISTINCT value::text FROM halfvec_rows ORDER BY value::text')
        query("ALTER TABLE halfvec_rows ALTER value SET DEFAULT '[4,5]'::halfvec")
        query('INSERT INTO halfvec_rows(id) VALUES(5)')
        compare(lambda client, oid: client.parse('INSERT INTO halfvec_rows VALUES($1,$2)', [23, oid]))
        compare(lambda client, oid: client.bind([b'6', b'[6,7]']))
        compare(lambda client, oid: client.execute())
        compare(lambda client, oid: client.sync())
        compare(lambda client, oid: copy_cases.copy(client, 'halfvec_rows', b'7\t[7,8]\n'))
        errors(lambda client, oid: copy_cases.copy(client, 'halfvec_rows', b'8\t[8,9]\n9\t[1]\n'))
        query('SELECT COALESCE(id,NULL),COALESCE(value,NULL::halfvec(2)) FROM halfvec_rows ORDER BY id')
        query('BEGIN')
        query('INSERT INTO halfvec_rows(id) VALUES(8)')
        errors(lambda client, oid: copy_cases.query(client, "INSERT INTO halfvec_rows VALUES(9,'[NaN,0]')"))
        query('ROLLBACK')
        query('SELECT COALESCE(id,NULL),COALESCE(value,NULL::halfvec(2)) FROM halfvec_rows ORDER BY id')
        query('DROP TABLE halfvec_rows')
        query('CREATE TABLE halfvec_typed(id int,unbounded halfvec,bounded halfvec(2))')
        query("INSERT INTO halfvec_typed VALUES(1,'[1]'::halfvec(1),'[2,3]'::halfvec),(2,'[1,2]'::halfvec(2),'[4,5]'::halfvec(2))")
        errors(lambda client, oid: copy_cases.query(client, "INSERT INTO halfvec_typed VALUES(3,'[1]'::halfvec(1),'[1]'::halfvec(1))"))
        query('SELECT COALESCE(id,NULL),COALESCE(unbounded,NULL),COALESCE(bounded,NULL::halfvec(2)) FROM halfvec_typed ORDER BY id')
        query('DROP TABLE halfvec_typed')
        query("CREATE TABLE halfvec_sign(id int,value halfvec DEFAULT '[0]'::halfvec)")
        query('INSERT INTO halfvec_sign(id) VALUES(1)')
        query("ALTER TABLE halfvec_sign ALTER value SET DEFAULT '[-0]'::halfvec")
        query('INSERT INTO halfvec_sign(id) VALUES(2)')
        query('SELECT COALESCE(id,NULL),COALESCE(value,NULL) FROM halfvec_sign ORDER BY id')
        query('DROP TABLE halfvec_sign')
        counts.update(finite_binary_patterns=len(finite), binary_vectors=len(vectors),
                      reference_oid=oids[0], squeal_oid=oids[1], typmod_error_phases=phases)
        print('halfvec:', json.dumps(counts, sort_keys=True), flush=True)
        return counts
    finally:
        for client in clients:
            client.close()


def check_native_scope(port):
    client = Client(port)
    statements = [
        'CREATE EXTENSION vector',
        "SELECT '[1]'::halfvec[]",
        "SELECT '[1]'::halfvec <-> '[2]'::halfvec",
        "SELECT '[1]'::halfvec <#> '[2]'::halfvec",
        "SELECT '[1]'::halfvec <=> '[2]'::halfvec",
    ]
    try:
        for sql in statements:
            events = copy_cases.query(client, sql)
            assert copy_cases.error_code(events) is not None, (sql, events)
            assert rows(copy_cases.query(client, 'SELECT 1')) == [['1']]
        print(f'halfvec native scope: {len(statements)} unsupported statements rejected; no PostgreSQL compatibility credit.', flush=True)
    finally:
        client.close()


def main():
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = None
        try:
            sq = Server(base / 'squeal', base)
            check_protocol(pg.port, sq.port)
            check_native_scope(sq.port)
        finally:
            if sq is not None:
                sq.kill()
            pg.kill()


if __name__ == '__main__':
    main()
