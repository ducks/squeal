"""Check correlated scalar projections against the pinned PostgreSQL reference."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import rows
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, [e.get('fields') for e in events])
            if code:
                msg = next(e['fields']['M'] for e in events if e['tag'] == 'E')
                results.append((sql, code, msg))
            else:
                columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                           for e in events if e['tag'] == 'T' for c in e['columns']]
                results.append((sql, columns, rows(events)))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE probe (id bigint, part int, active bool)")
        check("CREATE TABLE detail (id int, part int, importance int, label text)")
        check("INSERT INTO probe VALUES (1,1,true),(1,2,false),(2,2,true),"
              "(3,NULL,true),(4,4,NULL),(5,5,true),(NULL,7,true)")
        scalar = "(SELECT d.label FROM detail d WHERE d.id=p.id AND d.part=p.part AND p.active)"
        stmt = f"SELECT p.id,p.part,{scalar} FROM probe p ORDER BY p.id,p.part"
        check(stmt)
        check("INSERT INTO detail VALUES (1,1,8,'A'),(1,2,2,'B'),(2,2,1,NULL),"
              "(NULL,7,1,'null'),(3,NULL,1,'null part'),(4,4,1,'off'),(9,2,0,'unrelated')")
        check(stmt)
        check("SELECT p.id,(SELECT d.label FROM detail d WHERE p.id=d.id AND part=p.part "
              "AND d.importance>2) AS result FROM probe p ORDER BY p.id,p.part")
        check("SELECT (SELECT 8/d.importance FROM detail d WHERE p.id=d.id AND p.part=d.part) "
              "AS safe FROM probe p ORDER BY p.id,p.part")
        check("SELECT (SELECT d.label FROM detail d WHERE d.id=p.id AND p.part=d.part "
              "AND (p.active OR p.active IS NULL)) AS flag FROM probe p ORDER BY p.id,p.part")
        check("SELECT (SELECT p.label FROM detail p WHERE p.id=1 AND p.part=2) AS shadow "
              "FROM probe p LIMIT 1")
        check("SELECT (SELECT d.label FROM detail d WHERE d.id=p.id) AS many FROM probe p "
              "WHERE p.id=1", "21000")
        check("SELECT (SELECT d.label FROM detail d WHERE d.id=p.id) AS single FROM probe p "
              "WHERE p.id=2")
        check("SELECT (SELECT d.label FROM detail d WHERE d.id=p.id) FROM probe p WHERE false")
        check("INSERT INTO detail VALUES (2,2,1,NULL)")
        check(stmt, "21000")
        check("DELETE FROM detail WHERE id=2")
        check("INSERT INTO detail VALUES (1,2,2,'B')")
        check(stmt)
        check("CREATE TABLE weights (k int, bonus int)")
        check("INSERT INTO weights VALUES (1,10),(4,7)")
        check("SELECT p.id,(SELECT d.importance+w.bonus FROM detail d, weights w "
              "WHERE d.id=p.id AND w.k=p.part AND w.bonus<>d.importance AND d.part=1) "
              "AS weighted FROM probe p ORDER BY p.id,p.part")
        check("CREATE TABLE attrs (id int DEFAULT 2, title text, flag bool DEFAULT false, "
              "k int GENERATED ALWAYS AS IDENTITY, g int GENERATED ALWAYS AS (id*3+1) STORED)")
        discover = """
            SELECT a.attname, pg_catalog.format_type(a.atttypid, a.atttypmod),
              (SELECT pg_catalog.pg_get_expr(d.adbin, d.adrelid)
               FROM pg_catalog.pg_attrdef d
               WHERE d.adrelid = a.attrelid AND d.adnum = a.attnum AND a.atthasdef),
              a.attnotnull,
              (SELECT c.collname FROM pg_catalog.pg_collation c, pg_catalog.pg_type t
               WHERE c.oid = a.attcollation AND t.oid = a.atttypid AND a.attcollation <> t.typcollation) AS attcollation,
              a.attidentity, a.attgenerated
            FROM pg_catalog.pg_attribute a
            WHERE a.attrelid='attrs'::regclass AND a.attnum>0 AND NOT a.attisdropped
            ORDER BY a.attnum"""
        check(discover)
        check("ALTER TABLE attrs ALTER COLUMN title SET DEFAULT 'hello'")
        check(discover.replace("d.adbin, d.adrelid)", "d.adbin, d.adrelid, true)"))
        sql = f"SELECT {scalar} AS choice FROM probe p WHERE p.id=$1 AND p.part=1"
        for formats in [(), (1,)]:
            record(sql, client.parse(sql))
            record("describe", client.describe('S'))
            for key in [b'1', b'5']:
                record('bind', client.bind((key,), results=formats))
                record('describe', client.describe('P'))
                record('execute', client.execute())
                record('sync', client.sync())
        sql = ("SELECT (SELECT d.label FROM detail d WHERE d.id=p.id AND d.part=p.part "
               "AND d.importance>$1) AS label FROM probe p WHERE p.id=1 AND p.part=1")
        record(sql, client.parse(sql))
        record('describe', client.describe('S'))
        for threshold in [b'7', b'8']:
            record('bind', client.bind((threshold,)))
            record('execute', client.execute())
            record('sync', client.sync())
        check("SELECT (SELECT d.label FROM detail d WHERE d.id=p.id ORDER BY d.id) FROM probe p", "21000")
        check("SELECT p.id,(SELECT d.label FROM detail d WHERE d.id=p.id ORDER BY d.importance DESC LIMIT 1) "
              "FROM probe p ORDER BY p.id,p.part")
        if native:
            columns = ", ".join(f"c{i} int" for i in range(33))
            assert not error_code(query(client, f"CREATE TABLE wide ({columns})"))
            terms = " AND ".join(f"w.c{i}=d.id" for i in range(33))
            sql = f"SELECT (SELECT d.label FROM detail d WHERE {terms}) FROM wide w"
            assert error_code(query(client, sql)) == '54000'
            for body in ['d.label FROM detail d WHERE d.id=p.id LIMIT 1',
                         'count(*) FROM detail d WHERE d.id=p.id',
                         'random() FROM detail d WHERE d.id=p.id']:
                sql = f"SELECT (SELECT {body}) FROM probe p"
                assert error_code(query(client, sql)) == '0A000', sql
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-scalars-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'correlated scalar observations matched PostgreSQL')


if __name__ == '__main__':
    main()
