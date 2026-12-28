"""Compare explicit B-tree operator classes, errors and recovered positions."""
from contextlib import closing
import unittest

import storage
from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from transaction_timeout_reference import reference

KEYS = {
    'by_id': ('a int4_ops', 'a'),
    'by_name': ('b pg_catalog.name_ops', 'b'),
    'by_score': ('d float8_ops DESC NULLS LAST', 'd DESC NULLS LAST'),
    'by_text': ('c text_ops', 'c'),
    'by_mixed': ('c bpchar_ops, a int4_ops DESC', 'rtrim(c), a DESC'),
    'by_pattern': ('c text_pattern_ops', 'c'),
    'by_varchar': ('e varchar_ops', 'e'),
    'by_lower': ('lower(c) text_ops', 'lower(c)'),
}
CLASSES = """SELECT c.opcname,c.oid,c.opcintype,c.opckeytype,c.opcdefault,c.opcfamily,f.opfname
             FROM pg_opclass c JOIN pg_opfamily f ON c.opcfamily=f.oid
             WHERE c.opcmethod=403 AND c.opcname IN
             ('name_ops','int4_ops','text_ops','float8_ops','bpchar_ops','text_pattern_ops','varchar_ops')
             ORDER BY c.opcname"""


class Classes(unittest.TestCase):
    setUp = storage.StorageTest.setUp
    start = storage.StorageTest.start
    ok = storage.StorageTest.ok
    file = storage.StorageTest.file
    catalog_records = storage.StorageTest.catalog_records
    latest_catalog = storage.StorageTest.latest_catalog

    def observe(self, port, restart=False):
        observed = []
        with closing(NamedClient(port)) as client:
            def check(sql, state=None):
                events = query(client, sql)
                self.assertEqual(error_code(events), state, (sql, events))
                errors = [e['fields']['M'] for e in events if e['tag'] == 'E']
                observed.append((sql, rows(events), errors if state != '23505' else []))

            if not restart:
                check('CREATE TABLE probes (id int, payload text)')
                check('CREATE INDEX typed_key ON probes (id int4_ops)')
                check("INSERT INTO probes SELECT i, 'x' FROM generate_series(1,1200) i")
                check('ANALYZE probes')
                check('CREATE TABLE ix(pos int, a int, b name, c text, d float8, e varchar(5))')
                check("INSERT INTO ix VALUES (0,2,'z','x','NaN','zu'),(1,1,'A','x  ',1.5,'a')")
                for name, (key, _) in KEYS.items():
                    check(f'CREATE INDEX {name} ON ix USING btree ({key})')
                check('CREATE UNIQUE INDEX ix_unique ON ix (a pg_catalog.int4_ops)')
                check('INSERT INTO ix (a) VALUES (2)', '23505')
                check("INSERT INTO ix VALUES (2,NULL,NULL,NULL,NULL,NULL),(3,3,'Z','Ab',-2,'a')")
                for key, state in [
                    ('a int8_ops', '42804'), ('a pg_catalog.text_ops', '42804'),
                    ('b text_ops', '42804'), ('d float4_ops', '42804'),
                    ('a public.int4_ops', '42704'), ('a pg_catalog."INT4_OPS"', '42704'),
                    ('a missing.int4_ops', '3F000'), ('a int4_ops(foo=1)', '22023'),
                    ('a missing_ops(foo=1)', '42704'), ('b int4_ops(foo=1)', '42804'),
                    ('a int4_ops(foo=)', '42601'), ('a int4_ops(foo=1, bar=2)', '22023'),
                    ('a int4_ops()', '42601'), ('a desc int4_ops', '42601'),
                    ('a) INCLUDE (c text_ops', '42P17'),
                ]:
                    check(f'CREATE INDEX invalid_key ON ix ({key})', state)
            else:
                check("INSERT INTO ix VALUES (4,5,'Z','x ',2,'Z')")
            body = 'SELECT * FROM probes WHERE id>=1198 ORDER BY id DESC'
            check('EXPLAIN (COSTS OFF) ' + body)
            check(body)
            check(CLASSES)
            for name in KEYS:
                check(f"SELECT pg_get_indexdef('{name}'::regclass)")
        return observed

    def test_classes(self):
        pg = reference(self.path)
        self.addCleanup(pg.kill)
        expected = self.observe(pg.port)
        restarted = self.observe(pg.port, True)
        positions = {}
        with closing(NamedClient(pg.port)) as client:
            for name, (_, order) in KEYS.items():
                result = query(client, f'SELECT pos FROM ix ORDER BY {order}, pos')
                self.assertIsNone(error_code(result))
                positions[name] = [int(row[0]) for row in rows(result)]
        root = self.path / 'append'
        server = self.start(root, checkpoint=1000)
        self.assertEqual(self.observe(server.port), expected)
        server.kill()
        server = self.start(root, checkpoint=1)
        self.assertEqual(self.observe(server.port, True), restarted)
        server.kill()
        table = self.latest_catalog(root, 'checkpoint')['tables']['ix']
        self.assertEqual({i['name']: i['positions'] for i in table['ordered_indexes']}, positions)


if __name__ == '__main__':
    unittest.main()
