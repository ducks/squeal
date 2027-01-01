"""Real catalog comparisons restricted to Squeal's implemented type inventory."""
import socket
from extended_protocol_reference import Client


OIDS = '16, 18, 19, 20, 23, 24, 25, 26, 2275'
SCALAR_AND_ARRAY_OIDS = (
    '22, 30, 1006, 1013, 142, 143, 600, 601, 602, 603, 604, 628, 629, 650, 651, 718, 719, 774, 775, 790, '
    '791, 829, 1014, 1017, 1018, 1019, 1020, 1027, 1040, 1042, 1083, 1183, 1186, 1187, 1266, 2202, 2203, 2204, 2206, 3734, 3769, 4096, 4191, 6150, 6151, 6157'
)
NAMES = "'bool', 'char', 'name', 'int8', 'int4', 'regproc', 'text', 'oid', 'cstring'"
FIELDS = 't.oid, t.typname, t.typelem, t.typdelim, t.typinput, t.typtype, t.typbasetype'
JOIN = 'pg_type AS t LEFT JOIN pg_range AS r ON t.oid = r.rngtypid'

QUERIES = [
    f'SELECT {FIELDS} FROM pg_type AS t WHERE t.oid IN ({OIDS}) ORDER BY t.oid',
    f'SELECT t.oid, t.typname FROM pg_type AS t WHERE t.typname IN ({NAMES}) ORDER BY t.oid',
    f'SELECT {FIELDS}, r.rngsubtype FROM {JOIN} WHERE t.typname IN ({NAMES}) ORDER BY t.oid',
    f"SELECT {FIELDS}, r.rngsubtype FROM {JOIN} WHERE t.oid IN ({OIDS}) AND t.typtype IN ('r', 'e', 'd') ORDER BY t.oid",
    f'SELECT {FIELDS}, r.rngsubtype FROM {JOIN} WHERE t.oid IN ({OIDS}) AND t.typelem IN (18, 23, 25) ORDER BY t.oid',
    f'SELECT t.typname, t.typinput::oid, t.typinput::text FROM pg_type AS t WHERE t.oid IN ({OIDS}) ORDER BY t.oid',
    f'SELECT t.typname, t.typdelim::text, t.typtype::text FROM pg_type AS t WHERE t.oid IN ({OIDS}) ORDER BY t.typname',
    f'SELECT t.oid, t.typname FROM pg_type AS t WHERE t.oid IN ({OIDS}) AND t.typelem = 18 ORDER BY t.oid',
    f"SELECT t.typname FROM pg_type AS t WHERE t.oid IN ({OIDS}) AND t.typtype = 'p' ORDER BY t.oid",
    f'SELECT DISTINCT t.typtype FROM pg_type AS t WHERE t.oid IN ({OIDS}) ORDER BY t.typtype',
    f'SELECT t.typname FROM pg_type AS t WHERE t.oid IN ({OIDS}) ORDER BY t.oid DESC LIMIT 3 OFFSET 1',
    f'SELECT t.typname, r.rngsubtype IS NULL FROM {JOIN} WHERE t.oid IN ({OIDS}) ORDER BY t.oid',
    f'SELECT t.typname, COALESCE(r.rngsubtype, t.oid) FROM {JOIN} WHERE t.oid IN ({OIDS}) ORDER BY t.oid',
    f'SELECT rngtypid, rngsubtype FROM pg_range WHERE rngtypid IN ({OIDS}) ORDER BY rngtypid',
    f'SELECT t.oid, r.rngsubtype FROM pg_type AS t INNER JOIN pg_range AS r ON t.oid = r.rngtypid WHERE t.oid IN ({OIDS}) ORDER BY t.oid',
    f'SELECT a.typname, b.typname FROM pg_type AS a LEFT JOIN pg_type AS b ON a.typelem = b.oid WHERE a.oid IN ({OIDS}) ORDER BY a.oid',
    'CREATE TABLE catalog_lookup (id oid, label text)',
    "INSERT INTO catalog_lookup VALUES (16, 'boolean'), (23, 'integer'), (23, 'duplicate'), (4000000000, 'absent'), (NULL, 'null')",
    'SELECT a.label, t.typname, t.typinput FROM catalog_lookup AS a LEFT JOIN pg_type AS t ON a.id = t.oid ORDER BY a.label',
    'SELECT a.label, t.typname FROM catalog_lookup AS a JOIN pg_type AS t ON a.id = t.oid ORDER BY a.label',
    'DROP TABLE catalog_lookup',
]

SCRIPTS = [
    '\\t off\n'
    f'SELECT {FIELDS}, r.rngsubtype FROM {JOIN} WHERE t.oid IN (16, 19, 2275) ORDER BY t.oid;\n',
    '''BEGIN;
CREATE TABLE catalog_read_tx (id oid);
INSERT INTO catalog_read_tx VALUES (23);
SELECT t.typname FROM catalog_read_tx AS a JOIN pg_type AS t ON a.id = t.oid;
ROLLBACK;
SELECT typname FROM pg_type WHERE oid = 23;
''',
]


def check_protocol(reference_port, squeal_port):
    # COALESCE makes these expression projections, so both engines legitimately
    # report no table/attribute origin. No RowDescription fields are stripped.
    fields = ', '.join(f'COALESCE(t.{name}, NULL) AS {name}' for name in [
        'oid', 'typname', 'typelem', 'typdelim', 'typinput', 'typtype', 'typbasetype',
    ])
    cases = []
    for binary in [0, 1]:
        cases.append((f"SELECT {fields} FROM pg_type AS t WHERE t.typtype='p' ORDER BY t.oid",
                      [], [binary]))
        cases.append((f'SELECT {fields} FROM pg_type AS t WHERE t.oid IN ({SCALAR_AND_ARRAY_OIDS}) '
                      'ORDER BY t.oid', [], [binary]))
        for predicate, value in [('t.oid = $1', b'19'), ('t.typname = $1', b'cstring'),
                                 ('t.typinput = $1', b'1242')]:
            sql = f'SELECT {fields} FROM pg_type AS t WHERE {predicate} ORDER BY t.oid'
            cases.append((sql, [value], [binary]))
        cases.append((f'SELECT {fields}, COALESCE(r.rngsubtype, NULL) AS rngsubtype '
                      f'FROM {JOIN} WHERE t.oid IN ({OIDS}) ORDER BY t.oid', [], [binary]))
        cases.append((f'SELECT COALESCE(rngtypid, NULL) AS rngtypid, '
                      f'COALESCE(rngsubtype, NULL) AS rngsubtype FROM pg_range '
                      f'WHERE rngtypid IN ({OIDS})', [], [binary]))
    cases.append((f'SELECT {fields} FROM pg_type AS t WHERE t.oid = $1', [None], []))
    cases.append((f'SELECT {fields} FROM pg_type AS t WHERE t.oid = $1', [b'4000000000'], []))

    def observe(client, sql, values, formats):
        client.events.clear()
        for step in [lambda: client.parse(sql), lambda: client.describe('S'),
                     lambda: client.bind(values, [], formats),
                     lambda: client.describe('P'), lambda: client.execute()]:
            response = step()
            assert response[-1]['tag'] != 'E', (sql, response)
        client.sync()
        return [(e['tag'], e['body_hex']) for e in client.events
                if e['direction'] == 'backend']

    reference, squeal = Client(reference_port), Client(squeal_port)
    try:
        for client in [reference, squeal]:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for case in cases:
            expected, actual = observe(reference, *case), observe(squeal, *case)
            if actual != expected:
                raise AssertionError(f'catalog protocol: {case!r}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')

        # This is an honest Squeal inventory assertion, not a comparison with
        # PostgreSQL's much larger pg_type/pg_range inventories.
        squeal.send('Q', b'SELECT oid, typname FROM pg_type WHERE oid < 16384 AND oid <> 8000 ORDER BY oid\0')
        events = squeal.read_until({'Z'})
        assert not any(e['tag'] == 'E' for e in events), events
        rows = [[bytes.fromhex(v).decode() for v in e['value_hex']]
                for e in events if e['tag'] == 'D']
        executable = [
            ['16', 'bool'], ['17', 'bytea'], ['18', 'char'], ['19', 'name'],
            ['20', 'int8'], ['21', 'int2'], ['22', 'int2vector'], ['23', 'int4'], ['24', 'regproc'],
            ['25', 'text'], ['26', 'oid'], ['27', 'tid'], ['28', 'xid'], ['29', 'cid'], ['30', 'oidvector'], ['114', 'json'], ['142', 'xml'],
            ['143', '_xml'], ['199', '_json'], ['271', '_xid8'], ['600', 'point'], ['601', 'lseg'],
            ['602', 'path'], ['603', 'box'], ['604', 'polygon'], ['628', 'line'],
            ['629', '_line'], ['650', 'cidr'], ['651', '_cidr'], ['700', 'float4'],
            ['701', 'float8'], ['718', 'circle'], ['719', '_circle'], ['774', 'macaddr8'], ['775', '_macaddr8'], ['790', 'money'],
            ['791', '_money'], ['829', 'macaddr'], ['869', 'inet'], ['1000', '_bool'],
            ['1001', '_bytea'], ['1002', '_char'], ['1003', '_name'], ['1005', '_int2'],
            ['1006', '_int2vector'], ['1007', '_int4'], ['1009', '_text'], ['1010', '_tid'], ['1011', '_xid'], ['1012', '_cid'], ['1013', '_oidvector'], ['1014', '_bpchar'], ['1015', '_varchar'],
            ['1016', '_int8'], ['1017', '_point'], ['1018', '_lseg'], ['1019', '_path'],
            ['1020', '_box'], ['1021', '_float4'], ['1022', '_float8'], ['1027', '_polygon'],
            ['1028', '_oid'], ['1033', 'aclitem'], ['1040', '_macaddr'], ['1041', '_inet'], ['1042', 'bpchar'],
            ['1043', 'varchar'], ['1082', 'date'], ['1083', 'time'], ['1114', 'timestamp'],
            ['1115', '_timestamp'], ['1182', '_date'], ['1183', '_time'], ['1184', 'timestamptz'],
            ['1185', '_timestamptz'], ['1186', 'interval'], ['1187', '_interval'], ['1231', '_numeric'], ['1266', 'timetz'],
            ['1560', 'bit'], ['1561', '_bit'], ['1562', 'varbit'], ['1563', '_varbit'],
            ['1700', 'numeric'], ['1790', 'refcursor'], ['2202', 'regprocedure'], ['2203', 'regoper'], ['2204', 'regoperator'],
            ['2205', 'regclass'], ['2206', 'regtype'], ['2211', '_regtype'], ['2275', 'cstring'], ['2276', 'any'], ['2277', 'anyarray'], ['2283', 'anyelement'],
            ['2950', 'uuid'], ['2951', '_uuid'], ['2970', 'txid_snapshot'], ['3220', 'pg_lsn'], ['3221', '_pg_lsn'], ['3500', 'anyenum'], ['3614', 'tsvector'],
            ['3615', 'tsquery'], ['3643', '_tsvector'], ['3645', '_tsquery'], ['3734', 'regconfig'], ['3769', 'regdictionary'],
            ['3802', 'jsonb'], ['3807', '_jsonb'], ['3831', 'anyrange'],
            ['3904', 'int4range'], ['3905', '_int4range'], ['3906', 'numrange'], ['3907', '_numrange'],
            ['3908', 'tsrange'], ['3909', '_tsrange'], ['3910', 'tstzrange'], ['3911', '_tstzrange'],
            ['3912', 'daterange'], ['3913', '_daterange'], ['3926', 'int8range'], ['3927', '_int8range'],
            ['4072', 'jsonpath'], ['4073', '_jsonpath'], ['4089', 'regnamespace'],
            ['4096', 'regrole'], ['4191', 'regcollation'],
            ['5038', 'pg_snapshot'], ['5039', '_pg_snapshot'], ['5069', 'xid8'],
            ['6150', '_int4multirange'], ['6151', '_nummultirange'], ['6157', '_int8multirange'],
            ['12436', '_cardinal_number'], ['12437', 'cardinal_number'],
            ['12439', '_character_data'], ['12440', 'character_data'],
            ['12441', '_sql_identifier'], ['12442', 'sql_identifier'],
            ['12447', '_time_stamp'], ['12448', 'time_stamp'],
            ['12449', '_yes_or_no'], ['12450', 'yes_or_no'],
        ]
        catalog_only = [
            ['32', 'pg_ddl_command'], ['705', 'unknown'], ['2249', 'record'],
            ['2278', 'void'], ['2279', 'trigger'], ['2280', 'language_handler'],
            ['2281', 'internal'], ['2287', '_record'], ['2776', 'anynonarray'],
            ['3115', 'fdw_handler'], ['3310', 'tsm_handler'], ['3838', 'event_trigger'],
            ['4537', 'anymultirange'], ['4538', 'anycompatiblemultirange'],
            ['5077', 'anycompatible'], ['5078', 'anycompatiblearray'],
            ['5079', 'anycompatiblenonarray'], ['5080', 'anycompatiblerange'],
            ['269', 'table_am_handler'], ['325', 'index_am_handler'],
            ['71', 'pg_type'], ['75', 'pg_attribute'], ['81', 'pg_proc'], ['83', 'pg_class'],
            ['194', 'pg_node_tree'], ['210', '_pg_type'], ['270', '_pg_attribute'],
            ['272', '_pg_proc'], ['273', '_pg_class'], ['1008', '_regproc'], ['1034', '_aclitem'], ['1263', '_cstring'],
            ['1270', '_timetz'], ['2201', '_refcursor'], ['2207', '_regprocedure'],
            ['2208', '_regoper'], ['2209', '_regoperator'], ['2210', '_regclass'],
            ['2949', '_txid_snapshot'], ['3361', 'pg_ndistinct'],
            ['3402', 'pg_dependencies'], ['3642', 'gtsvector'], ['3644', '_gtsvector'], ['3735', '_regconfig'], ['3770', '_regdictionary'],
            ['4090', '_regnamespace'], ['4097', '_regrole'], ['4192', '_regcollation'],
            ['4451', 'int4multirange'], ['4532', 'nummultirange'], ['4533', 'tsmultirange'],
            ['4534', 'tstzmultirange'], ['4535', 'datemultirange'], ['4536', 'int8multirange'],
            ['4600', 'pg_brin_bloom_summary'], ['4601', 'pg_brin_minmax_multi_summary'],
            ['5017', 'pg_mcv_list'], ['6152', '_tsmultirange'], ['6153', '_tstzmultirange'],
            ['6155', '_datemultirange'],
            ['10028', '_pg_statistic'], ['10029', 'pg_statistic'],
        ]
        assert rows == sorted(executable + catalog_only, key=lambda pair: int(pair[0])), rows
        squeal.send('Q', b'SELECT rngtypid, rngsubtype FROM pg_range\0')
        events = squeal.read_until({'Z'})
        assert not any(e['tag'] == 'E' for e in events), events
        assert [[bytes.fromhex(v).decode() for v in e['value_hex']] for e in events if e['tag']=='D'] == [['3904', '23'], ['3906', '1700'], ['3908', '1114'], ['3910', '1184'], ['3912', '1082'], ['3926', '20']], events
    finally:
        reference.close()
        squeal.close()
    print(f'{len(cases)} catalog protocol conversations matched exact metadata, inferred types and values.')
    print('Squeal inventory checks: supported type/range inventory (not PostgreSQL parity credit).')
