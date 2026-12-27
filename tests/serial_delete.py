"""Compare serial defaults, generated keys and DELETE aliases through real sessions."""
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
        def check(sql, code=None, events=None):
            if events is None:
                events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            commands = [e['command'] for e in events if e['tag'] == 'C']
            details = [(e['fields']['M'], e['fields']['P'], e['fields']['H'])
                       for e in events if e['tag'] == 'E' and code == '42P01' and sql.startswith('DELETE')]
            results.append((sql, code, fields, commands, rows(events), details))

        if restarted:
            check('INSERT INTO items DEFAULT VALUES RETURNING id')
            check('SELECT id, label FROM items ORDER BY id')
            check('INSERT INTO items (id) VALUES (1)', '23505')
            check('DROP SEQUENCE items_id_seq', '2BP01')
            check('DROP TABLE items')
            check("SELECT nextval('items_id_seq')", '42P01')
            check("SELECT 'items_pkey'::regclass", '42P01')
            check("SELECT nextval('dupe_id_seq')")
            check('DROP TABLE dupe')
            check("SELECT nextval('dupe_id_seq1')", '42P01')
            check("SELECT nextval('dupe_id_seq')")
            return results

        check('CREATE TABLE items (id serial primary key, label text)')
        check("INSERT INTO items (label) VALUES ('keep'),('delete'),('third') RETURNING id")
        check("SELECT currval('items_id_seq')")
        check("INSERT INTO items VALUES (1, 'duplicate')", '23505')
        check("INSERT INTO items VALUES (NULL, 'bad')", '23502')
        check("DELETE FROM items t WHERE items.id=1", '42P01')
        check("DELETE FROM items AS t WHERE t.id=2 RETURNING t.id, t.label")
        sql = 'DELETE FROM public.items AS d WHERE d.id=$1 RETURNING d.id AS removed'
        check('parse', events=client.named_parse(sql, 'remove'))
        check('describe', events=client.named_describe('remove'))
        check('bind', events=client.named_bind('remove', values=(b'3',)))
        check('execute', events=client.named_execute())
        client.sync()
        check('BEGIN')
        check('INSERT INTO items DEFAULT VALUES RETURNING id')
        check('ROLLBACK')
        check('INSERT INTO items DEFAULT VALUES RETURNING id')
        check('BEGIN')
        check('CREATE TABLE provisional (id serial4 PRIMARY KEY)')
        check('INSERT INTO provisional DEFAULT VALUES RETURNING id')
        check('ROLLBACK')
        check("SELECT nextval('provisional_id_seq')", '42P01')
        check('CREATE TABLE sizes (a smallserial, b serial, c bigserial)')
        check('INSERT INTO sizes DEFAULT VALUES RETURNING a, b, c')
        check("SELECT setval('sizes_a_seq',32767)")
        check('INSERT INTO sizes DEFAULT VALUES', '2200H')
        check('DROP TABLE sizes')
        check("SELECT nextval('sizes_c_seq')", '42P01')
        check('CREATE SEQUENCE dupe_id_seq')
        check('CREATE TABLE dupe (id SERIAL PRIMARY KEY)')
        check('INSERT INTO dupe DEFAULT VALUES RETURNING id')
        check("SELECT currval('dupe_id_seq1')")
        check('CREATE TABLE clash (i serial, i int)', '42701')
        check("SELECT nextval('clash_i_seq')", '42P01')
        check('CREATE TABLE doublepk (x serial PRIMARY KEY,y int PRIMARY KEY)', '42P16')
        check('CREATE TABLE extra (x serial DEFAULT 1)', '42601')
        check('CREATE TABLE explicit (id int PRIMARY KEY)')
        check('INSERT INTO explicit VALUES (NULL)', '23502')
        check('DROP TABLE explicit')
        check('CREATE TABLE wide (id serial PRIMARY KEY, label text)')
        check("INSERT INTO wide (label) VALUES (repeat('x', 10000)) RETURNING id")
        check('SELECT id, label FROM wide')
        check('DELETE FROM wide d WHERE d.id = 1')
        check('DROP TABLE wide')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-serial-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, checkpoint=1000, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for a, b in zip(expected, actual, strict=True):
                assert a == b, (a, b)
            print(layout, len(actual), 'serial and alias comparisons matched PostgreSQL')
