"""Compare trigger firing on INSERT and COPY with PostgreSQL across restarts."""
import json
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None, *, data=None, events=None):
            if data is not None:
                events = copy(client, sql, data, chunk=1)
                sql = f'COPY {sql} FROM STDIN'
            elif events is None:
                events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            tags = [e['command'] for e in events if e['tag'] == 'C']
            messages = [e['fields']['M'] for e in events if e['tag'] == 'E' and code == 'P0001']
            results.append((sql, code, tags, messages, rows(events)))

        select = 'SELECT * FROM visits ORDER BY id'
        drop = 'DROP TRIGGER filter_visit ON visits'
        if restarted:
            check(select)
            check('INSERT INTO visits VALUES (NULL,1),(12,1),(12,2)')
            check('visits', data=b'13\t1\n13\t2\n')
            check('INSERT INTO flags VALUES (1,false,true)', 'P0001')
            check('DROP FUNCTION hooks.filter_visit()', '2BP01')
            check(drop)
            check('DROP FUNCTION hooks.filter_visit()')
            check('INSERT INTO visits VALUES (14,1)')
            check(select)
            return results

        check('CREATE SCHEMA hooks')
        check('CREATE TABLE flags (id int, reply bool, topic bool)')
        # Define guards in reverse firing order. Either boolean value is guarded.
        for name, column in [('z_guard', 'topic'), ('a_guard', 'reply')]:
            check(f'CREATE FUNCTION hooks.{name}() RETURNS trigger LANGUAGE plpgsql '
                  f"AS $$BEGIN RAISE EXCEPTION '{column} forbidden'; END$$")
            check(f'CREATE TRIGGER {name} BEFORE INSERT OR UPDATE OF {column} ON public.flags '
                  f'FOR EACH ROW WHEN ((new.{column} IS NOT NULL)) EXECUTE FUNCTION hooks.{name}()')
        check('INSERT INTO flags VALUES (1,NULL,NULL),(2,false,true)', 'P0001')
        check('flags', 'P0001', data=b'3\t\\N\t\\N\n4\t\\N\tf\n')
        check('BEGIN')
        check('INSERT INTO flags VALUES (5,NULL,NULL)')
        check('INSERT INTO flags VALUES (6,true,NULL)', 'P0001')
        check('SELECT 1', '25P02')
        check('ROLLBACK')
        check('SELECT * FROM flags ORDER BY id')

        check('CREATE TABLE visits (id int NOT NULL, source smallint DEFAULT 2 NOT NULL)')
        check('CREATE UNIQUE INDEX visits_id ON visits (id)')
        check('CREATE FUNCTION hooks.filter_visit() RETURNS trigger LANGUAGE plpgsql '
              'AS $$BEGIN IF NEW.source = 1 THEN RETURN NULL; END IF; RETURN NEW; END$$')
        create = ('CREATE TRIGGER filter_visit BEFORE INSERT OR UPDATE OF source ON public.visits '
                  'FOR EACH ROW WHEN ((new.source = ANY (ARRAY[1, 2]))) '
                  'EXECUTE FUNCTION hooks.filter_visit()')
        check('BEGIN')
        check(create)
        check('ROLLBACK')
        check('INSERT INTO visits VALUES (1,1)')
        check('parse before attachment', events=client.named_parse('INSERT INTO visits VALUES (2,1)', 'visit'))
        check('sync', events=client.sync())
        check(create)
        check(create, '42710')
        check('bind after attachment', events=client.named_bind('visit'))
        check('execute after attachment', events=client.named_execute())
        check('sync', events=client.sync())
        check('INSERT INTO visits VALUES (NULL,1),(1,1),(2,2),(3,3)')
        check('INSERT INTO visits VALUES (4,2),(5,NULL)', '23502')
        check('INSERT INTO visits (id) VALUES (4)')
        check('visits', data=b'\\N\t1\n5\t1\n5\t2\n6\t3\n')
        check('visits', data=b'7\t2\n8\t\\N\n', code='23502')
        check('visits', data=b'7\t1\n8\t1\n')
        check(select)
        check('BEGIN')
        check('CREATE OR REPLACE FUNCTION hooks.filter_visit() RETURNS trigger LANGUAGE plpgsql '
              'AS $$BEGIN RETURN NULL; END$$')
        check('INSERT INTO visits (id) VALUES (7)')
        check('INSERT INTO visits VALUES (8,2),(9,3)')
        check(select)
        check('ROLLBACK')
        check('BEGIN')
        check(drop)
        check('INSERT INTO visits VALUES (10,1)')
        check('ROLLBACK')
        check('INSERT INTO visits VALUES (10,1),(11,2)')
        check(select)
    return results


def qualify():
    with tempfile.TemporaryDirectory(prefix='squeal-trigger-writes-') as temporary:
        base = Path(temporary)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, restarted=True)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                root = base / f'{layout}-{checkpoint}'
                actual = []
                for restarted in [False, True]:
                    server = Server(root, base, layout=layout, checkpoint=checkpoint)
                    try:
                        actual.extend(observe(server.port, restarted))
                    finally:
                        server.kill()
                for left, right in zip(expected, actual, strict=True):
                    assert left == right, (layout, checkpoint, left, right)
    return dict(comparisons=len(expected), restart_cases=4, upstream_pass_credit=0)


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
