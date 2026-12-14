"""Precision/scale rounding, persisted typmods and exact decimal recovery."""
import shutil
import unittest
import storage
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases


class NumericTypmodStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    ok=storage.StorageTest.ok
    file=storage.StorageTest.file
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record

    def test_typmods_defaults_rounding_copy_and_rollback_recover(self):
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,'CREATE TABLE decimals (id int, n numeric(5,2) DEFAULT 1.235::numeric(5,2), neg numeric(2,-2) DEFAULT 150::numeric(2,-2), tiny numeric(2,4) DEFAULT 0.00125::numeric(2,4), legacy numeric DEFAULT 1.234500)')
                    self.ok(server,'INSERT INTO decimals(id) VALUES(1)')
                    expected='1|1.24|200|0.0013|1.234500\n'
                    self.assertEqual(self.ok(server,'SELECT * FROM decimals ORDER BY id'),expected)
                    self.ok(server,'ALTER TABLE decimals ALTER n SET DEFAULT 9.995::numeric(5,2)')
                    self.ok(server,'ALTER TABLE decimals ALTER neg SET DEFAULT -150::numeric(2,-2)')
                    self.ok(server,'ALTER TABLE decimals ALTER tiny SET DEFAULT -0.00125::numeric(2,4)')
                    self.ok(server,'INSERT INTO decimals(id) VALUES(2)')
                    expected+='2|10.00|-200|-0.0013|1.234500\n'
                    client=Client(server.port);self.addCleanup(client.close)
                    success(copy_cases.copy(client,'decimals',b'3\t12.345\t249\t0.00005\t123.000\n'))
                    expected+='3|12.35|200|0.0001|123.000\n'
                    self.assertEqual(copy_cases.error_code(copy_cases.copy(client,'decimals',b'4\t1.23\t200\t0.0001\t1\n5\t999.995\t200\t0.0001\t1\n')),'22003')
                    self.assertEqual(self.ok(server,'SELECT * FROM decimals ORDER BY id'),expected)
                    success(copy_cases.query(client,'BEGIN'))
                    success(copy_cases.query(client,'INSERT INTO decimals(id) VALUES(4)'))
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM decimals ORDER BY id'),expected)
                    for sql in ['INSERT INTO decimals(id,n) VALUES(4,999.995)', 'INSERT INTO decimals(id,neg) VALUES(4,9950)', 'INSERT INTO decimals(id,tiny) VALUES(4,0.00995)']:
                        self.assertNotEqual(server.query(sql).returncode,0)
                    self.assertEqual(self.ok(server,'SELECT * FROM decimals ORDER BY id'),expected)
                    self.ok(server,'INSERT INTO decimals(id) VALUES(4)')
                    expected+='4|10.00|-200|-0.0013|1.234500\n'
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM decimals ORDER BY id'),expected)
                    server.kill()

    def test_invalid_stored_typmods_and_nonconforming_values_fail_closed(self):
        mutations=[
            ('column_precision_zero', lambda t:t['columns'][0].update(ty={'NumericModified':{'precision':0,'scale':2}})),
            ('column_precision_large', lambda t:t['columns'][0].update(ty={'NumericModified':{'precision':1001,'scale':2}})),
            ('column_scale_high', lambda t:t['columns'][0].update(ty={'NumericModified':{'precision':5,'scale':1001}})),
            ('column_scale_low', lambda t:t['columns'][0].update(ty={'NumericModified':{'precision':5,'scale':-1001}})),
            ('default_precision_zero', lambda t:t['defaults']['0'].update(ty={'NumericModified':{'precision':0,'scale':2}})),
            ('default_scale_high', lambda t:t['defaults']['0'].update(ty={'NumericModified':{'precision':5,'scale':1001}})),
            ('default_fraction', lambda t:t['defaults']['0'].update(ty={'NumericModified':{'precision':5,'scale':2}},value={'Numeric':'1.235'})),
            ('default_overflow', lambda t:t['defaults']['0'].update(ty={'NumericModified':{'precision':5,'scale':2}},value={'Numeric':'1000.00'})),
            ('default_step_precision_zero', lambda t:t['defaults']['0']['steps'][0]['Cast'].update(target={'NumericModified':{'precision':0,'scale':2}})),
            ('default_step_scale_low', lambda t:t['defaults']['0']['steps'][0]['Cast'].update(target={'NumericModified':{'precision':5,'scale':-1001}})),
        ]
        for index,value,label in [(0,'1.235','row_fraction'),(0,'1000.00','row_precision'),(1,'150','row_negative_scale'),(1,'10000','row_negative_precision'),(2,'0.0100','row_tiny_precision')]:
            def mutation(table,index=index,value=value):
                for row in table['rows']:row[index]={'Numeric':value}
            mutations.append((label,mutation))
        for checkpoint in [1,1000]:
            root=self.path/f'source-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,'CREATE TABLE decimals(n numeric(5,2) DEFAULT 1.20::numeric(5,2), neg numeric(2,-2) DEFAULT 200::numeric(2,-2), tiny numeric(2,4) DEFAULT 0.0012::numeric(2,4))')
            self.ok(server,'INSERT INTO decimals DEFAULT VALUES')
            server.kill()
            for name,mutation in mutations:
                with self.subTest(checkpoint=checkpoint,mutation=name):
                    corrupt=self.path/f'corrupt-{checkpoint}-{name}'
                    shutil.copytree(root,corrupt)
                    def mutate(catalog):
                        table=catalog['tables'].get('decimals')
                        if table:mutation(table)
                    self.rewrite_catalog_records(corrupt,'checkpoint' if checkpoint==1 else 'wal',mutate)
                    self.fails_startup(corrupt,'recover database')


if __name__=='__main__':unittest.main()
