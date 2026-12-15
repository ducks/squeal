"""Immutable enum declarations, declaration ordering and catalog-relative wire IDs."""
import socket
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases


def literal(value):return "'"+value.replace("'","''")+"'"


LABELS=['zebra','apple','',' spaced ','猫',"it's",'x'*63]
QUERIES=[
    "CREATE TYPE public.enum_order AS ENUM ('zebra','apple','middle')",
    "CREATE TYPE \"Enum.Mixed\" AS ENUM ('','Mixed','猫')",
    "CREATE TYPE enum_empty AS ENUM ()",
    "SELECT 'zebra'::enum_order,'apple'::public.enum_order,'猫'::\"Enum.Mixed\"",
    "SELECT 'zebra'::enum_order < 'apple'::enum_order,'middle'::enum_order > 'apple'::enum_order",
    "SELECT 'zebra'::enum_order='zebra'::enum_order,'zebra'::enum_order<>'apple'::enum_order,'zebra'::enum_order<='apple'::enum_order,'apple'::enum_order>='zebra'::enum_order",
    "SELECT 'apple'::enum_order::text,'apple'::text::enum_order",
    "SELECT COALESCE(NULL::enum_order,'apple'),NULLIF('zebra'::enum_order,'zebra'::enum_order)",
    "SELECT LEAST('zebra'::enum_order,'apple'::enum_order),GREATEST('middle'::enum_order,'apple'::enum_order)",
    "SELECT 'apple'::enum_order IN ('middle'::enum_order,'apple'::enum_order)",
    "CREATE TABLE enum_rows(id int,value enum_order DEFAULT 'apple'::enum_order)",
    'INSERT INTO enum_rows(id) VALUES(1)',
    "INSERT INTO enum_rows VALUES(2,'middle'),(3,'zebra'),(4,NULL),(5,'apple')",
    'SELECT * FROM enum_rows ORDER BY value,id',
    'SELECT DISTINCT value FROM enum_rows ORDER BY value',
    "ALTER TABLE enum_rows ALTER value SET DEFAULT 'zebra'::enum_order",
    'INSERT INTO enum_rows(id) VALUES(6)',
    'SELECT * FROM enum_rows ORDER BY id','DROP TABLE enum_rows',
]
SCRIPTS=["BEGIN; CREATE TYPE enum_tx AS ENUM ('discard'); ROLLBACK; CREATE TYPE enum_tx AS ENUM ('kept'); SELECT 'kept'::enum_tx;\n"]


def check_protocol(reference_port,squeal_port):
    clients=[Client(reference_port),Client(squeal_port)]
    exact=errors=metadata=0
    def compare(call):
        nonlocal exact
        results=[success(call(c)) for c in clients]
        assert results[0]==results[1],results
        exact+=1
    def query(sql):compare(lambda c:copy_cases.query(c,sql))
    def error(call,code,primary=True):
        nonlocal errors
        results=[]
        for c in clients:
            events=call(c);fields=[e['fields'] for e in events if e['tag']=='E']
            assert len(fields)==1 and fields[0]['C']==code,events
            results.append(fields[0]['M'])
        if primary:assert results[0]==results[1],results
        errors+=1
    def oid(client,name):
        events=copy_cases.query(client,'SELECT oid FROM pg_type WHERE typname='+literal(name));success(events)
        rows=[e['value_hex'] for e in events if e['tag']=='D']
        assert len(rows)==1,events
        return int(bytes.fromhex(rows[0][0]))
    def describe(client,target,type_oid,fmt):
        nonlocal metadata
        events=client.describe(target);success(events)
        columns=[e['columns'] for e in events if e['tag']=='T']
        assert columns==[[dict(name='value',table=0,attribute=0,oid=type_oid,length=4,modifier=-1,format=fmt)]],events
        if target=='S':
            params=[e for e in events if e['tag']=='t']
            assert len(params)==1 and params[0]['body_hex']=='0001'+type_oid.to_bytes(4,'big').hex(),events
        metadata+=1
    try:
        for c in clients:c.sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        query('CREATE TYPE enum_wire AS ENUM ('+','.join(map(literal,LABELS))+')')
        query("SELECT COALESCE(typname,NULL) AS typname,COALESCE(typinput,NULL) AS typinput,COALESCE(typtype,NULL) AS typtype,COALESCE(typelem,NULL) AS typelem FROM pg_type WHERE typname='enum_wire'")
        oids=[oid(c,'enum_wire') for c in clients]
        for c,type_oid in zip(clients,oids):
            success(c.parse('SELECT $1 AS value',[type_oid]));describe(c,'S',type_oid,0)
        for value in LABELS+[None]:
            for fmt in [0,1]:
                for output in [0,1]:
                    compare(lambda c:c.bind([None if value is None else value.encode()],formats=[fmt],results=[output]))
                    for c,type_oid in zip(clients,oids):describe(c,'P',type_oid,output)
                    compare(lambda c:c.execute());compare(lambda c:c.sync())
        for c,type_oid in zip(clients,oids):
            success(c.parse('SELECT $1::enum_wire AS value'));describe(c,'S',type_oid,0)
        compare(lambda c:c.bind([None]));compare(lambda c:c.execute());compare(lambda c:c.sync())
        for bad in ['Zebra','zebra ','missing','x'*64]:
            for fmt in [0,1]:
                error(lambda c:c.bind([bad.encode()],formats=[fmt]),'22P02');compare(lambda c:c.sync())
        input_events=[]
        for c,type_oid in zip(clients,oids):
            events=copy_cases.query(c,f"SELECT enum_in('apple',{type_oid}) AS value")
            success(events)
            assert [e['columns'] for e in events if e['tag']=='T']==[[dict(name='value',table=0,attribute=0,oid=3500,length=4,modifier=-1,format=0)]],events
            input_events.append(success(events))
            metadata+=1
        assert input_events[0]==input_events[1],input_events
        exact+=1
        query('SELECT enum_in(NULL,NULL),anyenum_in(NULL)')
        error(lambda c:copy_cases.query(c,"SELECT anyenum_in('apple')"),'0A000')
        for expression in ["enum_in('apple',{oid})",'enum_in(NULL,NULL)']:
            for c,type_oid in zip(clients,oids):
                success(c.parse('SELECT '+expression.format(oid=type_oid)))
            compare(lambda c:c.bind([],results=[1]))
            error(lambda c:c.execute(),'42883');compare(lambda c:c.sync())
        compare(lambda c:c.parse('SELECT enum_in(NULL,NULL) LIMIT 0'))
        compare(lambda c:c.bind([],results=[1]));compare(lambda c:c.execute());compare(lambda c:c.sync())
        compare(lambda c:c.parse('SELECT $1',[3500]))
        compare(lambda c:c.bind([None]));compare(lambda c:c.execute());compare(lambda c:c.sync())
        for value in [None,b'apple']:
            error(lambda c:c.bind([value],formats=[1]),'42883');compare(lambda c:c.sync())
        error(lambda c:c.bind([b'apple']),'0A000');compare(lambda c:c.sync())
        query("CREATE TYPE enum_other AS ENUM ('zebra','apple')")
        error(lambda c:copy_cases.query(c,"SELECT 'zebra'::enum_wire='zebra'::enum_other"),'42883',False)
        for sql,code in [("CREATE TYPE enum_duplicate AS ENUM ('a','a')",'23505'),
                         ("CREATE TYPE enum_long AS ENUM ('"+'x'*64+"')",'42602'),
                         ("CREATE TYPE enum_wire AS ENUM ('a')",'42710')]:
            error(lambda c:copy_cases.query(c,sql),code)
        query("CREATE TYPE enum_duplicate AS ENUM ('valid')")
        query("CREATE TYPE enum_long AS ENUM ('valid')")
        query('BEGIN');query("CREATE TYPE enum_rolled_back AS ENUM ('discard')")
        aborted_oids=[oid(c,'enum_rolled_back') for c in clients]
        query('ROLLBACK')
        query("CREATE TYPE enum_rolled_back AS ENUM ('kept')")
        recreated_oids=[oid(c,'enum_rolled_back') for c in clients]
        assert all(old!=new for old,new in zip(aborted_oids,recreated_oids)),(aborted_oids,recreated_oids)
        query("SELECT 'kept'::enum_rolled_back::text")
        query("CREATE TABLE enum_wire_rows(id int,value enum_wire DEFAULT 'zebra'::enum_wire)")
        query('INSERT INTO enum_wire_rows(id) VALUES(1)')
        compare(lambda c:copy_cases.copy(c,'enum_wire_rows',b'2\tapple\n3\t\n4\t\\N\n'))
        compare(lambda c:copy_cases.copy(c,'enum_wire_rows (id)',b'5\n'))
        query('SELECT COALESCE(id,NULL),value::text FROM enum_wire_rows ORDER BY value,id')
        error(lambda c:copy_cases.copy(c,'enum_wire_rows',b'6\tapple\n7\tmissing\n'),'22P02')
        query('SELECT COALESCE(id,NULL),value::text FROM enum_wire_rows ORDER BY id')
        query('BEGIN');query("INSERT INTO enum_wire_rows VALUES(8,'apple')")
        error(lambda c:copy_cases.query(c,"INSERT INTO enum_wire_rows VALUES(9,'missing')"),'22P02')
        error(lambda c:copy_cases.query(c,'SELECT 1'),'25P02');query('ROLLBACK')
        query('SELECT COALESCE(id,NULL),value::text FROM enum_wire_rows ORDER BY id')
        query('DROP TABLE enum_wire_rows')
        query('CREATE SEQUENCE enum_mixed_ids START 10')
        query("CREATE TABLE enum_mixed(id bigint DEFAULT nextval('enum_mixed_ids'),value enum_wire DEFAULT 'zebra'::enum_wire)")
        query("INSERT INTO enum_mixed(value) VALUES('apple'::text::enum_wire),(DEFAULT),('zebra'::text::enum_wire)")
        query('INSERT INTO enum_mixed DEFAULT VALUES')
        compare(lambda c:c.parse('INSERT INTO enum_mixed(value) VALUES($1)'))
        compare(lambda c:c.bind([b'apple']));compare(lambda c:c.execute());compare(lambda c:c.sync())
        query('SELECT COALESCE(id,NULL),value::text FROM enum_mixed ORDER BY id')
        query("SELECT currval('enum_mixed_ids')")
        query('DROP TABLE enum_mixed');query('DROP SEQUENCE enum_mixed_ids')
        query('CREATE SEQUENCE enum_sequence_first')
        query("CREATE TYPE enum_sequence_first AS ENUM ('shared')")
        query("SELECT nextval('enum_sequence_first')")
        query("SELECT 'shared'::enum_sequence_first::text")
        query('DROP SEQUENCE enum_sequence_first')
        query("CREATE TYPE enum_type_first AS ENUM ('label')")
        error(lambda c:copy_cases.query(c,'CREATE SEQUENCE enum_type_first'),'42710')
        error(lambda c:copy_cases.query(c,'CREATE SEQUENCE missing_enum_schema.enum_type_first'),'3F000')
        query('CREATE TABLE enum_table_first(id int)')
        error(lambda c:copy_cases.query(c,"CREATE TYPE enum_table_first AS ENUM ('label')"),'42710')
        error(lambda c:copy_cases.query(c,'CREATE TABLE enum_type_first(id int)'),'42710')
        query('DROP TABLE enum_table_first')
        print(f'enum: {exact} exact protocol conversations; {metadata} per-server catalog-relative metadata assertions (dynamic OIDs not claimed identical); {errors} SQLSTATE/primary checks (cross-type operator checks SQLSTATE only).')
        print('enum: 2 per-server aborted enum OID non-reuse checks.')
    finally:
        for c in clients:c.close()
