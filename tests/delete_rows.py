"""Compare single-table deletes, incoming references and recovery to PostgreSQL."""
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
        def check(sql, code=None, *, events=None):
            if events is None:
                events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            commands = [e['command'] for e in events if e['tag'] == 'C']
            details = [(e['fields']['n'], e['fields']['M'], e['fields']['D'])
                       for e in events if e['tag'] == 'E' and code == '23503']
            results.append((sql, code, rows(events), fields, commands, details))

        parents = 'SELECT id, label FROM parent ORDER BY id'
        children = 'SELECT id, ref FROM child ORDER BY id'
        if restarted:
            check(parents)
            check(children)
            check('DELETE FROM parent WHERE id = 2', '23503')
            check('DELETE FROM child RETURNING id, ref')
            check('DELETE FROM parent')
            check('DELETE FROM parent')
            check(parents)
            return results

        check('CREATE TABLE sessions (id int, owner_id int, age int)')
        check('INSERT INTO sessions VALUES (1,2,10),(2,2,11),(3,2,12),(4,3,13)')
        check('DELETE FROM sessions WHERE (sessions.id) IN '
              '(SELECT sessions.id FROM sessions WHERE owner_id=2 ORDER BY age DESC OFFSET 2) RETURNING id')
        check('UPDATE sessions SET age=age+5 WHERE id NOT IN (SELECT id FROM sessions WHERE owner_id=2) RETURNING id')
        check('DELETE FROM sessions WHERE id IN (SELECT id,age FROM sessions)', '42601')
        sql = 'DELETE FROM sessions WHERE id IN (SELECT id FROM sessions WHERE owner_id=$1 ORDER BY age LIMIT 1) RETURNING id'
        check('parse_nested', events=client.named_parse(sql, 'nested'))
        for owner in (b'2', b'2', b'3'):
            check('bind_nested', events=client.named_bind('nested', values=(owner,)))
            check('execute_nested', events=client.named_execute())
            client.sync()
        check('SELECT * FROM sessions ORDER BY id')
        check('CREATE TABLE parent (id integer, label text)')
        check('ALTER TABLE parent ADD PRIMARY KEY (id)')
        check('CREATE UNIQUE INDEX parent_label ON parent (label)')
        check('CREATE TABLE child (id integer, ref bigint)')
        check('ALTER TABLE child ADD CONSTRAINT child_fk FOREIGN KEY (ref) REFERENCES parent(id)')
        check("INSERT INTO parent VALUES (1,'a'),(2,'b'),(3,'c'),(4,'d')")
        check('INSERT INTO child VALUES (10,2),(11,NULL)')
        check('DELETE FROM missing', '42P01')
        check('DELETE FROM parent WHERE absent = 0', '42703')
        check('DELETE FROM parent RETURNING absent', '42703')
        check('DELETE FROM child WHERE ref <> 2 RETURNING ref')
        check('DELETE FROM parent WHERE id < 3 RETURNING id', '23503')
        check('UPDATE parent SET id = 9 WHERE id = 2', '23503')
        check('UPDATE child SET ref = 99 WHERE id = 10', '23503')
        check(children)
        check(parents)
        check('BEGIN')
        check('DELETE FROM child WHERE ref IS NULL RETURNING ref, id')
        check('DELETE FROM public.parent WHERE id = 1 RETURNING label, id, label')
        check(parents)
        check('ROLLBACK')
        check(children)
        check(parents)
        sql = 'DELETE FROM parent WHERE id = $1 RETURNING id, label'
        check('parse', events=client.named_parse(sql, 'remove'))
        check('describe', events=client.named_describe('remove'))
        for value in (b'1', b'1', None):
            check('bind', events=client.named_bind('remove', values=(value,)))
            check('execute', events=client.named_execute())
            client.sync()
        check("INSERT INTO parent VALUES (1,'a')")
        check('DELETE FROM parent WHERE id >= 3 RETURNING id')
        check(parents)
        check('CREATE TABLE tree (id integer, ref integer)')
        check('ALTER TABLE tree ADD PRIMARY KEY (id)')
        check('ALTER TABLE tree ADD CONSTRAINT tree_fk FOREIGN KEY (ref) REFERENCES tree(id)')
        check('INSERT INTO tree VALUES (1,2),(2,1),(3,3)')
        check('DELETE FROM tree WHERE id = 1', '23503')
        check('DELETE FROM tree WHERE id = 3 RETURNING id')
        check('DELETE FROM tree')
        check('SELECT id FROM tree')
    return results


def check_unsupported_actions(port):
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            return rows(events)

        check('INSERT INTO parent (id) VALUES (5),(6)')
        check('INSERT INTO child VALUES (12,6)')
        for action in ('CASCADE', 'SET NULL'):
            check('ALTER TABLE child DROP CONSTRAINT child_fk')
            check('ALTER TABLE child ADD CONSTRAINT child_fk FOREIGN KEY (ref) '
                  f'REFERENCES parent(id) ON DELETE {action}')
            check('DELETE FROM parent', '0A000')
            check('UPDATE parent SET id = 7 WHERE id = 6', '23503')
            assert check('SELECT id FROM parent ORDER BY id') == [['5'], ['6']]
            assert check('SELECT ref FROM child') == [['6']]
        check('DELETE FROM parent WHERE id = 5')
        check('DELETE FROM child USING parent WHERE child.ref = parent.id', '0A000')
        assert check('SELECT ref FROM child') == [['6']]


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-delete-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, restarted=True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restarted in (False, True):
                server = Server(base / layout, base, checkpoint=1000, layout=layout)
                try:
                    actual.extend(observe(server.port, restarted))
                    if restarted:
                        check_unsupported_actions(server.port)
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (layout, left, right)
            print(layout, len(expected), 'DELETE observations matched PostgreSQL and native guards passed')


if __name__ == '__main__':
    main()
