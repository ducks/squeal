"""Compare immediate integer foreign keys with PostgreSQL across process restarts."""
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
        def check(sql, code=None, *, constraint=None, data=None, events=None):
            if data is not None:
                events = copy(client, sql, data, chunk=1)
                sql = f'COPY {sql} FROM STDIN'
            elif events is None:
                events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code == '23503':
                assert constraint is not None
                assert [e['fields'].get('n') for e in events if e['tag'] == 'E'] == [constraint], (sql, events)
            tags = [e['command'] for e in events if e['tag'] == 'C']
            results.append((sql, code, tags, rows(events)))

        add = ('ALTER TABLE ONLY public.child ADD CONSTRAINT child_fk '
               'FOREIGN KEY (ref) REFERENCES public.parent(id)')
        drop = 'ALTER TABLE child DROP CONSTRAINT child_fk'
        select = 'SELECT id, ref FROM child ORDER BY id'
        if restarted:
            check(select)
            check('INSERT INTO child VALUES (17,4)', '23503', constraint='child_fk')
            check('child', data=b'18\t1\n19\t4\n', code='23503', constraint='child_fk')
            check('INSERT INTO child VALUES (20,2)')
            check(select)
            check('INSERT INTO tree VALUES (8,7)', '23503', constraint='tree_fk')
            check('INSERT INTO links VALUES (3,4)', '23503', constraint='link_fk')
            check('DROP INDEX target_key', '2BP01')
            check('DROP TABLE parent', '2BP01')
            check('ALTER TABLE parent DROP CONSTRAINT parent_pk', '2BP01')
            check('DROP TABLE child')
            check('DROP TABLE parent')
            check('DROP TABLE tree')
            check('ALTER TABLE links DROP CONSTRAINT link_fk')
            check('DROP INDEX target_key')
            check('INSERT INTO links VALUES (3,4)')
            return results

        check('CREATE TABLE parent (id integer)')
        check('CREATE TABLE child (id integer, ref bigint)')
        check(add, '42830')
        check('CREATE INDEX ordinary ON parent (id)')
        check('CREATE UNIQUE INDEX partial_key ON parent (id) WHERE id IS NOT NULL')
        check(add, '42830')
        check('ALTER TABLE parent ADD CONSTRAINT parent_pk PRIMARY KEY (id)')
        check('CREATE TABLE wrong_type (ref text)')
        check('ALTER TABLE wrong_type ADD CONSTRAINT wrong_fk FOREIGN KEY (ref) REFERENCES parent(id)', '42804')

        check('INSERT INTO parent VALUES (1),(2)')
        check('INSERT INTO child VALUES (1,1),(2,NULL),(3,99)')
        check(add, '23503', constraint='child_fk')
        check('INSERT INTO child VALUES (4,99)')
        check('INSERT INTO parent VALUES (99)')
        check('BEGIN')
        check(add)
        check('ROLLBACK')
        check('parse before ADD', events=client.named_parse('INSERT INTO child VALUES (5,4)', 'orphan'))
        check('sync', events=client.sync())
        check(add)
        check(add, '42710')
        check('bind after ADD', events=client.named_bind('orphan'))
        check('execute after ADD', '23503', constraint='child_fk', events=client.named_execute())
        check('sync', events=client.sync())
        check('INSERT INTO child VALUES (5,2),(6,4)', '23503', constraint='child_fk')
        check('INSERT INTO child VALUES (7,2147483648)', '23503', constraint='child_fk')
        check('child', data=b'8\t2\n9\t4\n', code='23503', constraint='child_fk')
        check(select)
        check('child', data=b'10\t1\n11\t\\N\n')
        check(select)
        check('BEGIN')
        check('INSERT INTO parent VALUES (4)')
        check('INSERT INTO child VALUES (12,4)')
        check('INSERT INTO child VALUES (13,5)', '23503', constraint='child_fk')
        check('SELECT 1', '25P02')
        check('ROLLBACK')
        check(select)
        check('INSERT INTO child VALUES (14,4)', '23503', constraint='child_fk')
        check('BEGIN')
        check(drop)
        check('INSERT INTO child VALUES (15,4)')
        check('ROLLBACK')
        check('INSERT INTO child VALUES (16,4)', '23503', constraint='child_fk')
        check('DROP TABLE parent', '2BP01')
        check('ALTER TABLE parent DROP CONSTRAINT parent_pk', '2BP01')

        check('CREATE TABLE target (id bigint)')
        check('CREATE UNIQUE INDEX target_key ON target (id)')
        check('INSERT INTO target VALUES (2147483648),(NULL)')
        check('CREATE TABLE links (id int, ref bigint)')
        check('ALTER TABLE links ADD CONSTRAINT link_fk FOREIGN KEY (ref) REFERENCES target(id) ON DELETE CASCADE')
        check('DROP INDEX target_key', '2BP01')
        check('INSERT INTO links VALUES (1,2147483648),(2,NULL)')
        check('INSERT INTO links VALUES (3,3)', '23503', constraint='link_fk')

        # Immediate self-references may point forward within the same statement.
        check('CREATE TABLE tree (id integer, ref integer)')
        check('ALTER TABLE tree ADD PRIMARY KEY (id)')
        check('ALTER TABLE tree ADD CONSTRAINT tree_fk FOREIGN KEY (ref) REFERENCES tree(id) ON DELETE SET NULL')
        check('INSERT INTO tree VALUES (1,2),(2,1),(3,3)')
        check('tree', data=b'4\t5\n5\t1\n')
        check('INSERT INTO tree VALUES (6,7),(7,8)', '23503', constraint='tree_fk')
        check('SELECT id, ref FROM tree ORDER BY id')
    return results


def qualify():
    with tempfile.TemporaryDirectory(prefix='squeal-foreign-keys-') as temporary:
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
