"""A shadowed public table must never receive an ALTER intended for another heap."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server


def check_targets(port):
    with closing(NamedClient(port)) as client:
        def check(sql, expected=None, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if expected is not None:
                assert rows(events) == expected, (sql, events)
            return rows(events)

        def rejected(name, code='0A000', supports_add=False):
            for action in ['ADD COLUMN b int', 'RENAME COLUMN a TO c', 'RENAME TO moved']:
                if supports_add and action.startswith('ADD'):
                    check('BEGIN')
                    check(f'ALTER TABLE {name} {action}')
                    check('SELECT * FROM s.x', [['2', None]])
                    check('SELECT * FROM public.x', [['1']])
                    check('ROLLBACK')
                else:
                    check(f'ALTER TABLE {name} {action}', code=code)

        def identities():
            return check("SELECT oid FROM pg_class WHERE relname = 'x' ORDER BY oid")

        check('CREATE SCHEMA s')
        check('CREATE TABLE public.x (a int)')
        check('INSERT INTO public.x VALUES (1)')
        check('CREATE TABLE s.x (a int)')
        check('INSERT INTO s.x VALUES (2)')
        original = identities()
        assert len(original) == 2 and original[0] != original[1], original
        check('SET search_path TO s,public')
        check('SELECT * FROM x', [['2']])
        rejected('x', supports_add=True)
        rejected('s.x', supports_add=True)
        check('SELECT * FROM public.x', [['1']])
        check('SELECT * FROM s.x', [['2']])
        assert identities() == original

        # Separately stored CTAS targets also shadow the public heap.
        check('CREATE TABLE public.snapshot (a int)')
        check('CREATE TABLE s.snapshot(a) AS SELECT generate_series(1,2)')
        rejected('snapshot')
        check('SELECT * FROM s.snapshot ORDER BY a', [['1'], ['2']])
        check('SELECT a FROM public.snapshot', [])

        check('CREATE TABLE public.other (a int)')
        check('BEGIN')
        check('CREATE TABLE s.other (a int)')
        check('ALTER TABLE other RENAME TO moved', code='0A000')
        check('ROLLBACK')
        check('SET search_path TO s')
        rejected('other', '42P01')
        check('SET search_path TO s,public')
        check('ALTER TABLE other ADD COLUMN b int')
        check('INSERT INTO public.other VALUES (3,4)')
        check('SELECT * FROM public.other', [['3', '4']])

        check('ALTER TABLE public.x ADD COLUMN b int')
        check('SET search_path TO public,s')
        check('ALTER TABLE x RENAME COLUMN a TO c')
        check('ALTER TABLE x RENAME TO moved')
        check('SELECT c,b FROM public.moved', [['1', None]])
        check('SELECT * FROM s.x', [['2']])
        assert check("SELECT oid FROM pg_class WHERE relname IN ('x','moved') ORDER BY oid") == original


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-scoped-alter-') as tmp:
        base = Path(tmp)
        server = Server(base / 'data', base)
        try:
            check_targets(server.port)
        finally:
            server.kill()
        print('Scoped ALTER TABLE shadowing and identity checks passed')
