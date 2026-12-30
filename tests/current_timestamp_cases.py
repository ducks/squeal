"""Compare clock invariants, not unrelated absolute timestamps across servers."""
import struct
import time
from extended_protocol_reference import Client
from sequence_value_cases import named_parse, named_bind
from sequence_default_cases import success
import copy_cases

QUERIES = [
    'SELECT CURRENT_TIMESTAMP = now(), CURRENT_TIMESTAMP(0) = now()::timestamptz(0)',
    'SELECT CURRENT_TIMESTAMP(3) = now()::timestamptz(3), CURRENT_TIMESTAMP(6) = now()',
    'SELECT CURRENT_TIMESTAMP IS NOT NULL, now() IN (CURRENT_TIMESTAMP)',
    'SELECT COALESCE(NULL::timestamptz,now()) = CURRENT_TIMESTAMP',
    "SELECT 'now'::regproc::oid",
]
SCRIPTS = []


def rows(events):
    success(events)
    return [[None if v is None else bytes.fromhex(v).decode() for v in e['value_hex']]
            for e in events if e['tag']=='D']


def binary_row(events):
    success(events)
    data=[e['value_hex'] for e in events if e['tag']=='D']
    assert len(data)==1,events
    return [struct.unpack('!q',bytes.fromhex(v))[0] for v in data[0]]


def micros():
    return time.time_ns()//1000 - 946684800000000


def check_protocol(reference_port,squeal_port):
    clients=[Client(reference_port),Client(squeal_port)]
    exact=0
    def query(sql):
        nonlocal exact
        events=[copy_cases.query(c,sql) for c in clients]
        frames=[success(e) for e in events]
        assert frames[0]==frames[1],(sql,events)
        exact+=1
        return events
    try:
        query("SET TimeZone='UTC'")
        for sql in QUERIES:
            query(sql)
        descriptions=[]
        for client in clients:
            before=micros()
            success(named_parse(client,'clock','SELECT CURRENT_TIMESTAMP, CURRENT_TIMESTAMP(3), now()'))
            after=micros()
            time.sleep(.02)
            success(named_bind(client,'clock',binary=True))
            description=client.describe('P')
            success(description)
            descriptions.append([e['columns'] for e in description if e['tag']=='T'])
            first,rounded,last=binary_row(client.execute())
            assert before<=first<=after,(before,first,after)
            assert first==last and rounded==((first+500)//1000)*1000,(first,rounded,last)
            success(client.sync())
            time.sleep(.02)
            before=micros()
            success(named_bind(client,'clock',binary=True))
            after=micros()
            second,_,_=binary_row(client.execute())
            assert first<second and before<=second<=after,(first,second,before,after)
            success(client.sync())
            # Explicit BEGIN owns the epoch despite later Parse/Bind/Execute and Sync.
            before=micros(); rows(copy_cases.query(client,'BEGIN')); after=micros()
            success(named_bind(client,'clock',binary=True))
            epoch,_,_=binary_row(client.execute()); success(client.sync())
            assert before<=epoch<=after,(before,epoch,after)
            time.sleep(.02)
            rows(copy_cases.query(client,"SET TimeZone='America/Los_Angeles'"))
            success(named_bind(client,'clock',binary=True))
            repeated,_,_=binary_row(client.execute()); success(client.sync())
            assert epoch==repeated,(epoch,repeated)
            assert rows(copy_cases.query(client,'SELECT now()::timestamp::timestamptz = now()'))==[['t']]
            assert copy_cases.error_code(copy_cases.query(client,'SELECT absent_clock_column'))=='42703'
            assert copy_cases.error_code(copy_cases.query(client,'SELECT now()'))=='25P02'
            rows(copy_cases.query(client,'ROLLBACK'))
        assert descriptions[0]==descriptions[1],descriptions

        query("SET TimeZone='UTC'")
        query('CREATE TABLE clock_defaults (id int, stamp timestamptz DEFAULT CURRENT_TIMESTAMP, local timestamp DEFAULT now(), rounded timestamptz(3) DEFAULT CURRENT_TIMESTAMP(3))')
        time.sleep(.02)
        query('BEGIN')
        query('INSERT INTO clock_defaults (id) VALUES (1),(2)')
        time.sleep(.02)
        for client in clients:
            success(copy_cases.copy(client,'clock_defaults (id)',b'3\n4\n'))
        result=query('SELECT stamp = now(), local = now()::timestamp, rounded = CURRENT_TIMESTAMP(3) FROM clock_defaults ORDER BY id')
        assert rows(result[0])==[['t','t','t']]*4,result
        query('COMMIT')
        time.sleep(.02)
        query('BEGIN')
        query('INSERT INTO clock_defaults (id) VALUES (5)')
        result=query('SELECT stamp = now() FROM clock_defaults ORDER BY id')
        assert rows(result[0])==[['f']]*4+[['t']],result
        query('ROLLBACK')
        query('ALTER TABLE clock_defaults ALTER stamp SET DEFAULT CURRENT_TIMESTAMP(0)')
        query('BEGIN')
        query('INSERT INTO clock_defaults (id) VALUES (6)')
        result=query('SELECT stamp = CURRENT_TIMESTAMP(0) FROM clock_defaults WHERE id = 6')
        assert rows(result[0])==[['t']],result
        query('COMMIT')
        query('ALTER TABLE clock_defaults ALTER stamp DROP DEFAULT')
        query('INSERT INTO clock_defaults (id) VALUES (7)')
        result=query('SELECT stamp IS NULL FROM clock_defaults WHERE id=7')
        assert rows(result[0])==[['t']],result
        query('DROP TABLE clock_defaults')

        query('CREATE TABLE clock_plan (stamp timestamptz DEFAULT now())')
        for client in clients:
            success(named_parse(client,'insert_clock','INSERT INTO clock_plan DEFAULT VALUES'))
            success(client.sync())
        for iteration in range(2):
            time.sleep(.02)
            query('BEGIN')
            for client in clients:
                success(named_bind(client,'insert_clock'))
                success(client.execute()); success(client.sync())
            result=query('SELECT stamp = now() FROM clock_plan ORDER BY stamp')
            assert rows(result[0])==[['f']]*iteration+[['t']],result
            query('COMMIT')
        query('DROP TABLE clock_plan')

        # Sequence effects can coexist with clock defaults without pre-evaluation.
        query('CREATE SEQUENCE clock_ids')
        query("CREATE TABLE clock_effects (id int DEFAULT nextval('clock_ids'), stamp timestamp DEFAULT CURRENT_TIMESTAMP)")
        query('BEGIN'); query('INSERT INTO clock_effects DEFAULT VALUES')
        result=query('SELECT id=1, stamp=now()::timestamp FROM clock_effects')
        assert rows(result[0])==[['t','t']],result
        query('ROLLBACK'); query('DROP TABLE clock_effects'); query('DROP SEQUENCE clock_ids')
        for sql,code in [('SELECT CURRENT_TIMESTAMP()','42601'),('SELECT CURRENT_TIMESTAMP(-1)','42601'),
                         ('SELECT CURRENT_TIMESTAMP(1+1)','42601'),('SELECT now(1)','42883'),
                         ('SELECT "current_timestamp"()','42883')]:
            for client in clients:
                assert copy_cases.error_code(copy_cases.query(client,sql))==code,sql
        for client in clients:
            events=copy_cases.query(client,'SELECT CURRENT_TIMESTAMP(7) = CURRENT_TIMESTAMP')
            assert rows(events)==[['t']],events
            assert [e['fields']['C'] for e in events if e['tag']=='N']==['22023'],events
    finally:
        for client in clients:
            client.close()
    print(f'{exact} clock/default conversations matched exact frames; both engines passed transaction epoch, precision, binary metadata and prepared-reuse invariants.')
