"""Compare grouping keys and primary key dependencies with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for event in events if event['tag'] == 'T' for c in event['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE tags (id int, name text, slug text)")
        check("ALTER TABLE tags ADD CONSTRAINT tags_pk PRIMARY KEY (id)")
        check("CREATE TABLE stats (tag_id int, n int, active boolean)")
        check("SELECT n FROM stats GROUP BY n")
        check("INSERT INTO tags VALUES (1,'one','x'),(2,'two','y'),(3,'two','z')")
        check("INSERT INTO stats VALUES (2,3,true),(1,1,true),(1,2,false),(1,2,false),"
              "(2,NULL,false),(2,NULL,false),(NULL,3,true),(NULL,NULL,NULL),(NULL,NULL,NULL)")
        check("SELECT n FROM stats GROUP BY n ORDER BY n")
        check("SELECT n FROM stats GROUP BY n, n ORDER BY n")
        check("SELECT tag_id, active FROM stats WHERE n IS NOT NULL GROUP BY tag_id, active ORDER BY 1,2")
        check("SELECT DISTINCT n FROM stats GROUP BY n, tag_id ORDER BY 1 DESC LIMIT 2 OFFSET 1")
        check("SELECT active AS flag FROM stats GROUP BY flag ORDER BY flag")
        check("SELECT active AS flag FROM stats GROUP BY 1 ORDER BY 1")
        check("SELECT coalesce(n,0) AS x FROM stats GROUP BY coalesce(n,0) ORDER BY x")
        check("SELECT coalesce(n,0) IS NULL AS x FROM stats GROUP BY coalesce(n,0) ORDER BY x")
        check("SELECT 1 FROM stats GROUP BY n")
        check("SELECT n FROM stats WHERE false GROUP BY n")
        check("SELECT n FROM stats GROUP BY n LIMIT 0")
        check("SELECT 'one' AS k GROUP BY 1")
        check("SELECT name, slug FROM tags GROUP BY id ORDER BY id")
        check("SELECT t.* FROM tags t GROUP BY t.id ORDER BY t.id")
        check("SELECT t.id AS tag_id, t.name AS tag_name, t.slug AS tag_slug "
              "FROM stats s JOIN tags t ON s.tag_id=t.id WHERE s.n>0 GROUP BY t.id ORDER BY tag_name")
        check("SELECT t.name FROM tags t LEFT JOIN stats s ON t.id=s.tag_id GROUP BY t.id ORDER BY t.id")
        check("SELECT t.id,s.name FROM tags t JOIN tags s ON t.id=s.id GROUP BY t.id", '42803')
        check("SELECT t.name FROM tags t, stats s GROUP BY s.tag_id,t.id ORDER BY t.id,s.tag_id")
        check("CREATE TABLE pairs (tenant int, id int, name text)")
        check("ALTER TABLE pairs ADD CONSTRAINT pairs_pk PRIMARY KEY (tenant,id)")
        check("INSERT INTO pairs VALUES (1,2,'second'),(2,2,'other')")
        check("SELECT name FROM pairs GROUP BY id, tenant ORDER BY name")
        check("SELECT name FROM pairs GROUP BY id", '42803')
        check("SELECT name FROM pairs GROUP BY tenant", '42803')
        check("CREATE VIEW visible AS SELECT n,active FROM stats WHERE n IS NOT NULL")
        check("SELECT n FROM visible GROUP BY n ORDER BY n")
        check("SELECT n FROM stats GROUP BY tag_id", '42803')
        check("SELECT active AS n FROM stats GROUP BY n", '42803')
        check("SELECT n FROM stats GROUP BY n ORDER BY tag_id", '42803')
        check("SELECT n AS k,tag_id AS k FROM stats GROUP BY k", '42702')
        check("SELECT n FROM stats GROUP BY -1", '42P10')
        check("SELECT n FROM stats GROUP BY 0", '42P10')
        check("SELECT n FROM stats GROUP BY 2", '42P10')
        check("SELECT n FROM stats GROUP BY 'one'", '42601')
        check("SELECT n FROM stats GROUP BY missing", '42703')
        check("SELECT 1 FROM stats GROUP BY '{}'::json", '42883')
        check("SELECT n FROM stats GROUP BY n::json", '42846')
        sql = 'SELECT coalesce(n,$1::int) AS k FROM stats GROUP BY coalesce(n,$1::int) ORDER BY k'
        record('parse', client.named_parse(sql, 'grouped'))
        record('describe', client.named_describe('grouped'))
        for value in (b'8', b'3'):
            record('bind', client.named_bind('grouped', values=(value,)))
            record('execute', client.named_execute())
            client.sync()
        check("SELECT n FROM stats GROUP BY n HAVING n IS NULL")
        check("SELECT n FROM stats GROUP BY n HAVING count(*) > 2 OR min(tag_id)=max(tag_id) ORDER BY n")
        check("SELECT n, sum(tag_id) FROM stats GROUP BY n HAVING count(*) > 1 AND n > 1 ORDER BY n")
        check("SELECT n FROM stats GROUP BY n HAVING NOT (sum(tag_id) IS NULL) ORDER BY n")
        check("SELECT n FROM stats GROUP BY n HAVING bool_or(active) ORDER BY n")
        check("SELECT name FROM tags GROUP BY id HAVING slug='x'")
        check("SELECT count(*) FROM stats WHERE false HAVING count(*) = 0")
        check("SELECT 9 FROM stats WHERE false HAVING count(*) > 0")
        check("SELECT 1 FROM stats WHERE false HAVING true")
        check("SELECT 2 FROM stats HAVING false")
        check("SELECT 3 FROM stats HAVING NULL")
        check("SELECT 4 FROM stats WHERE 1/(n+(-1))>0 HAVING true")
        check("SELECT 1 FROM stats WHERE 1/(n+(-1)) > 0", '22012')
        check("SELECT -9/2, 1::int2/3::int2, 50::bigint/7, NULL::int/0")
        check("SELECT '-2147483648'::int / (n+(-2)) FROM stats WHERE n=1", '22003')
        check("SELECT 5 HAVING true")
        check("SELECT 6 HAVING count(*)=1")
        check("SELECT 7 FROM stats HAVING min(n)<max(n)")
        check("SELECT n FROM stats HAVING min(n)<max(n)", '42803')
        check("SELECT 1 FROM stats HAVING n>1", '42803')
        check("SELECT n FROM stats GROUP BY n HAVING tag_id>1", '42803')
        check("SELECT n AS k FROM stats GROUP BY n HAVING k>1", '42703')
        check("SELECT 1 HAVING 1", '42804')
        sql = 'SELECT n FROM stats GROUP BY n HAVING count(*) > $1::bigint ORDER BY n'
        record('parse having', client.named_parse(sql, 'having'))
        record('describe having', client.named_describe('having'))
        for value in (b'2', b'3'):
            record('bind having', client.named_bind('having', values=(value,)))
            record('execute having', client.named_execute())
            client.sync()
        check("SELECT -7%3,7%(-3),(-7)%(-3),6+7%4,20%6/2,14/2%4,NULL::integer%0")
        check("SELECT 8::smallint%3::smallint,8::smallint%3,8::bigint%3")
        check("SELECT '-9223372036854775808'::bigint % (-1)")
        check("SELECT upper('azé雪'),upper('mixed'::varchar),upper('ab'::char(4)),upper(NULL)")
        check("SELECT NULL%2, 1%NULL, '34'%5::bigint")
        sql = 'SELECT n%$1 FROM stats ORDER BY n'
        record('parse modulo', client.named_parse(sql, 'modulo'))
        record('describe modulo', client.named_describe('modulo'))
        record('bind modulo', client.named_bind('modulo', values=(b'2',)))
        record('execute modulo', client.named_execute())
        client.sync()
        check("SELECT n%2,count(*) FROM stats GROUP BY stats.n%2 ORDER BY stats.n%2")
        check("SELECT count(*) FROM stats GROUP BY n%2 ORDER BY n%2")
        check("SELECT id FROM tags ORDER BY upper(slug),id")
        check("SELECT upper(name),count(*) FROM tags GROUP BY upper(name) ORDER BY 1")
        check("SELECT 7%(n+(-1)) FROM stats WHERE n=1", '22012')
        for sql in [
            "SELECT count(*) FROM stats GROUP BY n ORDER BY tag_id",
            "SELECT count(*) FROM stats GROUP BY n ORDER BY n, stats.tag_id%2",
            "SELECT count(*) FROM tags GROUP BY slug ORDER BY upper(name)",
        ]:
            events = query(client, sql)
            assert error_code(events) == '42803', events
            error = next(e['fields'] for e in events if e['tag'] == 'E')
            results.append((sql, error['M'], error['P']))
        check("CREATE VIEW grouped AS SELECT n FROM stats GROUP BY n")
        check("SELECT n + 0 FROM grouped ORDER BY n")
        check("DROP VIEW grouped")
        if native:
            for sql, code in [
                ('SELECT n FROM stats GROUP BY ' + ','.join(['n'] * 129), '54000'),
                ('SELECT gen_random_uuid() GROUP BY 1', '0A000'),
                ('SELECT 1 FROM stats GROUP BY ()', '0A000'),
                ("SELECT set_config('search_path','',false) GROUP BY 1", '0A000'),
                ("SELECT nextval('seq') GROUP BY 1", '0A000'),
            ]:
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-group-by-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'data', base)
        try:
            actual = observe(server.port, True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'GROUP BY observations matched PostgreSQL')


if __name__ == '__main__':
    main()
