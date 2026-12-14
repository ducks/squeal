"""Exact numeric typmods, signed-scale rounding and post-rounding overflow."""
import random
import socket
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases


def literal(value):return "'"+value.replace("'","''")+"'"


def typmod(precision,scale):return ((precision<<16)|(scale&0x7ff))+4


CASTS=[(3,2,'9.994'),(3,2,'-9.994'),(3,2,'0.005'),(3,2,'-0.005'),
       (1,0,'2.5'),(1,0,'-2.5'),(2,-3,'99499'),(2,-3,'-99499'),
       (2,-3,'1500'),(2,-3,'-1500'),(3,5,'0.009994'),(3,5,'-0.009994'),
       (3,5,'0'),(3,5,'0.000005'),(1,1,'0.94'),(1,1,'0.04'),
       (20,10,'1234567890.12345678905'),(10,4,'1.00005'),
       (1000,1000,'0.1'),(1,1000,'1e-1000'),(1000,-1000,'1e1999')]
QUERIES=[f'SELECT {literal(value)}::numeric({precision},{scale})' for precision,scale,value in CASTS]
QUERIES += [
    'SELECT 2.5::numeric(1),(-2.5)::numeric(1), NULL::numeric(3,5)',
    "SELECT '1.2500'::numeric(8,6)::text, '1.2500'::numeric(8,6)::varchar(5)",
    "SELECT ('1.25'::numeric(3,2))::numeric, -('1.25'::numeric(3,2)), +('1.25'::numeric(3,2))",
    "SELECT COALESCE(NULL::numeric(3,2),'1.25'::numeric(3,2)),NULLIF('1.25'::numeric(3,2),'1.20'::numeric(3,2))",
    "SELECT GREATEST('1.25'::numeric(3,2),'1.20'::numeric(3,2)),LEAST('1.25'::numeric(3,2),'1.20'::numeric(3,2))",
    "SELECT CASE WHEN true THEN '1.25'::numeric(3,2) ELSE '1.20'::numeric(3,2) END",
    "SELECT '1.25'::numeric(3,2)='1.250'::numeric(4,3), '1.25'::numeric(3,2)<'1.254'::numeric(4,3)",
    "SELECT '1.25'::numeric(3,2) IN ('1.250'::numeric(4,3),'1.251'::numeric(4,3))",
    "SELECT pg_input_is_valid('9.994','numeric(3,2)'),pg_input_is_valid('9.995','numeric(3,2)')",
    "SELECT * FROM pg_input_error_info('9.995','numeric(3,2)')",
    'CREATE TABLE typmod_values(id int, amount numeric(20,10) DEFAULT 0.0, credits numeric(10,4) DEFAULT 1.0 NOT NULL, rounded numeric(2,-3), small numeric(3,5))',
    'INSERT INTO typmod_values(id,rounded,small) VALUES(1,1500,0.009994),(2,-1500,-0.009994)',
    'SELECT * FROM typmod_values ORDER BY id',
    'ALTER TABLE typmod_values ALTER credits SET DEFAULT 1.23456',
    'INSERT INTO typmod_values(id) VALUES(3)',
    'SELECT * FROM typmod_values ORDER BY id',
    'DROP TABLE typmod_values',
]
for modifier in [-2147483648,-1,0,3,typmod(3,2),typmod(2,-3),typmod(3,5)]:
    value='0.009994' if modifier==typmod(3,5) else '1.23456'
    QUERIES.append(f'SELECT numeric_in({literal(value)},0,{modifier})')
rng=random.Random(1871700)
for _ in range(64):
    precision=rng.randrange(1,13);scale=rng.randrange(-5,10)
    coefficient=rng.randrange(0,10**(precision+1)-10)
    value=f'{coefficient}e{-scale-1}'
    QUERIES.append(f'SELECT {literal(value)}::numeric({precision},{scale}), {literal("-"+value)}::numeric({precision},{scale})')
SCRIPTS=[]


def check_protocol(reference_port,squeal_port):
    clients=[Client(reference_port),Client(squeal_port)]
    exact=0; errors=0; phases=[]
    def compare(call):
        nonlocal exact
        events=[success(call(c)) for c in clients]
        assert events[0]==events[1],events
        exact+=1
    def query(sql):compare(lambda c:copy_cases.query(c,sql))
    def error(call,code,detail=False):
        nonlocal errors
        observed=[]
        for c in clients:
            events=call(c)
            fields=[e['fields'] for e in events if e['tag']=='E']
            assert len(fields)==1 and fields[0]['C']==code,events
            observed.append((fields[0]['M'],fields[0].get('D')) if detail else fields[0]['M'])
        assert observed[0]==observed[1],observed
        errors+=1
    try:
        for c in clients:c.sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        for precision,scale,value in CASTS:
            compare(lambda c:c.parse(f'SELECT $1::numeric({precision},{scale})',[1700]))
            compare(lambda c:c.describe('S'))
            for result_format in [0,1]:
                compare(lambda c:c.bind([value.encode()],results=[result_format]))
                compare(lambda c:c.describe('P'));compare(lambda c:c.execute());compare(lambda c:c.sync())
            compare(lambda c:c.bind([None]));compare(lambda c:c.execute());compare(lambda c:c.sync())
        compare(lambda c:c.parse('SELECT $1::numeric(3,2)'))
        compare(lambda c:c.describe('S'))
        compare(lambda c:c.bind([b'1.235']));compare(lambda c:c.execute());compare(lambda c:c.sync())
        for modifier in [-1,0,3,typmod(3,2),typmod(2,-3),typmod(3,5)]:
            value='0.009994' if modifier==typmod(3,5) else '1.23456'
            compare(lambda c:c.parse('SELECT numeric_in($1,0,$2)',[2275,23]))
            compare(lambda c:c.describe('S'))
            compare(lambda c:c.bind([value.encode(),str(modifier).encode()],results=[1]))
            compare(lambda c:c.describe('P'));compare(lambda c:c.execute());compare(lambda c:c.sync())
        for sql in [
            "SELECT -('1.25'::numeric(3,2)),+('1.25'::numeric(3,2))",
            "SELECT NULLIF('1.25'::numeric(3,2),'1.20'::numeric(3,2))",
            "SELECT COALESCE(NULL::numeric(3,2),'1.25'::numeric(3,2))",
            "SELECT GREATEST('1.25'::numeric(3,2),'1.20'::numeric(3,2))",
            "SELECT CASE WHEN true THEN '1.25'::numeric(3,2) ELSE '1.20'::numeric(3,2) END",
            "SELECT ('1.25'::numeric(3,2))::numeric",
        ]:
            compare(lambda c:c.parse(sql));compare(lambda c:c.describe('S'))
            compare(lambda c:c.bind());compare(lambda c:c.describe('P'))
            compare(lambda c:c.execute());compare(lambda c:c.sync())
        for sql in ['SELECT 1::numeric(0)','SELECT 1::numeric(1001)',
                    'SELECT 1::numeric(3,-1001)','SELECT 1::numeric(3,1001)',
                    'SELECT 1::numeric(3,2,1)']:
            error(lambda c:copy_cases.query(c,sql),'22023')
        for precision,scale,value in [(3,2,'9.995'),(3,2,'-9.995'),(2,-3,'99500'),(3,5,'0.009995'),(1,1,'0.95')]:
            sql=f'SELECT {literal(value)}::numeric({precision},{scale})'
            error(lambda c:copy_cases.query(c,sql),'22003',detail=True)
            outcomes=[]
            for c in clients:
                success(c.parse(f'SELECT $1::numeric({precision},{scale})',[1700]))
                events=c.bind([value.encode()]);phase='Bind'
                if not any(e['tag']=='E' for e in events):events=c.execute();phase='Execute'
                fields=[e['fields'] for e in events if e['tag']=='E']
                assert len(fields)==1 and fields[0]['C']=='22003',events
                outcomes.append((fields[0]['M'],fields[0].get('D')))
                phases.append(phase);success(c.sync())
            assert outcomes[0]==outcomes[1],outcomes
        query('CREATE TABLE typmod_wire(id int, n numeric(3,2) DEFAULT 1.235, rounded numeric(2,-3), small numeric(3,5))')
        query('INSERT INTO typmod_wire(id,rounded,small) VALUES(1,1500,0.009994)')
        compare(lambda c:copy_cases.copy(c,'typmod_wire',b'2\t2.345\t-1500\t-0.009994\n'))
        compare(lambda c:c.parse('INSERT INTO typmod_wire(id,n,rounded,small) VALUES($1,$2,$3,$4)',[23,1700,1700,1700]))
        compare(lambda c:c.describe('S'))
        compare(lambda c:c.bind([b'3',b'3.455',b'99499',b'0.000005']))
        compare(lambda c:c.execute());compare(lambda c:c.sync())
        select='SELECT COALESCE(id,NULL),COALESCE(n,NULL)::numeric(3,2),COALESCE(rounded,NULL)::numeric(2,-3),COALESCE(small,NULL)::numeric(3,5) FROM typmod_wire ORDER BY id'
        query(select)
        compare(lambda c:c.parse(select));compare(lambda c:c.describe('S'))
        for result_format in [0,1]:
            compare(lambda c:c.bind(results=[result_format]));compare(lambda c:c.describe('P'))
            compare(lambda c:c.execute());compare(lambda c:c.sync())
        error(lambda c:copy_cases.copy(c,'typmod_wire',b'4\t1\t0\t0\n5\t9.995\t0\t0\n'),'22003',detail=True)
        query(select)
        error(lambda c:copy_cases.query(c,'INSERT INTO typmod_wire(id,n) VALUES(4,1),(5,9.995)'),'22003',detail=True)
        query(select)
        query('ALTER TABLE typmod_wire ALTER n SET DEFAULT 999.1')
        error(lambda c:copy_cases.query(c,'INSERT INTO typmod_wire(id) VALUES(6)'),'22003',detail=True)
        query('ALTER TABLE typmod_wire ALTER n SET DEFAULT 1.25')
        query('INSERT INTO typmod_wire(id) VALUES(6)');query(select)
        query('BEGIN')
        error(lambda c:copy_cases.query(c,'INSERT INTO typmod_wire(id,small) VALUES(7,0.009995)'),'22003',detail=True)
        error(lambda c:copy_cases.query(c,'SELECT 1'),'25P02')
        query('ROLLBACK');query(select);query('DROP TABLE typmod_wire')
        print(f'numeric typmods: {exact} exact protocol conversations, {errors} exact error comparisons; overflow Bind/Execute phases {phases}.')
    finally:
        for c in clients:c.close()
