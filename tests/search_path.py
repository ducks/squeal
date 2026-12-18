"""Empty-path lookup and cached-plan lifetimes on real PostgreSQL and Squeal."""
import json
import tempfile
from pathlib import Path

from copy_cases import copy, error_code, query
from disabled_timeout import normalized
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': [], 'errors': [], 'upstream_pass_credit': 0, 'limits': ['RowDescription source table/attribute metadata excluded: Squeal reports zero.', 'User enum OIDs compared by declared type identity, not server-local numeric allocation.', 'Error cases compare SQLSTATE/primary message, not full frame ordering.']}
    enum_oids = [None, None]
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = None
        clients = []
        try:
            sq = Server(base / 'squeal', base)
            clients = [NamedClient(port) for port in (pg.port, sq.port)]

            def phase(label, action, expected=None, code=None):
                results = [action(client) for client in clients]
                assert all(error_code(r) == code for r in results), (label, results)
                if expected is not None:
                    assert all(rows(r) == expected for r in results), (label, results)
                if code is None:
                    def comparable(events, index):
                        result = normalized(events)
                        for n, event in enumerate(events):
                            if event['tag'] == 'T':
                                columns = [{k: v for k, v in col.items() if k not in ('table', 'attribute')} for col in event['columns']]
                                for col in columns:
                                    if col['oid'] == enum_oids[index]:
                                        col['oid'] = 'public.path_mood'
                                result[n] = ('T', columns)
                        return result
                    assert comparable(results[0], 0) == comparable(results[1], 1), (label, results)
                    report['comparisons'].append(label)
                else:
                    # Runtime SELECT errors have a separately recorded RowDescription gap.
                    diagnostics = [[(e['fields']['C'], e['fields']['M']) for e in r if e['tag'] == 'E'] for r in results]
                    assert diagnostics[0] == diagnostics[1], (label, diagnostics)
                    report['errors'].append({'label': label, 'diagnostics': diagnostics[0], 'events': results})
                return results

            def check(sql, expected=None, code=None):
                return phase(sql, lambda c: query(c, sql), expected, code)

            def parse(sql, name):
                phase('Parse ' + name, lambda c: c.named_parse(sql, name))

            def bind(name, portal='', values=(), code=None):
                phase('Bind ' + name + '/' + portal, lambda c: c.named_bind(name, portal, values), code=code)

            def execute(portal='', expected=None):
                phase('Execute ' + portal, lambda c: c.named_execute(portal), expected)

            def sync():
                phase('Sync', lambda c: c.sync())

            check('CREATE TABLE path_table (id integer)')
            check('INSERT INTO path_table VALUES (41)')
            check('CREATE SEQUENCE path_seq')
            check("CREATE TYPE path_mood AS ENUM ('quiet', 'loud')")
            for i, client in enumerate(clients):
                found = query(client, "SELECT oid FROM pg_type WHERE typname = 'path_mood'")
                assert error_code(found) is None and len(rows(found)) == 1, found
                enum_oids[i] = int(rows(found)[0][0])
            check("SELECT set_config('search_path', '', false)", [['']])
            check('SHOW search_path', [['']])
            check('SELECT id FROM path_table', code='42P01')
            check('SELECT id FROM public.path_table', [['41']])
            check('SELECT typname FROM pg_type WHERE oid = 23', [['int4']])
            for sql in ['CREATE TABLE bare_table (id integer)', 'CREATE SEQUENCE bare_seq', "CREATE TYPE bare_enum AS ENUM ('x')"]:
                check(sql, code='3F000')
            for sql in ['INSERT INTO path_table VALUES (42)', 'DROP TABLE path_table',
                        'ALTER TABLE path_table ALTER COLUMN id SET DEFAULT 7',
                        'COPY path_table FROM STDIN', 'DROP SEQUENCE path_seq',
                        'ALTER SEQUENCE path_seq OWNED BY public.path_table.id']:
                check(sql, code='42P01')
            check("SELECT 'path_table'::regclass", code='42P01')
            check("SELECT 'public.path_table'::regclass", [['public.path_table']])
            check("SELECT 'pg_type'::regclass", [['pg_type']])
            check("SELECT nextval('path_seq')", code='42P01')
            check("SELECT nextval('public.path_seq')", [['1']])
            check("SELECT 'quiet'::path_mood", code='42704')
            check("SELECT 'quiet'::public.path_mood", [['quiet']])
            check("SELECT pg_input_is_valid('quiet', 'path_mood')", code='42704')
            check("SELECT pg_input_is_valid('quiet', 'public.path_mood')", [['t']])
            check("SELECT * FROM pg_input_error_info('bad', 'public.path_mood')", [['invalid input value for enum public.path_mood: "bad"', None, None, '22P02']])
            check("CREATE TABLE public.bad_default (id bigint DEFAULT nextval('path_seq'::regclass))", code='42P01')
            check("CREATE TABLE public.good_default (id bigint DEFAULT nextval('public.path_seq'::regclass))")
            check('INSERT INTO public.good_default DEFAULT VALUES')
            check('SELECT id FROM public.good_default', [['2']])
            check('CREATE TABLE public.copied (mood public.path_mood)')
            phase('COPY qualified enum', lambda c: copy(c, 'public.copied', b'quiet\n'))
            check('SELECT mood::text FROM public.copied', [['quiet']])
            check('CREATE TABLE public.copy_ref (ref regclass)')
            unsupported = query(clients[1], 'COPY public.copy_ref FROM STDIN')
            assert error_code(unsupported) == '0A000', unsupported
            report['unsupported_regclass_copy'] = unsupported
            check('SET search_path = public')
            for name, sql, code in [
                ('read_table', 'SELECT id FROM path_table', '42P01'),
                ('regclass', "SELECT 'path_table'::regclass", '42P01'),
                ('enum', "SELECT 'quiet'::path_mood", '42704'),
                ('seq', "SELECT nextval('path_seq')", '42P01'),
                ('write', 'INSERT INTO path_table VALUES (99)', '42P01'),
            ]:
                parse(sql, name)
                sync()
                check("SET search_path = ''")
                phase('Describe reanalyzes ' + name, lambda c: c.named_describe(name), code=None if name == 'write' else code)
                sync()
                bind(name, code=code)
                sync()
                check('SET search_path = public')
            bind('read_table')
            execute(expected=[['41']])
            sync()
            parse('SELECT id FROM public.path_table WHERE id = $1', 'inferred')
            sync()
            check("SET search_path = ''")
            phase('Describe fixed inferred parameter', lambda c: c.named_describe('inferred'))
            bind('inferred', values=(b'41',))
            execute(expected=[['41']])
            sync()
            check('SET search_path = public')
            check('BEGIN')
            bind('read_table', 'held')
            bind('write', 'write_held')
            bind('regclass', 'reg_held')
            bind('enum', 'enum_held')
            bind('seq', 'seq_held')
            parse("SELECT set_config('search_path', '', false)", 'change')
            bind('change', 'change')
            execute('change', [['']])
            execute('held', [['41']])
            execute('write_held')
            execute('reg_held', [['public.path_table']])
            execute('enum_held', [['quiet']])
            execute('seq_held', [['3']])
            sync()
            check('SHOW search_path', [['']])
            check('SELECT id FROM public.path_table ORDER BY id', [['41'], ['99']])
            check('ROLLBACK')
            check('SHOW search_path', [['public']])
            check('SELECT id FROM path_table', [['41']])
            check('BEGIN')
            check("SELECT set_config('search_path', '', true)", [['']])
            check('SELECT id FROM public.path_table', [['41']])
            check('COMMIT')
            check('SHOW search_path', [['public']])
            check('BEGIN')
            check("SET search_path = ''")
            check('SELECT id FROM path_table', code='42P01')
            check('ROLLBACK')
            check('SELECT id FROM path_table', [['41']])
            # Session isolation and reset use actual independent connections.
            for client, port in zip(clients, (pg.port, sq.port)):
                other = NamedClient(port)
                try:
                    assert error_code(query(other, "SET search_path = ''")) is None
                    assert rows(query(client, 'SHOW search_path')) == [['public']]
                finally:
                    other.close()
            check("SET search_path = ''")
            check('RESET search_path')
            check('SHOW search_path', [['"$user", public']])
            report['independent_sessions'] = True
        finally:
            for client in clients:
                client.close()
            if sq is not None:
                sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
