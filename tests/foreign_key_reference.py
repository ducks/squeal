"""Inventory a plain Discourse dump and probe a fresh pinned PostgreSQL server."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import tempfile
import tomllib

from copy_cases import copy, error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT
from transaction_timeout_reference import reference


def inventory(path):
    # This recognizes only the captured pg_dump format. Never execute dump text.
    data = path.read_bytes()
    sql = data.decode()
    prefix = r'^ALTER TABLE ONLY public\.(\w+)\n    ADD CONSTRAINT \w+ '
    primary = set(re.findall(prefix + r'PRIMARY KEY \((\w+)\);$', sql, re.M))
    tables = dict(re.findall(r'^CREATE TABLE public\.(\w+) \(\n(.*?)^\);', sql, re.M | re.S))

    def column_type(table, column):
        match = re.search(rf'^    {column} (integer|bigint)\b', tables[table], re.M)
        if not match:
            raise ValueError(f'unknown key column type for {table}.{column}')
        return match[1]

    pattern = (prefix + r'FOREIGN KEY \((\w+)\) REFERENCES public\.(\w+)\((\w+)\)'
               r'(?: ON DELETE (CASCADE|SET NULL))?;$')
    keys = re.findall(pattern, sql, re.M)
    if not keys or len(keys) != sql.count('FOREIGN KEY') or len(keys) != sql.count('Type: FK CONSTRAINT;'):
        raise ValueError('unrecognized or missing foreign key declarations')
    types = Counter()
    for child, column, parent, target, _ in keys:
        if (parent, target) not in primary:
            raise ValueError(f'unexpected parent key {parent}.{target}')
        types[f'{column_type(child, column)} -> {column_type(parent, target)}'] += 1
    return dict(sha256=hashlib.sha256(data).hexdigest(), foreign_keys=len(keys),
                children=len({key[0] for key in keys}), parents=len({key[2] for key in keys}),
                types=types, on_delete=Counter(key[4] or 'NO ACTION' for key in keys))


def probe(client, version):
    cases = []

    def check(sql, code=None, expected=None, constraint=None, data=None):
        events = query(client, sql) if data is None else copy(client, 'child', data, chunk=1)
        actual = rows(events)
        assert error_code(events) == code, (sql, events)
        if expected is not None:
            assert actual == expected, (sql, expected, actual)
        if constraint is not None:
            assert [e['fields'].get('n') for e in events if e['tag'] == 'E'] == [constraint], events
        cases.append(dict(sql=sql, copy_data=data.decode() if data else None,
                          rows=actual, events=events))

    check("SELECT split_part(current_setting('server_version'), ' ', 1)", expected=[[version]])
    check('CREATE TABLE parent (id integer)')
    check('CREATE TABLE child (id integer, ref bigint)')
    add = 'ALTER TABLE ONLY public.child ADD CONSTRAINT child_fk FOREIGN KEY (ref) REFERENCES public.parent(id)'
    check(add, '42830')
    check('CREATE INDEX ordinary ON parent (id)')
    check('CREATE UNIQUE INDEX partial ON parent (id) WHERE id IS NOT NULL')
    check(add, '42830')
    check('CREATE UNIQUE INDEX eligible ON parent (id)')
    check(add)
    check('DROP INDEX eligible', '2BP01')
    check('ALTER TABLE child DROP CONSTRAINT child_fk')
    check('DROP INDEX eligible')
    check('ALTER TABLE parent ADD PRIMARY KEY (id)')
    check('CREATE TABLE wrong_type (ref text)')
    check('ALTER TABLE wrong_type ADD FOREIGN KEY (ref) REFERENCES parent(id)', '42804')

    check('INSERT INTO parent VALUES (1),(2),(3)')
    check('INSERT INTO child VALUES (1,1),(2,NULL),(3,99)')
    check(add, '23503', constraint='child_fk')
    check('INSERT INTO child VALUES (4,99)')
    check('DELETE FROM child WHERE ref=99 RETURNING ref', expected=[['99'], ['99']])
    check(add)
    check('INSERT INTO child VALUES (5,2),(6,99)', '23503', constraint='child_fk')
    check('INSERT INTO child VALUES (7,2147483648)', '23503', constraint='child_fk')
    check('COPY child FROM STDIN', '23503', constraint='child_fk', data=b'8\t2\n9\t99\n')
    select = 'SELECT id, ref FROM child ORDER BY id'
    check(select, expected=[['1', '1'], ['2', None]])
    check('COPY child FROM STDIN', data=b'10\t1\n11\t\\N\n')
    before = [['1', '1'], ['2', None], ['10', '1'], ['11', None]]
    check(select, expected=before)
    check('BEGIN')
    check('INSERT INTO parent VALUES (4)')
    check('INSERT INTO child VALUES (12,4)')
    check('INSERT INTO child VALUES (13,99)', '23503', constraint='child_fk')
    check('SELECT 1', '25P02')
    check('ROLLBACK')
    check(select, expected=before)
    check('INSERT INTO child VALUES (14,4)', '23503', constraint='child_fk')
    check('BEGIN')
    check('ALTER TABLE child DROP CONSTRAINT child_fk')
    check('INSERT INTO child VALUES (15,99)')
    check('ROLLBACK')
    check('INSERT INTO child VALUES (16,99)', '23503', constraint='child_fk')
    check('DROP TABLE parent', '2BP01')
    check('ALTER TABLE parent DROP CONSTRAINT parent_pkey', '2BP01')
    check('DELETE FROM parent WHERE id=1', '23503', constraint='child_fk')
    check('SELECT id FROM parent ORDER BY id', expected=[['1'], ['2'], ['3']])

    for action, after in [
        ('SET NULL', [['1', None], ['2', None], ['10', None], ['11', None]]),
        ('CASCADE', [['2', None], ['11', None]]),
    ]:
        check('ALTER TABLE child DROP CONSTRAINT child_fk')
        check(f'{add} ON DELETE {action}')
        check('BEGIN')
        check('DELETE FROM parent WHERE id=1')
        check(select, expected=after)
        check('ROLLBACK')
        check(select, expected=before)
    check('DELETE FROM parent WHERE id=1')
    check(select, expected=[['2', None], ['11', None]])
    check('DROP TABLE child')
    check('DROP TABLE parent')
    return cases


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--dump', type=Path, help='optional captured pg_dump file for inventory')
    args = parser.parse_args()
    pin = tomllib.loads((ROOT / 'upstream.toml').read_text())['postgresql']
    summary = inventory(args.dump) if args.dump else None
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as tmp:
        server = reference(Path(tmp))
        try:
            client = Client(server.port)
            try:
                cases = probe(client, pin['version'])
            finally:
                client.close()
        finally:
            server.kill()
    print(json.dumps(dict(reference_only=True, upstream_pass_credit=0, postgresql=pin,
                          inventory=summary, checks=len(cases), cases=cases), indent=2))


if __name__ == '__main__':
    main()
