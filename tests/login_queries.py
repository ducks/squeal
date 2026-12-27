"""Compare SQL required by password login against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code, [e['command'] for e in events if e['tag'] == 'C']))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check('CREATE TABLE networks (id int, addr inet)')
        check("INSERT INTO networks VALUES (1,'127.0.0.0/8'),(2,'127.0.0.1'),(3,'::/0'),(4,NULL),(5,'127.0.0.63/26')")
        check("SELECT * FROM networks WHERE '127.0.0.1' <<= addr ORDER BY masklen(addr) DESC LIMIT 1")
        check("SELECT masklen(addr), '127.0.0.64' <<= addr, '::1' <<= addr FROM networks ORDER BY id")
        check("SELECT '2001:db8::1'::inet <<= '2001:db8::/127'::inet, '2001:db8::2'::inet <<= '2001:db8::/127'::inet")
        check("SELECT '127.0.0.1/8'::inet <<= '127.0.0.1/24'::inet, '::1'::inet <<= '::1'::inet")
        check("SELECT masklen('::'), masklen(NULL::inet), '10.0.0.1'::inet <<= '0.0.0.0/0'::inet")
        check("SELECT '127.0.0.1' <<= '127.0.0.0/8'")
        check('SELECT masklen(1)', '42883')
        check("CREATE TABLE grants (id int, stamp timestamp(3), seen timestamptz, enabled boolean)")
        check("SELECT MAX(stamp), MIN(seen), BOOL_OR(enabled) FROM grants")
        check("INSERT INTO grants VALUES (1,'2025-03-04','2025-03-01',false),"
              "(2,NULL,NULL,NULL),(1,'2025-03-01','2024-12-01',true),(3,'infinity','infinity',false)")
        check("SELECT id,MAX(stamp), MIN(seen), BOOL_OR(enabled), COUNT(*) FROM grants GROUP BY id ORDER BY MAX(stamp)")
        check("SELECT MIN(stamp), MAX(seen), BOOL_OR(NULL::boolean) FROM grants")
        check("SELECT BOOL_OR(id) FROM grants", '42883')
        check("SELECT LENGTH('snow 雪'), LENGTH(NULL::text)")
        check("SELECT '2026-01-02'::timestamp - INTERVAL '1 MINUTE' * 1500")
        check("SELECT '2026-01-02'::timestamp - INTERVAL '2 days', INTERVAL '3 hours' * -2")
        check("SELECT '2026-01-02'::timestamp - INTERVAL '1 MINUTE' * COALESCE(id,3) FROM grants ORDER BY id")
        check('CREATE TABLE drafts (id int, data text, seq int)')
        check('CREATE TABLE sequences (id int, seq int)')
        draft = ('WITH d AS (SELECT data,seq FROM drafts WHERE id=1), s AS (SELECT seq FROM sequences WHERE id=1) '
                 'SELECT (SELECT seq FROM s), (SELECT data FROM d), (SELECT seq FROM d)')
        check(draft)
        check('INSERT INTO sequences VALUES (1,7)')
        check(draft)
        check("INSERT INTO drafts VALUES (1,'draft',7)")
        check(draft)
        check("INSERT INTO drafts VALUES (1,'duplicate',8)")
        check(draft, '21000')
        check('WITH d AS (SELECT data FROM drafts) SELECT (SELECT data FROM d)', '21000')
        check("SELECT LEAST(MIN(stamp),MAX(stamp)), COALESCE(MAX(id),0) FROM grants")
        check("SELECT COALESCE(MAX(id),0) FROM grants WHERE false")
        check("SELECT id FROM grants WHERE (SELECT COUNT(*) FROM sequences WHERE id=1)=1 ORDER BY id")
        check("UPDATE sequences SET seq=(SELECT COUNT(*) FROM drafts) WHERE id=1 RETURNING seq")
        check("SELECT id FROM grants WHERE (SELECT id FROM drafts)=1", '21000')
        check("SELECT " + ",".join(["id"] * 261) + " FROM grants WHERE id=2")
        check('CREATE TABLE counters (owner int, label text, n int)')
        check('CREATE UNIQUE INDEX counter_key ON counters (owner,label)')
        upsert = ("INSERT INTO counters (owner,label,n) VALUES (1,'first',1) "
                  "ON CONFLICT (label,owner) DO UPDATE SET n=counters.n+1 WHERE counters.owner=1 RETURNING n")
        check(upsert)
        check(upsert)
        check(upsert.replace('owner=1', 'owner=2'))
        check("INSERT INTO counters SELECT 1,'first',4 ON CONFLICT DO NOTHING RETURNING n")
        check("INSERT INTO counters SELECT 1,'second',5 ON CONFLICT DO NOTHING RETURNING n")
        check(upsert.replace('(label,owner)', '(owner)'), '42P10')
        check('SELECT * FROM counters ORDER BY label')
        check('BEGIN')
        check('SAVEPOINT edit')
        check(upsert)
        check('SAVEPOINT edit')
        check('SELECT missing', '42703')
        check('SELECT 1', '25P02')
        check('ROLLBACK TO edit')
        check('RELEASE SAVEPOINT edit')
        check('SELECT * FROM counters ORDER BY label')
        check('ROLLBACK TO SAVEPOINT edit')
        check('COMMIT')
        check('SELECT * FROM counters ORDER BY label')
        check("CREATE TABLE documents (id integer NOT NULL, body text, rev int DEFAULT 1, terms tsvector)")
        check("ALTER TABLE documents ADD CONSTRAINT documents_pkey PRIMARY KEY (id)")
        check("CREATE INDEX search_documents ON documents USING gin (terms)")
        write = ("INSERT INTO documents (id,body,terms) VALUES (1,'garden','basil:1A') "
                 "ON CONFLICT (id) DO UPDATE SET body=excluded.body, "
                 "rev=documents.rev + excluded.rev, terms=EXCLUDED.terms "
                 "WHERE excluded.id=documents.id RETURNING id,body,rev,terms")
        check(write)
        check(write.replace('garden', 'planter').replace('basil:1A', 'mint:2B'))
        check(write.replace('excluded.id=documents.id', 'excluded.id=9'))
        check(write.replace('excluded.body', 'body'), '42702')
        check(write.replace('excluded.body', 'excluded.missing'), '42703')
        check(write.replace('body=excluded.body', 'id=NULL'), '23502')
        check("SELECT * FROM documents")
        check("BEGIN")
        check(write)
        check("ROLLBACK")
        check("SELECT * FROM documents")
        check('CREATE TABLE memberships (member int, team int)')
        check('CREATE TABLE allowed (topic int, team int)')
        check('CREATE TABLE receipts (topic int, team int, seen int, stamp timestamp)')
        check('CREATE UNIQUE INDEX receipt_key ON receipts (topic,team)')
        check('INSERT INTO memberships VALUES (2,10),(3,20)')
        check('INSERT INTO allowed VALUES (1,10),(2,20)')
        source = ("INSERT INTO receipts (topic,team,seen,stamp) "
                  "SELECT a.topic,a.team,2,'2026-01-10' FROM allowed a "
                  "JOIN memberships m ON m.team=a.team WHERE m.member=2 AND a.topic=1 "
                  "ON CONFLICT(topic,team) DO UPDATE SET seen=3 RETURNING seen")
        check(source.replace('m.member=2', 'm.member=4'))
        check(source)
        check(source)
        check('SELECT * FROM receipts')
        check('INSERT INTO receipts (topic,team) SELECT topic,team FROM allowed ORDER BY topic DESC', '23505')
        check('SELECT COUNT(*) FROM receipts')
        check('INSERT INTO receipts (topic,team) SELECT topic FROM allowed WHERE false', '42601')
        check('INSERT INTO receipts (topic,team) SELECT topic,team FROM allowed WHERE topic=2 RETURNING team')
        check('INSERT INTO receipts SELECT topic+2,team,seen,stamp FROM receipts ORDER BY topic RETURNING topic')
        check('SELECT * FROM receipts ORDER BY topic')
        check("SELECT '2026-12-02 18:59:09 UTC'::timestamp, '2000-01-01 12:34:56.123456 utc'::timestamp")
        check("SELECT id FROM grants WHERE stamp > '2025-02-01 00:00:00 UTC' ORDER BY id")
        check('CREATE TABLE timers (id int, msecs int)')
        check('INSERT INTO timers VALUES (1,2147483600),(2,50)')
        check('UPDATE timers t SET msecs=LEAST(t.msecs::bigint+x.msecs,2^31-1) '
              'FROM (SELECT 1 id, 500 msecs, 0 idx UNION ALL SELECT 2 id, 10 msecs, 1 idx) x '
              'WHERE x.id=t.id RETURNING x.idx,t.msecs')
        check('SELECT * FROM timers ORDER BY id')
        for name, sql, values in [
            ('subnet', 'SELECT $1 <<= addr FROM networks ORDER BY id', (b'127.0.0.1',)),
            ('null_value', 'SELECT masklen($1)', (None,)),
        ]:
            record('parse', client.named_parse(sql, name))
            record('describe', client.named_describe(name))
            record('bind', client.named_bind(name, values=values))
            record('execute', client.named_execute())
            client.sync()
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-login-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'login SQL observations matched PostgreSQL')


if __name__ == '__main__':
    main()
