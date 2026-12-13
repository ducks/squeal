"""Wide schemas and high-index fields against independent PostgreSQL."""
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases

QUERIES=[]
SCRIPTS=[]
for width in [65,85,128]:
    columns=','.join(f'c{i} int DEFAULT {i+1}' for i in range(width))
    QUERIES += [f'CREATE TABLE wide{width} ({columns})',
                f'INSERT INTO wide{width} DEFAULT VALUES',
                f'SELECT * FROM wide{width}', f'DROP TABLE wide{width}']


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
        cols=','.join(f'c{i} int DEFAULT {i+1}'+(' NOT NULL' if i==127 else '') for i in range(128))
        query(f'CREATE TABLE wide_wire ({cols}, CONSTRAINT last_positive CHECK(c127>0))')
        compare(lambda c:c.parse('INSERT INTO wide_wire VALUES ('+','.join(f'${i+1}' for i in range(128))+')',[23]*128))
        compare(lambda c:c.bind([str(i+1).encode() for i in range(128)]))
        compare(lambda c:c.execute());compare(lambda c:c.sync())
        for bad,code in [(None,'23502'),(b'-1','23514')]:
            for c in clients:
                success(c.bind([b'1']*127+[bad]))
                assert copy_cases.error_code(c.execute())==code
                success(c.sync())
        compare(lambda c:c.bind([b'2']*128));compare(lambda c:c.execute());compare(lambda c:c.sync())
        query('INSERT INTO wide_wire DEFAULT VALUES')
        reverse=','.join(f'c{i}' for i in reversed(range(128)))
        query(f'INSERT INTO wide_wire ({reverse}) VALUES ('+','.join(str(i+1) for i in range(128))+')')
        compare(lambda c:copy_cases.copy(c,'wide_wire', ('\t'.join(str(i+3) for i in range(128))+'\n').encode()))
        selection='SELECT '+','.join(f'COALESCE(c{i},NULL) AS v{i}' for i in range(128))+' FROM wide_wire ORDER BY c0,c127'
        query(selection)
        compare(lambda c:c.parse(selection))
        for fmt in [0,1]:
            compare(lambda c:c.bind(results=[fmt]))
            compare(lambda c:c.describe('P'))
            compare(lambda c:c.execute());compare(lambda c:c.sync())
        query('DROP TABLE wide_wire')
        print(f'Wide schemas: {count} exact protocol conversations; four high-index constraint errors.')
    finally:
        for c in clients:c.close()
