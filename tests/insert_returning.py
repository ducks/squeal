"""Probe INSERT RETURNING against PostgreSQL 18.7."""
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
            commands = [e['command'] for e in events if e['tag'] == 'C']
            results.append((sql, fields, rows(events), commands, code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check('CREATE SEQUENCE widgets_id_seq')
        check("CREATE TABLE widgets(id integer DEFAULT nextval('widgets_id_seq'::regclass), label text)")
        check('ALTER TABLE widgets ADD CONSTRAINT widgets_pkey PRIMARY KEY (id)')
        check('INSERT INTO widgets DEFAULT VALUES RETURNING "id",label')
        check("INSERT INTO widgets(label) VALUES ('one'),('two') RETURNING label,id,id")
        check("INSERT INTO widgets(label) VALUES ('invalid') RETURNING missing", '42703')
        check('INSERT INTO widgets(id) VALUES (99),(1) RETURNING id', '23505')
        check('SELECT id,label FROM widgets ORDER BY id')
        check('BEGIN')
        check("INSERT INTO widgets(label) VALUES ('gone') RETURNING id")
        check('ROLLBACK')
        sql = 'INSERT INTO widgets(label) VALUES ($1) RETURNING id,label'
        record('parse', client.named_parse(sql, 'create_row'))
        record('describe', client.named_describe('create_row'))
        for value in (b'new', None):
            record('bind', client.named_bind('create_row', values=(value,)))
            record('execute', client.named_execute())
            client.sync()
        check('SELECT id,label FROM widgets ORDER BY id')
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-returning-') as temp:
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
        print(len(expected), 'RETURNING observations matched PostgreSQL')


if __name__ == '__main__':
    main()
