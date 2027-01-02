"""Named CHECK behavior against independent PostgreSQL and Squeal processes."""
from extended_protocol_reference import Client
from sequence_default_cases import success
from sequence_value_cases import named_parse,named_bind
import copy_cases

QUERIES=[
    "CREATE TABLE checked_rows (id int, category int, archetype text DEFAULT 'regular', CONSTRAINT has_category CHECK (category IS NOT NULL OR archetype <> 'regular'), CONSTRAINT pm_category CHECK (category IS NULL OR archetype <> 'private_message'))",
    "INSERT INTO checked_rows VALUES (1,10,'regular'),(2,NULL,'private_message'),(3,NULL,NULL)",
    'SELECT * FROM checked_rows ORDER BY id',
    'DROP TABLE checked_rows',
    'CREATE TABLE checks_before (CONSTRAINT positive CHECK (n>0), n int)',
    'INSERT INTO checks_before VALUES (1),(NULL)',
    'SELECT n FROM checks_before ORDER BY n',
    'DROP TABLE checks_before',
    'CREATE TABLE check_casts (n int, flag bool, label varchar(10), CONSTRAINT typed CHECK (n::text <> label::text OR flag IS NOT FALSE))',
    "INSERT INTO check_casts VALUES (1,'t','1'),(2,'f','1'),(NULL,NULL,NULL)",
    'SELECT * FROM check_casts ORDER BY n',
    'DROP TABLE check_casts',
    'CREATE TABLE checks_unicode ("值" int, CONSTRAINT "正值" CHECK ("值">0))',
    'INSERT INTO checks_unicode VALUES (3)',
    'SELECT * FROM checks_unicode',
    'DROP TABLE checks_unicode',
]
SCRIPTS=[]


def check_protocol(reference_port,squeal_port):
    clients=[Client(reference_port),Client(squeal_port)]
    exact=0; errors=0
    def compare(call):
        nonlocal exact
        events=[call(c) for c in clients]
        assert success(events[0])==success(events[1]),events
        exact+=1
    def query(sql): compare(lambda c:copy_cases.query(c,sql))
    def error(sql,code,primary=True):
        nonlocal errors
        observed=[]
        for c in clients:
            events=copy_cases.query(c,sql)
            fields=[e['fields'] for e in events if e['tag']=='E']
            assert len(fields)==1 and fields[0]['C']==code,(sql,events)
            observed.append(fields[0]['M'])
        if primary: assert observed[0]==observed[1],(sql,observed)
        errors+=1
    try:
        query('CREATE TABLE inline_check (n int CHECK(n>0))')
        error('INSERT INTO inline_check VALUES (0)','23514')
        query('DROP TABLE inline_check')
        query('CREATE TABLE check_order (n int NOT NULL, CONSTRAINT z_last CHECK (n>10), CONSTRAINT a_first CHECK (n>0))')
        error('INSERT INTO check_order VALUES (-1)','23514')
        error('INSERT INTO check_order VALUES (NULL)','23502')
        error('INSERT INTO check_order VALUES (1)','23514')
        query('INSERT INTO check_order VALUES (11)')
        error('INSERT INTO check_order VALUES (12),(-1)','23514')
        query('SELECT COALESCE(n,NULL) FROM check_order')
        query('BEGIN')
        error('INSERT INTO check_order VALUES (0)','23514')
        error('SELECT 1','25P02')
        query('ROLLBACK')
        compare(lambda c: c.parse('INSERT INTO check_order VALUES ($1)',[23]))
        compare(lambda c: c.bind([b'20']))
        compare(lambda c: c.execute());compare(lambda c:c.sync())
        for c in clients:
            success(c.bind([b'-1']))
            events=c.execute()
            assert copy_cases.error_code(events)=='23514',events
            success(c.sync())
        compare(lambda c: c.bind([b'21']));compare(lambda c:c.execute());compare(lambda c:c.sync())
        for c in clients:
            events=copy_cases.copy(c,'check_order',b'30\n0\n31\n')
            assert copy_cases.error_code(events)=='23514',events
        query('SELECT COALESCE(n,NULL) FROM check_order ORDER BY n')
        compare(lambda c:copy_cases.copy(c,'check_order',b'30\n31\n'))
        query('SELECT COALESCE(n,NULL) FROM check_order ORDER BY n')
        query('DROP TABLE check_order')

        query('CREATE SEQUENCE checked_seq')
        query("CREATE TABLE checked_seq_rows (id bigint DEFAULT nextval('checked_seq'), n int, CONSTRAINT positive CHECK (n>0))")
        error('INSERT INTO checked_seq_rows (n) VALUES (1),(-1),(2)','23514')
        query("SELECT currval('checked_seq')")
        query('SELECT COALESCE(id,NULL) FROM checked_seq_rows')
        query('INSERT INTO checked_seq_rows (n) VALUES (2)')
        query('SELECT COALESCE(id,NULL),COALESCE(n,NULL) FROM checked_seq_rows')
        query('DROP TABLE checked_seq_rows');query('DROP SEQUENCE checked_seq')

        query('CREATE TABLE constant_check (n int, CONSTRAINT never CHECK (false))')
        error('INSERT INTO constant_check VALUES (NULL)','23514')
        query('DROP TABLE constant_check')
        query('CREATE TABLE null_check (n int, CONSTRAINT nullable CHECK (NULL))')
        query('INSERT INTO null_check VALUES (1),(NULL)');query('DROP TABLE null_check')
        error('CREATE TABLE bad_check (n int, CONSTRAINT x CHECK (missing>0))','42703',False)
        error('CREATE TABLE bad_check (n int, CONSTRAINT x CHECK (1))','42804')
        error('CREATE TABLE bad_check (n int, CONSTRAINT x CHECK (n>0), CONSTRAINT x CHECK (n<5))','42710')
        error('CREATE TABLE collision (n int CONSTRAINT same NOT NULL, CONSTRAINT same CHECK(n>0))','23505')
        query('CREATE TABLE generated (n int NOT NULL, CONSTRAINT generated_n_not_null CHECK(n>0))')
        query('INSERT INTO generated VALUES (1)');query('DROP TABLE generated')
        query('CREATE TABLE first (n int, CONSTRAINT same CHECK(n>0))')
        query('CREATE TABLE second (n int, CONSTRAINT same CHECK(n<0))')
        query('DROP TABLE first');query('DROP TABLE second')
        query('CREATE TABLE bad_check (n int)');query('DROP TABLE bad_check')
        query('BEGIN')
        query('CREATE TABLE rolled_check (n int, CONSTRAINT x CHECK (n>0))')
        query('INSERT INTO rolled_check VALUES (1)');query('ROLLBACK')
        query('CREATE TABLE rolled_check (n int, CONSTRAINT x CHECK (n<0))')
        query('INSERT INTO rolled_check VALUES (-1)');query('DROP TABLE rolled_check')
        query('CREATE TABLE local_check (n int, CONSTRAINT x CHECK(n>0) NO INHERIT)')
        error('INSERT INTO local_check VALUES (0)','23514')
        query('CREATE TABLE child_check () INHERITS(local_check)')
        query('INSERT INTO child_check VALUES (0)')
        query('DROP TABLE child_check')
        query('DROP TABLE local_check')
        for sql in [
            'CREATE TABLE unsupported_check (n int, CHECK(now() IS NOT NULL))',
            'CREATE TABLE unsupported_check (n int, CONSTRAINT x CHECK(now() IS NOT NULL))',
            'CREATE TABLE unsupported_check (n int, CONSTRAINT x CHECK(n>0) NOT VALID)',
        ]:
            events=copy_cases.query(clients[1],sql)
            assert copy_cases.error_code(events)=='0A000',(sql,events)
    finally:
        for c in clients:c.close()
    print(f'{exact} CHECK conversations matched exact frames; {errors} failures matched SQLSTATE (all except missing-column also matched primary message). Bind/COPY errors checked separately.')
