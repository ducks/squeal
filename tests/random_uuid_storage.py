"""Runtime random UUID defaults, durable rows and explicit entropy failures."""
import shutil
import unittest
import uuid
import storage
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases

CONSTANT='00112233-4455-4677-8899-aabbccddeeff'


class RandomUuidStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    ok=storage.StorageTest.ok
    file=storage.StorageTest.file
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record

    def assert_generated(self, text, count):
        rows=text.splitlines()
        self.assertEqual(len(rows),count)
        values=[row.split('|')[1] for row in rows]
        self.assertEqual(len(set(values)),len(values))
        for value in values:
            parsed=uuid.UUID(value)
            self.assertEqual(str(parsed),value)
            self.assertEqual(parsed.version,4)
            self.assertEqual(parsed.variant,uuid.RFC_4122)
        return values

    def entropy_error(self, events):
        fields=[e['fields'] for e in events if e['tag']=='E']
        self.assertEqual(len(fields),1,events)
        self.assertEqual((fields[0]['C'],fields[0]['M']),('XX000','could not generate random values'))

    def test_generated_rows_defaults_copy_and_rollback_recover(self):
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,'CREATE TABLE generated (id int, value uuid DEFAULT gen_random_uuid() NOT NULL)')
                    self.ok(server,'INSERT INTO generated(id) VALUES(1),(2)')
                    self.ok(server,'ALTER TABLE generated ALTER value SET DEFAULT uuidv4()::uuid')
                    client=Client(server.port);self.addCleanup(client.close)
                    success(copy_cases.copy(client,'generated (id)',b''))
                    success(copy_cases.copy(client,'generated (id)',b'3\n4\n'))
                    expected=self.ok(server,'SELECT * FROM generated ORDER BY id')
                    first=self.assert_generated(expected,4)
                    success(copy_cases.query(client,'BEGIN'))
                    success(copy_cases.query(client,'INSERT INTO generated(id) VALUES(5)'))
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM generated ORDER BY id'),expected)
                    self.ok(server,'INSERT INTO generated(id) VALUES(5),(6)')
                    restored=self.ok(server,'SELECT * FROM generated ORDER BY id')
                    self.assertEqual(self.assert_generated(restored,6)[:4],first)
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM generated ORDER BY id'),restored)
                    server.kill()

    def test_invalid_persisted_random_sources_fail_before_serving(self):
        mutations=[
            ('source',lambda d:d.update(source='other_random')),
            ('type',lambda d:d.update(ty='Text')),
            ('value',lambda d:d.update(value={'Uuid':CONSTANT})),
            ('sequence_id',lambda d:d.update(sequence_id=1)),
            ('invalid_cast',lambda d:d.update(steps=[{'Cast':{'target':'Int4','explicit':True}}])),
        ]
        for checkpoint in [1,1000]:
            root=self.path/f'source-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,'CREATE TABLE generated(value uuid DEFAULT gen_random_uuid() NOT NULL)')
            self.ok(server,'INSERT INTO generated DEFAULT VALUES')
            server.kill()
            for name,mutation in mutations:
                with self.subTest(checkpoint=checkpoint,mutation=name):
                    corrupt=self.path/f'corrupt-{checkpoint}-{name}'
                    shutil.copytree(root,corrupt)
                    def mutate(catalog):
                        table=catalog['tables'].get('generated')
                        if table:mutation(table['defaults']['0'])
                    self.rewrite_catalog_records(corrupt,'checkpoint' if checkpoint==1 else 'wal',mutate)
                    self.fails_startup(corrupt,'recover database')

    def test_entropy_fault_only_fires_during_evaluation(self):
        for layout in ['append','preallocated']:
            root=self.path/f'fault-{layout}'
            server=self.start(root,layout=layout,checkpoint=1)
            self.ok(server,'CREATE TABLE generated(id int, value uuid DEFAULT gen_random_uuid() NOT NULL)')
            self.ok(server,'INSERT INTO generated(id) VALUES(1)')
            expected=self.ok(server,'SELECT * FROM generated ORDER BY id')
            server.kill()
            server=self.start(root,binary=storage.FAULTS,fault='uuid_entropy')
            self.assertEqual(self.ok(server,'SELECT * FROM generated ORDER BY id'),expected)
            self.ok(server,'CREATE TABLE prepared_only(value uuid DEFAULT gen_random_uuid())')
            self.ok(server,'ALTER TABLE generated ALTER value SET DEFAULT uuidv4()::uuid')
            client=Client(server.port);self.addCleanup(client.close)
            self.ok(server,'CREATE TABLE projection_ids(id int)')
            self.ok(server,'INSERT INTO projection_ids VALUES(3),(1),(2)')
            projection=f"SELECT CASE WHEN id>2 THEN gen_random_uuid() ELSE '{CONSTANT}'::uuid END FROM projection_ids ORDER BY id"
            events=copy_cases.query(client,projection+' LIMIT 2')
            success(events)
            rows=[event['value_hex'] for event in events if event['tag']=='D']
            self.assertEqual(rows,[[CONSTANT.encode().hex()]]*2)
            self.entropy_error(copy_cases.query(client,projection+' OFFSET 2 LIMIT 1'))
            for sql in ['SELECT gen_random_uuid() LIMIT 0']:
                events=copy_cases.query(client,sql)
                success(events)
                self.assertFalse(any(event['tag']=='D' for event in events),events)
            for sql in [
                f"SELECT CASE WHEN false THEN gen_random_uuid() ELSE '{CONSTANT}'::uuid END",
                f"SELECT COALESCE('{CONSTANT}'::uuid,gen_random_uuid())",
            ]:
                events=copy_cases.query(client,sql)
                success(events)
                rows=[event['value_hex'] for event in events if event['tag']=='D']
                self.assertEqual(rows,[[CONSTANT.encode().hex()]])
            # PostgreSQL evaluates projections consumed by OFFSET, including
            # when the offset discards every available row.
            for sql in [
                'SELECT gen_random_uuid() FROM generated OFFSET 100',
                'SELECT gen_random_uuid() FROM generated ORDER BY id OFFSET 100',
                'SELECT DISTINCT gen_random_uuid() FROM generated OFFSET 100',
                'SELECT gen_random_uuid() AS u FROM generated ORDER BY u OFFSET 100',
            ]:
                self.entropy_error(copy_cases.query(client,sql))
            for sql in ['SELECT gen_random_uuid()', 'SELECT uuidv4()', 'INSERT INTO generated(id) VALUES(2)']:
                success(client.parse(sql));success(client.describe('S'))
                success(client.bind());success(client.describe('P'))
                self.entropy_error(client.execute());success(client.sync())
            success(copy_cases.copy(client,'generated (id)',b''))
            self.entropy_error(copy_cases.copy(client,'generated (id)',b'2\n3\n'))
            self.entropy_error(copy_cases.query(client,f"INSERT INTO generated VALUES(2,'{CONSTANT}'),(3,DEFAULT)"))
            self.assertEqual(self.ok(server,'SELECT * FROM generated ORDER BY id'),expected)
            success(copy_cases.query(client,'BEGIN'))
            self.entropy_error(copy_cases.query(client,'INSERT INTO generated(id) VALUES(2)'))
            self.assertEqual(copy_cases.error_code(copy_cases.query(client,'SELECT 1')),'25P02')
            success(copy_cases.query(client,'ROLLBACK'))
            self.assertEqual(self.ok(server,'SELECT * FROM generated ORDER BY id'),expected)
            server.kill()
            # Executable defaults, not generated values, survived the faulted run.
            server=self.start(root)
            self.ok(server,'INSERT INTO generated(id) VALUES(2)')
            self.assert_generated(self.ok(server,'SELECT * FROM generated ORDER BY id'),2)
            server.kill()


if __name__=='__main__':unittest.main()
