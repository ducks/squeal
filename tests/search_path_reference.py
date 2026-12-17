"""PostgreSQL-only namespace contract. These are not Squeal compatibility passes."""
import json
import struct
import tempfile
from pathlib import Path

import extended_wire as wire
from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import ROOT
from transaction_timeout_reference import reference


def rows(events):
    return [[None if v is None else bytes.fromhex(v).decode() for v in e['value_hex']]
            for e in events if e['tag'] == 'D']


class NamedClient(Client):
    def named_parse(self, sql, name):
        self.sock.sendall(wire.parse(sql, name=name.encode()))
        self.send('H')
        return self.read_until({'1', 'E'})

    def named_bind(self, statement, portal='', values=()):
        self.sock.sendall(wire.bind(values, statement=statement.encode(), portal=portal.encode()))
        self.send('H')
        return self.read_until({'2', 'E'})

    def named_describe(self, statement):
        self.send('D', b'S' + statement.encode() + b'\0')
        self.send('H')
        return self.read_until({'T', 'n', 'E'})

    def named_execute(self, portal=''):
        self.send('E', portal.encode() + b'\0' + struct.pack('!I', 0))
        self.send('H')
        return self.read_until({'C', 'E'})


def qualify():
    report = {'engine': 'PostgreSQL 18.7 reference only', 'squeal_pass_credit': 0,
              'cases': [], 'prepared_cases': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        pg = reference(Path(temporary))
        client = None
        try:
            client = NamedClient(pg.port)

            def check(sql, expected=None, code=None):
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
                if expected is not None:
                    assert rows(events) == expected, (sql, events)
                report['cases'].append({'sql': sql, 'rows': rows(events), 'sqlstate': code,
                                        'events': events})

            def phase(label, events, expected=None, code=None):
                assert error_code(events) == code, (label, events)
                if expected is not None:
                    assert rows(events) == expected, (label, events)
                report['prepared_cases'].append({'label': label, 'events': events})

            check('CREATE TABLE path_table (id integer)')
            check('INSERT INTO path_table VALUES (41)')
            check('CREATE SEQUENCE path_seq')
            check("CREATE TYPE path_mood AS ENUM ('quiet', 'loud')")
            check("SELECT set_config('search_path', '', false)", [['']])
            check('SHOW search_path', [['']])
            check('SELECT current_schemas(true)', [['{pg_catalog}']])
            check('SELECT current_schemas(false)', [['{}']])
            check('SELECT id FROM path_table', code='42P01')
            check('SELECT id FROM public.path_table', [['41']])
            check("SELECT typname FROM pg_type WHERE oid = 23", [['int4']])
            for sql in ['CREATE TABLE bare_table (id integer)', 'CREATE SEQUENCE bare_seq',
                        "CREATE TYPE bare_enum AS ENUM ('x')"]:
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
            check("CREATE TABLE public.bad_default (id bigint DEFAULT nextval('path_seq'::regclass))", code='42P01')
            check("CREATE TABLE public.good_default (id bigint DEFAULT nextval('public.path_seq'::regclass))")
            check('INSERT INTO public.good_default DEFAULT VALUES')
            check('SELECT id FROM public.good_default', [['2']])
            check('SET search_path = public')
            phase('parse unqualified table', client.named_parse('SELECT id FROM path_table', 'read_table'))
            phase('finish parse transaction', client.sync())
            check("SET search_path = ''")
            phase('Describe reanalyzes under empty path', client.named_describe('read_table'), code='42P01')
            phase('recover failed Describe', client.sync())
            phase('Bind reanalyzes unqualified table under empty path', client.named_bind('read_table'), code='42P01')
            phase('recover failed Bind', client.sync())
            check('SET search_path = public')
            phase('Bind after restoring public path', client.named_bind('read_table'))
            phase('Execute after restoring path', client.named_execute(), [['41']])
            phase('finish restored read', client.sync())
            phase('parse qualified table', client.named_parse('SELECT id FROM public.path_table', 'qualified'))
            phase('finish qualified parse', client.sync())
            check("SET search_path = ''")
            phase('qualified Bind under empty path', client.named_bind('qualified'))
            phase('qualified Execute under empty path', client.named_execute(), [['41']])
            phase('finish qualified read', client.sync())
            check('SET search_path = public')
            for name, sql, code in [
                ('regclass', "SELECT 'path_table'::regclass", '42P01'),
                ('enum', "SELECT 'quiet'::path_mood", '42704'),
            ]:
                phase('parse ' + name, client.named_parse(sql, name))
                phase('finish ' + name + ' parse', client.sync())
                check("SET search_path = ''")
                phase('reanalyze ' + name + ' on Bind', client.named_bind(name), code=code)
                phase('recover ' + name, client.sync())
                check('SET search_path = public')
            check('BEGIN')
            phase('bind portal before path change', client.named_bind('read_table', 'held'))
            phase('parse path change in same transaction', client.named_parse("SELECT set_config('search_path', '', false)", 'change_path'))
            phase('bind path change', client.named_bind('change_path', 'change'))
            phase('execute path change', client.named_execute('change'), [['']])
            phase('already-bound portal retains resolved table', client.named_execute('held'), [['41']])
            phase('Sync keeps explicit transaction open', client.sync())
            check('SHOW search_path', [['']])
            check('ROLLBACK')
            check('SHOW search_path', [['public']])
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
        finally:
            if client is not None:
                client.close()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
