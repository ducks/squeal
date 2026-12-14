"""Bounded lexeme/position normalization and typed storage against PostgreSQL."""
import random
import socket
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases


def literal(text):return "'"+text.replace("'","''")+"'"

VALUES=['', '  ', 'z a bb a', "'cat':3B,1A,3A 'cat':2C 'dog'", "'a b':2 'can''t':1 'back\\\\slash':3", "猫:2A café:1B a:4", 'word:16383', 'word:20000', 'a:1dD2a', "'one'two", ':lead', 'a:2,1,2B', 'a:1*', 'a:1D', 'b:1 a', "a'quote", 'a\\ b']
VALUES += ['a:'+','.join(str(i) for i in range(1,301)),
           'a:1,16383C,16383A', 'a:16383C,16383A',
           'a:1,16382B,99999C,999999A', 'a:'+','.join(str(i) for i in range(1,257))+',256A',
           'a:2147483647', 'a:00001', 'a:1D2D3B4', "'a':1\t'b':2"]
QUERIES=[f'SELECT {literal(v)}::tsvector, {literal(v)}::tsvector::text' for v in VALUES]
QUERIES += ["SELECT tsvectorin('dog:2 cat:1A'), pg_catalog.tsvectorin(NULL)",
            "SELECT pg_input_is_valid('cat:1','tsvector'), pg_input_is_valid('cat:0','tsvector')",
            "SELECT * FROM pg_input_error_info('cat:0','tsvector')",
            "CREATE TABLE search_values (id int, value tsvector DEFAULT 'cat:1A')",
            'INSERT INTO search_values(id) VALUES(1)',
            "INSERT INTO search_values VALUES(2,'dog:2 cat:1A'),(3,NULL),(4,'cat:1A')",
            'SELECT id,value FROM search_values ORDER BY value,id',
            'SELECT DISTINCT value FROM search_values ORDER BY value',
            "SELECT id FROM search_values WHERE value='cat:1A'::tsvector ORDER BY id",
            'DROP TABLE search_values']
QUERIES += [
    "SELECT 'cat:1'::text::tsvector, 'cat:1'::varchar::tsvector, 'cat:1'::name::tsvector",
    "SELECT 'cat:1'::tsvector::varchar(5), 'cat:1'::tsvector::name",
    "SELECT COALESCE(NULL::tsvector,'cat'), NULLIF('cat'::tsvector,'cat'::tsvector)",
    "SELECT GREATEST('z'::tsvector,'aa'::tsvector), LEAST('a:1'::tsvector,'a:2'::tsvector)",
    "SELECT 'cat'::tsvector IN ('dog'::tsvector,'cat'::tsvector)",
    "CREATE TABLE typed_default (v tsvector DEFAULT 'dog:2 cat:1'::tsvector)",
    "INSERT INTO typed_default DEFAULT VALUES", "SELECT * FROM typed_default", "DROP TABLE typed_default",
    "SELECT oid,typname,typinput,typtype,typelem FROM pg_type WHERE oid=3614",
]
SCRIPTS=[]


def check_protocol(reference_port,squeal_port):
    clients=[Client(reference_port),Client(squeal_port)]
    count=0
    def compare(call):
        nonlocal count
        events=[success(call(c)) for c in clients]
        assert events[0]==events[1],events
        count+=1
    def query(sql):compare(lambda c:copy_cases.query(c,sql))
    try:
        for c in clients:c.sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        compare(lambda c:c.parse('SELECT $1::tsvector',[3614]))
        compare(lambda c:c.describe('S'))
        randomizer=random.Random(3614)
        values=list(VALUES)
        words=['a','bb','cat','z','猫','café','two words',"a'b",'a\\b']
        for _ in range(80):
            tokens=[]
            for _ in range(randomizer.randrange(1,15)):
                word=randomizer.choice(words).replace('\\','\\\\').replace("'","''")
                positions=','.join(str(randomizer.randrange(1,40))+randomizer.choice(['','A','B','C','D']) for _ in range(randomizer.randrange(1,8)))
                tokens.append(f"'{word}':{positions}")
            values.append(' '.join(tokens))
        for value in values+[None]:
            for fmt in [0,1]:
                compare(lambda c:c.bind([value.encode() if value is not None else None],results=[fmt]))
                compare(lambda c:c.describe('P'));compare(lambda c:c.execute());compare(lambda c:c.sync())
        for a,b in zip(values,reversed(values)):
            query(f'SELECT {literal(a)}::tsvector < {literal(b)}::tsvector, {literal(a)}::tsvector = {literal(b)}::tsvector')
        errors=['a:0','a:','a:-1','a:1Z',"''", "'open", 'back\\', 'a:1AB','a:1,']
        for value in errors:
            observed=[]
            for c in clients:
                events=copy_cases.query(c,f'SELECT {literal(value)}::tsvector')
                fields=[e['fields'] for e in events if e['tag']=='E']
                assert len(fields)==1,events
                observed.append((fields[0]['C'],fields[0]['M']))
            assert observed[0]==observed[1],(value,observed)
        query('CREATE TABLE vectors (id int, v tsvector NOT NULL)')
        compare(lambda c:copy_cases.copy(c,'vectors',b"1\t'z':3A 'a':2\n2\t\n"))
        query('SELECT COALESCE(id,NULL),COALESCE(v,NULL) FROM vectors ORDER BY id')
        for c in clients:
            assert copy_cases.error_code(copy_cases.copy(c,'vectors',b"3\t'good':1\n4\t'bad':0\n"))=='42601'
        query('SELECT COALESCE(id,NULL),COALESCE(v,NULL) FROM vectors ORDER BY id')
        query('DROP TABLE vectors')
        compare(lambda c:c.parse('SELECT $1',[3614]))
        for c in clients:
            fields=[e['fields'] for e in c.bind([b'cat:0']) if e['tag']=='E']
            assert len(fields)==1 and fields[0]['C']=='42601',fields
            success(c.sync())
        compare(lambda c:c.bind([b'cat:1']));compare(lambda c:c.execute());compare(lambda c:c.sync())
        # Explicit Squeal-only boundaries, not PostgreSQL parity credit.
        events=clients[1].bind([bytes(4)],formats=[1])
        assert copy_cases.error_code(events)=='0A000',events
        success(clients[1].sync())
        events=copy_cases.query(clients[1],"SELECT pg_input_is_valid("+literal('x'*65537)+",'tsvector')")
        assert copy_cases.error_code(events)=='54001',events
        print(f'tsvector: {count} exact protocol conversations, {len(values)} normalization/comparison values and {len(errors)} exact syntax errors.')
    finally:
        for c in clients:c.close()
