"""PostgreSQL UUID spellings, all-bit wire values and typed SQL behavior."""
import random
import socket
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases

ZERO='00000000-0000-0000-0000-000000000000'
ONES='ffffffff-ffff-ffff-ffff-ffffffffffff'
SAMPLE='00112233-4455-6677-8899-aabbccddeeff'
HEX=SAMPLE.replace('-','')


def literal(value):return "'"+value.replace("'","''")+"'"


def spelling(value,mask,braces=False,upper=False):
    groups=[value[i:i+4] for i in range(0,32,4)]
    text=''.join(group+('-' if i<7 and mask&(1<<i) else '') for i,group in enumerate(groups))
    if upper:text=text.upper()
    return '{'+text+'}' if braces else text


VALUES=[ZERO,ONES,SAMPLE,HEX,SAMPLE.upper(),'{'+SAMPLE+'}',spelling(HEX,127,True,True),spelling(HEX,85),spelling(HEX,42)]
QUERIES=[f'SELECT {literal(value)}::uuid, {literal(value)}::uuid::text' for value in VALUES]
QUERIES += [
    f"SELECT uuid_in('{HEX}'), pg_catalog.uuid_in(NULL)",
    f"SELECT '{HEX}'::text::uuid, '{HEX}'::varchar::uuid, '{HEX}'::name::uuid",
    f"SELECT '{HEX}'::uuid::name, '{HEX}'::uuid::varchar(8)",
    f"SELECT COALESCE(NULL::uuid,'{ZERO}'), NULLIF('{SAMPLE}'::uuid,'{HEX}'::uuid)",
    f"SELECT GREATEST('{ZERO}'::uuid,'{ONES}'::uuid), LEAST('{ZERO}'::uuid,'{ONES}'::uuid)",
    f"SELECT '{SAMPLE}'::uuid IN ('{ZERO}'::uuid,'{HEX}'::uuid)",
    f"SELECT pg_input_is_valid('{HEX}','uuid'), pg_input_is_valid('bad','uuid')",
    "SELECT * FROM pg_input_error_info('bad','uuid')",
    "SELECT oid,typname,typinput,typtype,typelem FROM pg_type WHERE oid=2950",
    f"CREATE TABLE uuid_values (id int, value uuid DEFAULT '{HEX}'::uuid)",
    'INSERT INTO uuid_values(id) VALUES(1)',
    f"INSERT INTO uuid_values VALUES(2,'{ZERO}'),(3,NULL),(4,'{ONES}'),(5,'{SAMPLE}')",
    'SELECT id,value FROM uuid_values ORDER BY value,id',
    'SELECT DISTINCT value FROM uuid_values ORDER BY value',
    f"SELECT id FROM uuid_values WHERE value='{HEX}'::uuid ORDER BY id",
    f"ALTER TABLE uuid_values ALTER value SET DEFAULT '{ONES}'::uuid",
    'INSERT INTO uuid_values(id) VALUES(6)',
    'SELECT * FROM uuid_values ORDER BY id',
    'DROP TABLE uuid_values',
]
SCRIPTS=[]


def check_protocol(reference_port,squeal_port):
    clients=[Client(reference_port),Client(squeal_port)]
    exact=0; errors=0
    def compare(call):
        nonlocal exact
        events=[success(call(c)) for c in clients]
        assert events[0]==events[1],events
        exact+=1
    def query(sql):compare(lambda c:copy_cases.query(c,sql))
    def error(call,code,primary=True):
        nonlocal errors
        observed=[]
        for c in clients:
            events=call(c)
            fields=[e['fields'] for e in events if e['tag']=='E']
            assert len(fields)==1 and fields[0]['C']==code,events
            observed.append(fields[0]['M'])
        if primary:assert observed[0]==observed[1],observed
        errors+=1
    try:
        for c in clients:c.sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        compare(lambda c:c.parse('SELECT $1::uuid',[2950]))
        compare(lambda c:c.describe('S'))
        # All 128 independently optional separators accepted by string_to_uuid.
        texts=[spelling(HEX,mask,braces=bool(mask&1),upper=bool(mask&2)) for mask in range(128)]
        for value in texts+[None]:
            for result_format in [0,1]:
                compare(lambda c:c.bind([value.encode() if value is not None else None],results=[result_format]))
                compare(lambda c:c.describe('P'));compare(lambda c:c.execute());compare(lambda c:c.sync())
        randomizer=random.Random(1872950)
        binary_values=[bytes(16),bytes([255])*16,bytes(range(16)),bytes(range(240,256))]
        binary_values += [randomizer.randbytes(16) for _ in range(64)]
        for value in binary_values+[None]:
            for result_format in [0,1]:
                compare(lambda c:c.bind([value],formats=[1],results=[result_format]))
                compare(lambda c:c.describe('P'));compare(lambda c:c.execute());compare(lambda c:c.sync())
        for a,b in zip(binary_values,reversed(binary_values)):
            left=literal(a.hex());right=literal(b.hex())
            query(f'SELECT {left}::uuid < {right}::uuid, {left}::uuid = {right}::uuid, {left}::uuid > {right}::uuid')
        invalid=['','bad',HEX[:-1],HEX+'0',' '+HEX,HEX+' ',HEX+'\n','{'+HEX,HEX+'}',
                 '{{'+HEX+'}}',HEX+'-',HEX[:2]+'-'+HEX[2:],HEX[:4]+'--'+HEX[4:],
                 HEX[:-1]+'g','猫'+HEX[1:]]
        compare(lambda c:c.parse('SELECT $1',[2950]))
        for value in invalid:
            error(lambda c:c.bind([value.encode()]),'22P02')
            compare(lambda c:c.sync())
            error(lambda c:copy_cases.query(c,'SELECT '+literal(value)+'::uuid'),'22P02')
            # A simple Query replaces the unnamed statement, so prepare again.
            compare(lambda c:c.parse('SELECT $1',[2950]))
        for length in [0,1,15,17,32]:
            error(lambda c:c.bind([bytes(length)],formats=[1]),'08P01' if length<16 else '22P03')
            compare(lambda c:c.sync())
        compare(lambda c:c.bind([bytes(range(16))],formats=[1],results=[1]))
        compare(lambda c:c.execute());compare(lambda c:c.sync())
        compare(lambda c:c.parse('SELECT $1,$2',[2950,2950]))
        error(lambda c:c.bind([bytes(16),bytes(17)],formats=[1]),'22P03')
        compare(lambda c:c.sync())
        compare(lambda c:c.parse('SELECT $1::uuid'))
        compare(lambda c:c.describe('S'))
        compare(lambda c:c.bind([HEX.encode()]));compare(lambda c:c.execute());compare(lambda c:c.sync())
        query(f"CREATE TABLE uuid_wire (id int, value uuid NOT NULL DEFAULT '{SAMPLE}'::uuid)")
        query('INSERT INTO uuid_wire(id) VALUES(1)')
        compare(lambda c:c.parse('INSERT INTO uuid_wire VALUES($1,$2)',[23,2950]))
        compare(lambda c:c.bind([b'2',bytes([255])*16],formats=[0,1]))
        compare(lambda c:c.execute());compare(lambda c:c.sync())
        compare(lambda c:copy_cases.copy(c,'uuid_wire',f'3\t{{{HEX.upper()}}}\n4\t{ZERO}\n'.encode()))
        query('SELECT COALESCE(id,NULL),COALESCE(value,NULL) FROM uuid_wire ORDER BY id')
        error(lambda c:copy_cases.copy(c,'uuid_wire',f'5\t{SAMPLE}\n6\tinvalid\n'.encode()),'22P02')
        query('SELECT COALESCE(id,NULL),COALESCE(value,NULL) FROM uuid_wire ORDER BY id')
        error(lambda c:copy_cases.query(c,'INSERT INTO uuid_wire VALUES(7,NULL)'),'23502')
        query('BEGIN');query(f"INSERT INTO uuid_wire VALUES(8,'{ZERO}')")
        error(lambda c:copy_cases.query(c,"INSERT INTO uuid_wire VALUES(9,'bad')"),'22P02')
        error(lambda c:copy_cases.query(c,'SELECT 1'),'25P02')
        query('ROLLBACK')
        query('SELECT COALESCE(id,NULL),COALESCE(value,NULL) FROM uuid_wire ORDER BY id')
        query('DROP TABLE uuid_wire')
        print(f'uuid: {exact} exact protocol conversations, 128 separator masks, {len(binary_values)} all-bit binary values and {errors} exact SQLSTATE/primary errors.')
    finally:
        for c in clients:c.close()
