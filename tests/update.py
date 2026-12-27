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
            return results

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
