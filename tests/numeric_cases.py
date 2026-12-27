"""Exact decimal semantics against PostgreSQL, including default execution timing."""
import random
from extended_protocol_reference import Client
from sequence_default_cases import success
from sequence_value_cases import named_parse, named_bind
import copy_cases

QUERIES = [
    "SELECT numeric_in('1.2500',0,-1), numeric_in(NULL,0,-1), 'numeric_in'::regproc::oid",
    'SELECT oid,typname,typinput FROM pg_type WHERE oid=1700',
    'SELECT 1.0, 0.000, .5, 5., 1e3, 1e-3, +2.50, -2.50',
    'SELECT 9007199254740993.0, 9007199254740993.0 = 9007199254740992.0',
    'SELECT 1.0=1, 1=1.00, 1.01>1, 1.01 IN (1,1.01), 1 IN (1.0,2.0)',
    'SELECT COALESCE(NULL::numeric,1,2.0), GREATEST(1,2.5), LEAST(1.0,2)',
    'SELECT NULLIF(1,1.0), NULLIF(1.0,2), CASE WHEN true THEN 1.50 ELSE 2 END',
    'SELECT 1.50::text, 1.50::varchar(3), 1.50::name',
    'SELECT 1.5::int, 2.5::int, (-1.5)::int, (-2.5)::int, 0.49999999999999999999::int',
    'SELECT (-9223372036854775808.4)::bigint, 9223372036854775807.4::bigint',
    'SELECT (-32768.4)::smallint, 32767.4::smallint, 2147483647.4::int',
    'SELECT 1.0::float8, 0.1::float8, 9007199254740993.0::float8',
    'SELECT (-0.0)::float8, -0.0::float8, (-0.000)::text',
    "SELECT ' +.5000e+2 '::numeric, numeric '-1.500', decimal '1.00'",
    'SELECT NULL::numeric::float8, NULL::numeric::int, NULL::numeric::text',
    'CREATE TABLE decimal_values (id int, n numeric DEFAULT 1.500, f float8 DEFAULT 1.0, i int DEFAULT 2.5)',
    'INSERT INTO decimal_values (id) VALUES (1),(2)',
    'INSERT INTO decimal_values VALUES (3,9007199254740993.001,0.25,1.5)',
    'SELECT * FROM decimal_values ORDER BY id',
    'SELECT DISTINCT n FROM decimal_values ORDER BY n',
    'ALTER TABLE decimal_values ALTER COLUMN n SET DEFAULT -0.000',
    'INSERT INTO decimal_values (id) VALUES (4)',
    'SELECT n::text,f,i FROM decimal_values WHERE id=4',
    'DROP TABLE decimal_values',
]
rng=random.Random(2981)
for _ in range(40):
    digits=str(rng.randrange(1,10**24)); cut=rng.randrange(1,len(digits))
    value=digits[:cut]+'.'+digits[cut:]+'e'+str(rng.randrange(-20,20))
    QUERIES.append(f'SELECT {value}, {value}::float8, (-{value})::float8')
SCRIPTS=[]


def check_protocol(reference_port,squeal_port):
    clients=[Client(reference_port),Client(squeal_port)]
    exact=0
    def query(sql):
        nonlocal exact
        events=[copy_cases.query(c,sql) for c in clients]
        assert success(events[0])==success(events[1]),(sql,events)
        exact+=1
        return events
    def compare(call):
        nonlocal exact
        events=[call(c) for c in clients]
        assert success(events[0])==success(events[1]),events
        exact+=1
    try:
        # Binary results retain exact decimal base-10000 digits, sign and display scale.
        for value in ['1.000','-12345.67890','.00000001','-0.000','999999999999999999999.0001','1e30','1e-30']:
            compare(lambda c: c.parse(f'SELECT {value}, {value}::float8'))
            compare(lambda c: c.bind(results=[1]))
            compare(lambda c: c.describe('P'))
            compare(lambda c: c.execute())
            compare(lambda c: c.sync())
        compare(lambda c: c.parse('SELECT $1::numeric, $1::numeric::float8',[1700]))
        for value in [b'1.2500',b'-9007199254740993.001',None]:
            compare(lambda c: c.bind([value],results=[1]))
            compare(lambda c: c.execute())
            compare(lambda c: c.sync())
        query('CREATE TABLE decimal_defaults (id int, n numeric DEFAULT 1.2500, f float8 DEFAULT 1.0)')
        query('BEGIN')
        query('INSERT INTO decimal_defaults (id) VALUES (1),(2)')
        query('ROLLBACK')
        compare(lambda c: copy_cases.copy(c,'decimal_defaults (id)',b'3\n4\n'))
        query('SELECT COALESCE(id,NULL),COALESCE(n,NULL),COALESCE(f,NULL) FROM decimal_defaults ORDER BY id')
        compare(lambda c: c.parse('INSERT INTO decimal_defaults (id,n) VALUES ($1,$2)',[23,1700]))
        compare(lambda c: c.bind([b'7',b'12345678901234567890.00100']))
        compare(lambda c: c.execute())
        compare(lambda c: c.sync())
        compare(lambda c: named_parse(c,'decimal_literal','INSERT INTO decimal_defaults (id) VALUES (5)'))
        for _ in range(2):
            compare(lambda c: named_bind(c,'decimal_literal'))
            compare(lambda c: c.execute())
            compare(lambda c: c.sync())
        query('ALTER TABLE decimal_defaults ALTER COLUMN f SET DEFAULT 1e400')
        # Defining a cast is valid; consuming its overflowing result fails.
        for sql,code in [
            ('INSERT INTO decimal_defaults (id) VALUES (6)','22003'),
            ('SELECT 1e400::float8','22003'), ('SELECT 1e-400::float8','22003'),
            ('SELECT 32767.5::smallint','22003'), ('SELECT (-32768.5)::smallint','22003'),
            ('SELECT 9223372036854775807.5::bigint','22003'),
            ('SELECT 1.2::bool','42846'),
            ("SELECT '1e'::numeric",'22P02'),
            ('SELECT 1e','42601'), ('SELECT 1.2abc','42601'),
        ]:
            for c in clients:
                events=copy_cases.query(c,sql)
                assert copy_cases.error_code(events)==code,(sql,events)
        query('SELECT COALESCE(id,NULL),COALESCE(n,NULL),COALESCE(f,NULL) FROM decimal_defaults ORDER BY id')
        query('DROP TABLE decimal_defaults')
        query("SELECT 'NaN'::numeric, 'NaN'::numeric = 'nan'::numeric, 'NaN'::numeric > 1.0")
        # Explicit scope boundaries, not parity credit.
        for sql in ['SELECT 1::float8::numeric']:
            events=copy_cases.query(clients[1],sql)
            assert copy_cases.error_code(events)=='0A000',(sql,events)
        events=clients[1].parse('SELECT $1::numeric',[1700]);success(events)
        events=clients[1].bind([bytes(8)],formats=[1])
        assert copy_cases.error_code(events)=='0A000',events
        clients[1].sync()
    finally:
        for client in clients: client.close()
    print(f'{exact} numeric conversations matched exact frames; 10 errors matched SQLSTATE; unsupported boundaries checked separately.')
