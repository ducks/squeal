"""Compare inline storage and low-fillfactor page allocation with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    observations = []
    with closing(NamedClient(port)) as c:
        def check(sql, code=None, events=None):
            if events is None:
                events = query(c, sql)
            assert error_code(events) == code, (sql, str(events)[:500])
            errors = [(e['fields']['M'], e['fields'].get('H')) for e in events if e['tag'] == 'E']
            tags = [e['command'] for e in events if e['tag'] == 'C']
            observations.append((sql, rows(events), tags, errors))

        policy = "SELECT attstorage FROM pg_attribute WHERE attrelid='pieces'::regclass AND attname='body'"
        size = "SELECT pg_relation_size('pieces'),pg_size_pretty(pg_relation_size('pieces'::regclass,'main'))"
        locations = 'SELECT id,ctid,length(body) FROM pieces ORDER BY id'
        if not restart:
            check('CREATE TABLE pieces(id int, body text) WITH (fillfactor=10)')
            check(policy)
            check('ALTER TABLE pieces ALTER COLUMN body SET STORAGE PLAIN')
            check(policy)
            check(size)
            check('INSERT INTO pieces (SELECT 1,NULL)')
            check("INSERT INTO pieces(id,body) (SELECT 2,repeat('w',1100)) RETURNING id")
            check(size)
            check(locations)
            check('INSERT INTO pieces VALUES (3,NULL)')
            check(size)
            check("INSERT INTO pieces (SELECT 4,repeat('d',8128))")
            check(size)
            check(locations)
            check("INSERT INTO pieces VALUES (5,repeat('b',8129))", '54000')
            check("UPDATE pieces SET body=repeat('w',8200) WHERE id=2", '54000')
            check(locations)
            check('BEGIN')
            check('ALTER TABLE pieces ALTER body SET STORAGE EXTERNAL')
            check(policy)
            check('ROLLBACK')
        check(policy)
        check(locations)
        check(size)
        if restart:
            check("SELECT pg_relation_size('pieces',NULL)")
            check("SELECT pg_relation_size('pieces','bad')", '22023')
            check('parse', events=c.named_parse("SELECT pg_relation_size('pieces', $1)", 'allocation'))
            check('bind', events=c.named_bind('allocation', values=(b'main',)))
            check('execute', events=c.named_execute())
            c.sync()
            check('ALTER TABLE pieces ALTER body SET STORAGE DEFAULT')
            check(policy)
            check('CREATE TABLE dense (id int)')
            check('INSERT INTO dense SELECT i FROM generate_series(1,226) i')
            check("SELECT pg_relation_size('dense','main')")
            check('INSERT INTO dense VALUES (227)')
            check("SELECT pg_relation_size('dense')")
            check('INSERT INTO dense (SELECT id FROM pieces WHERE id=1) RETURNING id')
            check('CREATE TABLE blobs(id int, data bytea)')
            check('ALTER TABLE blobs ALTER data SET STORAGE PLAIN')
            check("INSERT INTO blobs VALUES (5,decode(repeat('ca',8129),'hex'))", '54000')
            check("INSERT INTO blobs VALUES (6,decode(repeat('cc',5700),'hex'))")
            check("SELECT pg_relation_size('blobs','main')")
            check('SELECT id,ctid FROM blobs')
    return observations


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-plain-heap-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            db = Server(base / 'store', base)
            try:
                actual.extend(observe(db.port, restart))
            finally:
                db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'plain heap observations matched PostgreSQL')
