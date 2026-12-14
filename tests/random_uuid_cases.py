"""Volatile UUID execution: deterministic protocol plus independently checked randomness."""
import socket
import struct
import uuid
from extended_protocol_reference import Client
from sequence_default_cases import success
from sequence_value_cases import named_parse
import copy_cases

ZERO='00000000-0000-0000-0000-000000000000'
QUERIES=[
    "SELECT 'gen_random_uuid'::regproc::oid, 'uuidv4'::regproc::oid",
    'SELECT gen_random_uuid() IS NOT NULL, pg_catalog.gen_random_uuid() IS NOT NULL, uuidv4() IS NOT NULL, pg_catalog.uuidv4() IS NOT NULL',
    f"SELECT CASE WHEN false THEN gen_random_uuid() ELSE '{ZERO}'::uuid END",
    f"SELECT COALESCE('{ZERO}'::uuid,gen_random_uuid())",
    'CREATE TABLE random_empty (id int, u uuid DEFAULT gen_random_uuid())',
    'SELECT * FROM random_empty',
    'ALTER TABLE random_empty ALTER u SET DEFAULT uuidv4()',
    'DROP TABLE random_empty',
]
SCRIPTS=[]


def bind_portal(client,statement,portal,binary=False):
    body=portal.encode()+b'\0'+statement.encode()+b'\0\0\0\0\0'+struct.pack('!HH',1,int(binary))
    client.send('B',body);client.send('H')
    return client.read_until({'2','E'})


def describe_portal(client,portal):
    client.send('D',b'P'+portal.encode()+b'\0');client.send('H')
    return client.read_until({'T','n','E'})


def execute_portal(client,portal):
    client.send('E',portal.encode()+b'\0'+struct.pack('!I',0));client.send('H')
    return client.read_until({'C','I','s','E'})


def check_protocol(reference_port,squeal_port):
    clients=[Client(reference_port),Client(squeal_port)]
    exact=0; random_calls=0; errors=0
    seen=[set(),set()]; stored=[{},{}]
    def compare(call):
        nonlocal exact
        events=[success(call(c)) for c in clients]
        assert events[0]==events[1],events
        exact+=1
    def query(sql):compare(lambda c:copy_cases.query(c,sql))
    def random_rows(call,columns,row_count,binary=False,table=None,ordered=False):
        nonlocal random_calls
        observed=[]
        for index,c in enumerate(clients):
            events=call(c);success(events)
            controls=[(e['tag'],e['body_hex']) for e in events if e['tag']!='D']
            data=[e['value_hex'] for e in events if e['tag']=='D']
            assert len(data)==row_count,(row_count,events)
            normalized=[];sort_values=[]
            for row in data:
                row=list(row);generated=[]
                for column in columns:
                    assert row[column] is not None,row
                    raw=bytes.fromhex(row[column])
                    if binary:
                        assert len(raw)==16,raw
                        value=uuid.UUID(bytes=raw)
                    else:
                        text=raw.decode();value=uuid.UUID(text)
                        assert str(value)==text,text
                    assert value.version==4 and value.variant==uuid.RFC_4122,value
                    generated.append(value.bytes)
                    row[column]='<independently-validated-v4-uuid>'
                if table is None:
                    for value in generated:
                        assert value not in seen[index],value
                        seen[index].add(value)
                else:
                    key=(table,row[0])
                    if key in stored[index]:assert stored[index][key]==generated,(key,generated)
                    else:
                        for value in generated:
                            assert value not in seen[index],value
                            seen[index].add(value)
                        stored[index][key]=generated
                sort_values.append(generated[0]);normalized.append(row)
            if ordered:assert sort_values==sorted(sort_values),sort_values
            observed.append((controls,normalized))
        assert observed[0]==observed[1],observed
        random_calls+=1
    def error(sql,code):
        nonlocal errors
        fields=[]
        for c in clients:
            events=copy_cases.query(c,sql)
            errors_found=[e['fields'] for e in events if e['tag']=='E']
            assert len(errors_found)==1 and errors_found[0]['C']==code,events
            fields.append(errors_found[0]['C'])
        assert fields[0]==fields[1];errors+=1
    try:
        for c in clients:c.sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        for sql in [
            'SELECT gen_random_uuid(), gen_random_uuid(), uuidv4(), pg_catalog.uuidv4()',
            'SELECT gen_random_uuid()::text, uuidv4()::text',
        ]:
            width=4 if '::text' not in sql else 2
            random_rows(lambda c:copy_cases.query(c,sql),range(width),1)
        query('CREATE TABLE random_sources(id int)')
        query('INSERT INTO random_sources VALUES '+','.join(f'({i})' for i in range(64)))
        random_rows(lambda c:copy_cases.query(c,'SELECT gen_random_uuid(),uuidv4() FROM random_sources'),[0,1],64)
        for sql in [
            'SELECT gen_random_uuid() AS u FROM random_sources ORDER BY u',
            'SELECT gen_random_uuid() AS u FROM random_sources ORDER BY gen_random_uuid()',
            'SELECT uuidv4() FROM random_sources ORDER BY uuidv4()',
            'SELECT DISTINCT gen_random_uuid() AS u FROM random_sources ORDER BY u',
        ]:
            random_rows(lambda c:copy_cases.query(c,sql),[0],64,ordered=True)
        query('BEGIN')
        compare(lambda c:named_parse(c,'random_select','SELECT gen_random_uuid(),uuidv4()'))
        for index,binary in enumerate([False,True,False,True]):
            portal=f'random_portal_{index}'
            compare(lambda c:bind_portal(c,'random_select',portal,binary))
            compare(lambda c:describe_portal(c,portal))
            random_rows(lambda c:execute_portal(c,portal),[0,1],1,binary=binary)
            # Completed SELECT portals return no additional rows or generated values.
            compare(lambda c:execute_portal(c,portal))
            compare(lambda c:c.sync())
        query('ROLLBACK')
        query('CREATE TABLE random_defaults(id int, a uuid NOT NULL DEFAULT gen_random_uuid(), b text NOT NULL DEFAULT gen_random_uuid()::text, c uuid NOT NULL DEFAULT uuidv4())')
        compare(lambda c:copy_cases.copy(c,'random_defaults(id)',b''))
        query('SELECT COALESCE(id,NULL),COALESCE(a,NULL),COALESCE(b,NULL),COALESCE(c,NULL) FROM random_defaults')
        query('INSERT INTO random_defaults(id) VALUES(1),(2),(3)')
        compare(lambda c:copy_cases.copy(c,'random_defaults(id)',b'4\n5\n6\n'))
        select='SELECT COALESCE(id,NULL),COALESCE(a,NULL),COALESCE(b,NULL),COALESCE(c,NULL) FROM random_defaults ORDER BY id'
        random_rows(lambda c:copy_cases.query(c,select),[1,2,3],6,table='defaults')
        random_rows(lambda c:copy_cases.query(c,select),[1,2,3],6,table='defaults')
        query('ALTER TABLE random_defaults ALTER a SET DEFAULT uuidv4()')
        compare(lambda c:named_parse(c,'random_insert','INSERT INTO random_defaults(id) VALUES(7)'))
        compare(lambda c:bind_portal(c,'random_insert',''))
        compare(lambda c:execute_portal(c,''));compare(lambda c:c.sync())
        random_rows(lambda c:copy_cases.query(c,select),[1,2,3],7,table='defaults')
        query('BEGIN');query('INSERT INTO random_defaults(id) VALUES(8),(9)');query('ROLLBACK')
        random_rows(lambda c:copy_cases.query(c,select),[1,2,3],7,table='defaults')
        query('INSERT INTO random_defaults(id) VALUES(8)')
        random_rows(lambda c:copy_cases.query(c,select),[1,2,3],8,table='defaults')
        query('CREATE SEQUENCE random_seq')
        query("CREATE TABLE random_mixed(id bigint DEFAULT nextval('random_seq'), u uuid DEFAULT gen_random_uuid(), label text)")
        query("INSERT INTO random_mixed(label) VALUES('one'),('two')")
        query('INSERT INTO random_mixed DEFAULT VALUES')
        mixed='SELECT COALESCE(id,NULL),COALESCE(u,NULL),COALESCE(label,NULL) FROM random_mixed ORDER BY id'
        random_rows(lambda c:copy_cases.query(c,mixed),[1],3,table='mixed')
        query("SELECT currval('random_seq')")
        query('BEGIN');query('INSERT INTO random_mixed DEFAULT VALUES');query('ROLLBACK')
        query("SELECT currval('random_seq')")
        query('INSERT INTO random_mixed DEFAULT VALUES')
        random_rows(lambda c:copy_cases.query(c,mixed),[1],4,table='mixed')
        for sql in ['SELECT gen_random_uuid(1)','SELECT uuidv4(NULL)']:
            error(sql,'42883')
        query('DROP TABLE random_mixed');query('DROP SEQUENCE random_seq')
        query('DROP TABLE random_defaults');query('DROP TABLE random_sources')
        print(f'random UUID: {exact} exact deterministic conversations; {random_calls} conversations compare control/metadata and independently validate v4 values; {len(seen[0])}/{len(seen[1])} distinct generated values; {errors} signature SQLSTATE checks.')
    finally:
        for c in clients:c.close()
