"""Compare information_schema domain input and text results with pinned PostgreSQL."""
import argparse
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation, literal, text_array
from catalog_cases import FIELDS
from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


DOMAINS = [
    ('cardinal_number', 12437, ['+002', '0', '2147483647']),
    ('character_data', 12440, ['hello, world', '', 'NULL']),
    ('sql_identifier', 12442, ['Mixed Case', 'x' * 70]),
    ('time_stamp', 12448, ['2020-01-01 12:34:56.516+00', '2001-02-03 10:00:00+02']),
    ('yes_or_no', 12450, ['YES', 'NO']),
]


def observe(port, restart=False):
    results = []
    with closing(Client(port)) as client:
        def check(sql, state=None):
            events = query(client, sql)
            assert error_code(events) == state, (sql, events)
            if state:
                results.append((sql, state))
                return
            fields = [(c['oid'], c['length'], c['modifier']) for event in events
                      if event['tag'] == 'T' for c in event['columns']]
            results.append((sql, fields, rows(events)))

        read = "SELECT n, label, identifier, answer, nums, stamp IS NULL FROM domain_values ORDER BY n::int4"
        if restart:
            check(read)
            return results
        check("SELECT oid, nspname FROM pg_namespace WHERE nspname='information_schema'")
        check("CREATE TABLE domain_values (n information_schema.cardinal_number, "
              "label information_schema.character_data, identifier information_schema.sql_identifier, "
              "answer information_schema.yes_or_no, nums information_schema.cardinal_number[], "
              "stamp information_schema.time_stamp)")
        check("INSERT INTO domain_values VALUES (2, 'two', 'Mixed', 'NO', '{1,NULL,2}', NULL)")
        check("INSERT INTO domain_values (n, answer) VALUES (1,'YES')")
        check("INSERT INTO domain_values (n) VALUES (3), (-1)", '23514')
        check("INSERT INTO domain_values (n, answer) VALUES (3,'YESx')", '22001')
        check("INSERT INTO domain_values (nums) VALUES ('{1,-1}')", '23514')
        check("SELECT '-1'::information_schema.cardinal_number::text", '23514')
        check(read)
        oids = ', '.join(f'{oid - 1}, {oid}' for _, oid, _ in DOMAINS)
        check(f'SELECT {FIELDS}, t.typinput::oid FROM pg_type AS t '
              f'WHERE t.oid IN ({oids}) ORDER BY t.oid')
        for name, oid, values in DOMAINS:
            ty = f'information_schema.{name}'
            for value in values:
                expr = f'{literal(value)}::{ty}'
                check(f'SELECT {expr}, {expr}::text')
            check(f'SELECT NULL::{ty}, NULL::{ty}[]')
            array = literal(text_array([*values, None]))
            check(f'SELECT {array}::{ty}[], {array}::{ty}[]::text')
            # domain_in returns pseudo-type "any", which cannot display non-NULL input.
            check(f'SELECT domain_in({literal(values[0])}, {oid}, -1)', '0A000')
            check(f'SELECT domain_in(NULL, {oid}, -1)')

        check("SET TimeZone='America/Los_Angeles'")
        for name, oid, values in DOMAINS:
            value = '2020-06-01 12:34:56.516' if name == 'time_stamp' else values[0]
            for ident, text in [(oid, value), (oid-1, text_array([value, None]))]:
                sql = 'SELECT $1 AS value'
                results.append((name, ident, _conversation(client, sql, ident, text.encode(), 0, 0)))
        check("SET TimeZone='UTC'")
        for name, oid, value, state in [
            ('cardinal_number', 12437, '-1', '23514'),
            ('cardinal_number', 12437, '2147483648', '22003'),
            ('cardinal_number', 12437, 'abc', '22P02'),
            ('yes_or_no', 12450, 'yes', '23514'),
            ('yes_or_no', 12450, 'NO ', '23514'),
        ]:
            check(f'SELECT {literal(value)}::information_schema.{name}', state)
            check(f'SELECT {literal(text_array([None, value]))}::information_schema.{name}[]', state)
            check(f'SELECT domain_in({literal(value)}, {oid}, -1)', state)

        # Explicit casts truncate to varchar(3) before checking the constraint.
        check("SELECT 'YESx'::information_schema.yes_or_no")
        check("SELECT '{YESx}'::information_schema.yes_or_no[]", '22001')
        check("SELECT domain_in('YESx', 12450, -1)", '22001')
        check("SELECT domain_in('1', 23, -1)", '42804')
    return results


def qualify(reference_only=False):
    with tempfile.TemporaryDirectory(prefix='squeal-information-domains-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        if reference_only:
            for result in expected:
                print(*result)
            return
        for layout in ['append', 'preallocated']:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (layout, left, right)
        print(len(expected), 'information_schema domain comparisons')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--reference-only', action='store_true')
    qualify(parser.parse_args().reference_only)
