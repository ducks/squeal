"""Pinned PostgreSQL discrete range grammar, canonical values and wire codecs."""
import random
import socket
import struct
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases


def literal(value):return "'"+value.replace("'","''")+"'"


VALUES=['empty',' EMPTY \t','(,)','[,]','[,5]','[1,]','[1,9)','(1,9]',
        '[1,1]','[1,1)','(1,1)','(1,2)','[-2147483648,2147483647)',
        '[2147483647,2147483647)','(2147483647,2147483647)',
        '[2147483647,)','(,-2147483648)','["1","9"]',
        '[  +1 , 09 ]','[""1,9)','[1"2",19)',r'[\1,\9]',
        '[0x10,0x20)','[0b10,0o10)','[1_000,2_000)']
QUERIES=[f'SELECT {literal(v)}::int4range, {literal(v)}::int4range::text' for v in VALUES]
QUERIES += [
    "SELECT range_in('[1,3]',3904,-1),pg_catalog.range_in(NULL,3904,-1)",
    "SELECT '[1,3]'::text::int4range,'[1,3]'::varchar::int4range",
    "SELECT COALESCE(NULL::int4range,'[1,3)'),NULLIF('[1,2]'::int4range,'[1,3)'::int4range)",
    "SELECT GREATEST('empty'::int4range,'(,)'::int4range),LEAST('[1,3)'::int4range,'[2,3)'::int4range)",
    "SELECT '[1,2]'::int4range IN ('empty'::int4range,'[1,3)'::int4range)",
    "SELECT pg_input_is_valid('[1,3)','int4range'),pg_input_is_valid('[3,1)','int4range')",
    "SELECT * FROM pg_input_error_info('[3,1)','int4range')",
    "CREATE TABLE int4range_values(id int,value int4range DEFAULT '[1,2]'::int4range)",
    'INSERT INTO int4range_values(id) VALUES(1)',
    "INSERT INTO int4range_values VALUES(2,'empty'),(3,NULL),(4,'(,)'),(5,'[1,3)'),(6,'(,0)'),(7,'[2,3)')",
    'SELECT id,value FROM int4range_values ORDER BY value,id',
    'SELECT DISTINCT value FROM int4range_values ORDER BY value',
    "SELECT id FROM int4range_values WHERE value='[1,2]'::int4range ORDER BY id",
    "ALTER TABLE int4range_values ALTER value SET DEFAULT '[9,10)'::int4range",
    'INSERT INTO int4range_values(id) VALUES(8)',
    'SELECT * FROM int4range_values ORDER BY id','DROP TABLE int4range_values',
]
SCRIPTS=[]


def binary(flags,lower=None,upper=None):
    result=bytes([flags])
    if not flags&1:
        if not flags&8:result+=struct.pack('!ii',4,lower)
        if not flags&16:result+=struct.pack('!ii',4,upper)
    return result


def check_protocol(reference_port,squeal_port):
    clients=[Client(reference_port),Client(squeal_port)]
    exact=0;errors=0
    def compare(call):
        nonlocal exact
        events=[success(call(c)) for c in clients]
        assert events[0]==events[1],events
        exact+=1
        return events
    def query(sql):return compare(lambda c:copy_cases.query(c,sql))
    def error(call,code):
        nonlocal errors
        observed=[]
        for c in clients:
            events=call(c);fields=[e['fields'] for e in events if e['tag']=='E']
            assert len(fields)==1 and fields[0]['C']==code,events
            observed.append(tuple(fields[0].get(k) for k in ['C','M','D']))
        assert observed[0]==observed[1],observed
        errors+=1
    def run_value(value,fmt):
        for result_format in [0,1]:
            compare(lambda c:c.bind([value],formats=[fmt],results=[result_format]))
            compare(lambda c:c.describe('P'));compare(lambda c:c.execute());compare(lambda c:c.sync())
    try:
        for c in clients:c.sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        compare(lambda c:c.parse('SELECT $1::int4range'))
        compare(lambda c:c.describe('S'))
        randomizer=random.Random(1873904)
        texts=list(VALUES)
        for _ in range(64):
            a=randomizer.randint(-100000,100000);b=a+randomizer.randint(0,1000)
            lower=str(a);upper=str(b)
            if randomizer.getrandbits(1):lower='"'+lower+'"'
            if randomizer.getrandbits(1):upper='"'+upper+'"'
            texts.append(randomizer.choice(['[','('])+lower+','+upper+randomizer.choice([']',')']))
        for value in texts:run_value(value.encode(),0)
        run_value(None,0)
        wire_values=[binary(1),binary(255),binary(24),binary(30),binary(18,2147483647),binary(8,upper=-2147483648)]
        for flags in [0,2,4,6,32,64,128,226]:
            for low,high in [(-2147483648,2147483646),(0,0),(-3,7)]:
                wire_values.append(binary(flags,low,high))
        # range_recv consumes the declared subtype buffer but int4recv reads only four bytes.
        wire_values.append(b'\x02'+struct.pack('!i',5)+struct.pack('!i',1)+b'x'+struct.pack('!ii',4,9))
        for value in wire_values:run_value(value,1)
        run_value(None,1)
        for value in texts:
            query(f'SELECT {literal(value)}::int4range={literal(value)}::int4range::text::int4range')
        for left,right in zip(texts,reversed(texts)):
            query('SELECT '+','.join(f'{literal(left)}::int4range {op} {literal(right)}::int4range' for op in ['=','<>','<','<=','>','>=']))
        invalid=['','emptyx','[]','[1]','[1,2,3)','[1,2)x','[1,2','["1,2)',
                 '[1,2\\','["",2)','[ ,2)','[1,"2""3")','[a,3)','[猫,3)']
        for value in invalid+['[3,1)','[2147483647,2147483647]','(2147483647,)','[2147483648,)']:
            code='22000' if value=='[3,1)' else '22003' if '214748364' in value else '22P02'
            compare(lambda c:c.parse('SELECT $1',[3904]))
            error(lambda c:c.bind([value.encode()]),code);compare(lambda c:c.sync())
            error(lambda c:copy_cases.query(c,'SELECT '+literal(value)+'::int4range'),code)
        compare(lambda c:c.parse('SELECT $1',[3904]))
        for value in [b'',b'\x00',b'\x02'+struct.pack('!i',-1),b'\x02'+struct.pack('!i',0),
                      b'\x02'+struct.pack('!i',3)+bytes(3),b'\x01x',binary(2,1,9)+b'x']:
            error(lambda c:c.bind([value],formats=[1]),'08P01');compare(lambda c:c.sync())
        run_value(binary(2,1,9),1)
        query("SELECT range_in('[1,3]',3904,-1),range_in('(,)',3904,12)")
        query('SELECT range_in(NULL,3904,-1),range_in(NULL,NULL,NULL)')
        for sql in ["SELECT range_in('[1,3)',3904,-1)", 'SELECT range_in(NULL,3904,-1)']:
            compare(lambda c:c.parse(sql));compare(lambda c:c.bind([],results=[1]))
            error(lambda c:c.execute(),'42883');compare(lambda c:c.sync())
        compare(lambda c:c.parse("SELECT range_in('[1,3)',3904,-1) LIMIT 0"))
        compare(lambda c:c.bind([],results=[1]));compare(lambda c:c.execute());compare(lambda c:c.sync())
        compare(lambda c:c.parse('SELECT $1',[3831]));compare(lambda c:c.describe('S'))
        compare(lambda c:c.bind([None]));compare(lambda c:c.execute());compare(lambda c:c.sync())
        for value in [None,b'empty']:
            error(lambda c:c.bind([value],formats=[1]),'42883');compare(lambda c:c.sync())
        error(lambda c:c.bind([b'empty']),'0A000');compare(lambda c:c.sync())
        error(lambda c:copy_cases.query(c,"SELECT anyrange_in('empty',3904,-1)"),'0A000')
        query('SELECT anyrange_in(NULL,3904,-1)')
        query("CREATE TABLE int4range_wire(id int,value int4range NOT NULL DEFAULT '[1,2]'::int4range)")
        query('INSERT INTO int4range_wire(id) VALUES(1)')
        compare(lambda c:c.parse('INSERT INTO int4range_wire VALUES($1,$2)',[23,3904]))
        compare(lambda c:c.describe('S'))
        compare(lambda c:c.bind([b'2',binary(6,3,7)],formats=[0,1]))
        compare(lambda c:c.execute());compare(lambda c:c.sync())
        compare(lambda c:copy_cases.copy(c,'int4range_wire',b'3\tempty\n4\t(,)\n5\t["1","8"]\n'))
        compare(lambda c:copy_cases.copy(c,'int4range_wire (id)',b'6\n7\n'))
        query('SELECT COALESCE(id,NULL),COALESCE(value,NULL) FROM int4range_wire ORDER BY value,id')
        error(lambda c:copy_cases.copy(c,'int4range_wire',b'8\t[1,3)\n9\t[3,1)\n'),'22000')
        query('SELECT COALESCE(id,NULL),COALESCE(value,NULL) FROM int4range_wire ORDER BY id')
        # Existing NOT NULL diagnostics lack PostgreSQL's failing-row DETAIL.
        not_null=[]
        for c in clients:
            events=copy_cases.query(c,'INSERT INTO int4range_wire VALUES(10,NULL)')
            fields=[e['fields'] for e in events if e['tag']=='E']
            assert len(fields)==1 and fields[0]['C']=='23502',events
            not_null.append((fields[0]['C'],fields[0]['M']))
        assert not_null[0]==not_null[1],not_null
        query('DROP TABLE int4range_wire')
        print(f'int4range: {exact} exact protocol conversations, {len(texts)} text spellings, {len(wire_values)} binary encodings and {errors} SQLSTATE/primary/detail errors.')
        print('int4range: 1 NOT NULL SQLSTATE/primary check; existing missing failing-row DETAIL gap excluded from parity credit.')
    finally:
        for c in clients:c.close()
