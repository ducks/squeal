"""Compare UPDATE with PostgreSQL and verify recovered rows under both WAL layouts."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(label, events, code=None):
            assert error_code(events) == code, (label, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            commands = [e['command'] for e in events if e['tag'] == 'C']
            results.append((label, fields, params, rows(events), commands, code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        snapshot = 'SELECT id,a,b,label FROM widgets ORDER BY id'
        if restarted:
            check(snapshot)
            check('UPDATE widgets SET id=2 WHERE id=1', '23505')
            check("UPDATE widgets SET label='recovered' WHERE id=1 RETURNING label")
            check(snapshot)
            check('SELECT * FROM timers ORDER BY id')
            return results

        check('CREATE TABLE moves(id int, label text, enabled bool, CONSTRAINT positive CHECK (id>0))')
        check('ALTER TABLE moves ADD PRIMARY KEY (id)')
        check('CREATE UNIQUE INDEX moves_label ON moves (lower(label)) WHERE enabled')
        check("INSERT INTO moves VALUES (1,'x',true),(2,'y',true),(3,'X',false)")
        check('UPDATE moves SET id=0 WHERE id=3', '23514')
        check('UPDATE moves SET id=id+1', '23505')
        check('UPDATE moves SET enabled=true WHERE id=3', '23505')
        check('UPDATE moves SET enabled=false WHERE id=1')
        check('UPDATE moves SET enabled=true WHERE id=3')
        check('SELECT * FROM moves ORDER BY id')
        check('CREATE FUNCTION skip_move() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NULL; END$$')
        check('CREATE TRIGGER skip BEFORE INSERT OR UPDATE OF label ON moves '
              'FOR EACH ROW WHEN (new.enabled IS NOT NULL) EXECUTE FUNCTION skip_move()')
        check("UPDATE moves SET label='skipped' RETURNING id")
        check('UPDATE moves SET id=7 WHERE id=1 RETURNING id')
        check('SELECT * FROM moves ORDER BY id')
        check('CREATE TABLE widgets(id integer, a integer NOT NULL, b integer, label varchar(12))')
        check('ALTER TABLE widgets ADD CONSTRAINT widgets_pk PRIMARY KEY (id)')
        check("INSERT INTO widgets VALUES (1,10,20,'one'),(2,25,30,'two'),(3,40,NULL,NULL)")
        check('UPDATE public.widgets SET a=b,b=a WHERE widgets.id=1 RETURNING b,a,id,a')
        check('UPDATE widgets SET a=a+1 WHERE b>0')
        check('UPDATE widgets SET b=NULL WHERE id=4 RETURNING id')
        check('UPDATE widgets SET label=label')
        check(snapshot)
        check('UPDATE widgets SET missing=1', '42703')
        check('UPDATE widgets SET a=1,a=2', '42601')
        check('UPDATE widgets SET a=false', '42804')
        check('UPDATE widgets SET a=NULL WHERE id=1', '23502')
        check("UPDATE widgets SET label='longer than twelve'", '22001')
        check('UPDATE widgets SET id=9', '23505')
        check('UPDATE widgets SET a=b', '23502')
        check('UPDATE widgets SET a=a+2147483625', '22003')
        check('UPDATE widgets SET a=0 RETURNING missing', '42703')
        check(snapshot)
        check('BEGIN')
        check("UPDATE widgets SET label='temporary' WHERE id=1 RETURNING label")
        check('ROLLBACK')
        check(snapshot)
        sql = 'UPDATE widgets SET label=$1 WHERE id=$2 RETURNING id,label'
        record('parse', client.named_parse(sql, 'edit'))
        record('describe', client.named_describe('edit'))
        for values in [(b'edited', b'2'), (None, b'1'), (b'none', b'0')]:
            record('bind', client.named_bind('edit', values=values))
            record('execute', client.named_execute())
            client.sync()
        check(snapshot)

        check('CREATE TABLE timers(id integer, msecs integer NOT NULL)')
        check('INSERT INTO timers VALUES (1,10),(2,2147483640),(3,50)')
        batch = ('UPDATE timers t SET msecs=LEAST(t.msecs::bigint+x.msecs,2147483647) '
                 'FROM (SELECT 1 id, 70 msecs, 0 idx UNION ALL SELECT 2 id, 90 msecs, 1 idx) x '
                 'WHERE x.id=t.id RETURNING x.idx,t.msecs AS result')
        check(batch)
        check('SELECT * FROM timers ORDER BY id')
        check('UPDATE timers AS t SET msecs=x.id FROM (SELECT 5 id) AS x WHERE t.id=x.id RETURNING t.id')
        check('UPDATE timers t SET msecs=x.id FROM timers x WHERE x.id=t.id AND x.id=1 '
              'RETURNING t.msecs,x.msecs old_msecs')
        check('UPDATE timers t SET msecs=id FROM timers x', '42702')
        check('UPDATE timers t SET msecs=timers.id', '42P01')
        check('UPDATE timers t SET msecs=t.id FROM timers t', '42712')
        check('UPDATE timers SET msecs=1 FROM timers x RETURNING id', '42702')
        check('UPDATE timers SET extra=1 FROM (SELECT 1 extra) x', '42703')
        check('UPDATE timers t SET msecs=x.n FROM (SELECT 1 id,10 n UNION ALL SELECT 2,NULL) x '
              'WHERE x.id=t.id', '23502')
        check('SELECT * FROM timers ORDER BY id')
        check('BEGIN')
        check(batch.split(' RETURNING')[0])
        check('SELECT * FROM timers ORDER BY id')
        check('ROLLBACK')
        check('SELECT * FROM timers ORDER BY id')
        check('CREATE TABLE offsets (id int, delta int)')
        check('INSERT INTO offsets VALUES (1,4),(1,4),(2,NULL)')
        edit = ('UPDATE timers SET msecs=t.msecs+x.delta FROM timers t '
                'JOIN offsets x ON t.id=x.id JOIN widgets w ON x.id=w.id '
                'WHERE t.id=timers.id AND w.id=$1 RETURNING timers.msecs,t.msecs previous,x.delta')
        record('parse', client.named_parse(edit, 'joined'))
        record('describe', client.named_describe('joined'))
        client.sync()
        for delta in [7, 11]:
            check(f'UPDATE offsets SET delta={delta} WHERE id=1')
            record('bind', client.named_bind('joined', values=(b'1',)))
            record('execute', client.named_execute())
            client.sync()
        check('SELECT * FROM timers ORDER BY id')
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-update-') as temporary:
        base = Path(temporary)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, restarted=True)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            root = base / layout
            actual = []
            for restarted in [False, True]:
                server = Server(root, base, layout=layout, checkpoint=1000)
                try:
                    actual.extend(observe(server.port, restarted))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (layout, left, right)
            print(len(expected), 'UPDATE observations matched PostgreSQL with', layout, 'WAL')


if __name__ == '__main__':
    main()
