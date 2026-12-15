"""Enum definitions, type identity, labels and defaults survive real process crashes."""
import shutil
import storage
import unittest
from extended_protocol_reference import Client
from sequence_default_cases import success
import copy_cases
from sequence_value_cases import named_parse,named_bind


class EnumStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    ok=storage.StorageTest.ok
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record
    file=storage.StorageTest.file
    last_delta=storage.StorageTest.last_delta

    def test_prepared_aborted_enum_references_fail_closed_after_recreation(self):
        server=self.start(self.path/'stale')
        self.ok(server,'CREATE TABLE sink(value text)')
        client=Client(server.port);self.addCleanup(client.close)
        success(copy_cases.query(client,'BEGIN'))
        success(copy_cases.query(client,"CREATE TYPE transient AS ENUM ('label')"))
        for name,sql in [
            ('hidden',"SELECT 'label'::transient='label'::transient"),
            ('skipped',"SELECT true OR 'label'::transient='label'::transient"),
            ('insert_text',"INSERT INTO sink VALUES('label'::transient::text)"),
        ]:
            success(named_parse(client,name,sql));success(client.sync())
        success(copy_cases.query(client,'ROLLBACK'))
        success(copy_cases.query(client,"CREATE TYPE transient AS ENUM ('label')"))
        for name in ['hidden','skipped','insert_text']:
            events=named_bind(client,name)
            if copy_cases.error_code(events) is None:events=client.execute()
            self.assertEqual(copy_cases.error_code(events),'42704',events)
            success(client.sync())
        self.assertEqual(self.ok(server,'SELECT * FROM sink'),'')
        self.assertEqual(self.ok(server,"SELECT 'label'::transient::text"),'label\n')

    def test_delta_keep_revalidates_rows_when_enum_definition_changes(self):
        root=self.path/'keep-corruption'
        server=self.start(root,checkpoint=1000)
        self.ok(server,"CREATE TYPE mood AS ENUM ('zebra','apple')")
        self.ok(server,'CREATE TABLE moods(value mood)')
        self.ok(server,"INSERT INTO moods VALUES('apple')")
        self.ok(server,'CREATE TABLE unrelated(id int)')
        self.ok(server,'INSERT INTO unrelated VALUES(1)')
        server.kill()
        data,last,sequence,delta=self.last_delta(root)
        self.assertEqual(delta['rows']['moods'],{'Keep':{'expected_rows':1}})
        definition=next(iter(delta['catalog']['enums']['definitions'].values()))
        definition['labels'].reverse()
        self.file(root,'wal').write_bytes(data[:last]+self.record(b'SQDEL001',sequence,delta))
        self.fails_startup(root,'recover database')

    def test_definition_identity_rows_defaults_copy_and_rollback_recover(self):
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,"CREATE TYPE mood AS ENUM ('zebra','apple','','猫')")
                    identity=self.ok(server,"SELECT oid FROM pg_type WHERE typname='mood'")
                    self.ok(server,"CREATE TABLE moods(id int,value mood DEFAULT 'apple'::mood)")
                    self.ok(server,'INSERT INTO moods(id) VALUES(1)')
                    self.ok(server,"INSERT INTO moods VALUES(2,'zebra'),(3,NULL),(4,'猫')")
                    client=Client(server.port);self.addCleanup(client.close)
                    success(copy_cases.copy(client,'moods',b'5\t\n6\tapple\n'))
                    self.assertEqual(copy_cases.error_code(copy_cases.copy(client,'moods',b'7\tzebra\n8\tinvalid\n')),'22P02')
                    self.ok(server,"ALTER TABLE moods ALTER value SET DEFAULT 'zebra'::mood")
                    expected='2|zebra\n1|apple\n6|apple\n5|\n4|猫\n3|\n'
                    self.assertEqual(self.ok(server,'SELECT * FROM moods ORDER BY value,id'),expected)
                    success(copy_cases.query(client,'BEGIN'))
                    success(copy_cases.query(client,"CREATE TYPE discarded AS ENUM ('gone')"))
                    success(copy_cases.query(client,"INSERT INTO moods VALUES(7,'apple')"))
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,"SELECT oid FROM pg_type WHERE typname='mood'"),identity)
                    self.assertEqual(self.ok(server,'SELECT * FROM moods ORDER BY value,id'),expected)
                    self.ok(server,"CREATE TYPE discarded AS ENUM ('kept')")
                    self.ok(server,'INSERT INTO moods(id) VALUES(7)')
                    self.assertEqual(self.ok(server,"SELECT value::text FROM moods WHERE id=7"),'zebra\n')
                    server.kill();server=self.start(root)
                    self.assertEqual(self.ok(server,"SELECT oid FROM pg_type WHERE typname='mood'"),identity)
                    self.assertEqual(self.ok(server,"SELECT value::text FROM moods WHERE id=7"),'zebra\n')
                    self.assertEqual(self.ok(server,"SELECT 'kept'::discarded::text"),'kept\n')
                    server.kill()

    def test_legacy_catalog_without_enums_remains_readable(self):
        server=self.start(self.seed)
        self.assertEqual(self.ok(server,'SELECT * FROM ledger'),'1|seed\n')
        server.kill()
        for mode in ['checkpoint','wal']:
            if list(self.seed.glob(f'db-*/{mode}')):
                self.rewrite_catalog_records(self.seed,mode,lambda catalog:catalog.pop('enums',None))
        server=self.start(self.seed)
        self.assertEqual(self.ok(server,'SELECT * FROM ledger'),'1|seed\n')
        self.ok(server,"CREATE TYPE fresh AS ENUM ('new')")
        self.ok(server,"CREATE TABLE fresh_rows(value fresh DEFAULT 'new'::fresh)")
        self.ok(server,'INSERT INTO fresh_rows DEFAULT VALUES')
        server.kill();server=self.start(self.seed)
        self.assertEqual(self.ok(server,'SELECT value::text FROM fresh_rows'),'new\n')

    def test_corrupt_registry_values_and_defaults_fail_before_serving(self):
        cases=['missing_definition','duplicate_labels','overlong_label','bad_name',
               'wrong_oid','bad_ordinal','mismatched_label','unknown_column_type']
        for checkpoint in [1,1000]:
            root=self.path/f'valid-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,"CREATE TYPE mood AS ENUM ('zebra','apple')")
            self.ok(server,"CREATE TABLE moods(value mood DEFAULT 'apple'::mood)")
            self.ok(server,'INSERT INTO moods DEFAULT VALUES')
            server.kill()
            for case in cases:
                for target in ['row','default'] if case in ['wrong_oid','bad_ordinal','mismatched_label'] else ['registry']:
                    with self.subTest(checkpoint=checkpoint,case=case,target=target):
                        corrupt=self.path/f'corrupt-{checkpoint}-{case}-{target}'
                        shutil.copytree(root,corrupt)
                        def mutate(catalog):
                            definitions=catalog.get('enums',{}).get('definitions',{})
                            if not definitions:return
                            key=next(iter(definitions));definition=definitions[key]
                            if case=='missing_definition':definitions.clear()
                            elif case=='duplicate_labels':definition['labels']=['zebra','zebra']
                            elif case=='overlong_label':definition['labels'][0]='x'*64
                            elif case=='bad_name':definition['name']='bad\x00name'
                            else:
                                table=catalog['tables'].get('moods')
                                if not table:return
                                if case=='unknown_column_type':table['columns'][0]['ty']={'Enum':1};return
                                values=[row[0] for row in table['rows']] if target=='row' else [table['defaults']['0']['value']]
                                for value in values:
                                    enum=value['Enum']
                                    if case=='wrong_oid':enum['oid']=1
                                    elif case=='bad_ordinal':enum['ordinal']=99
                                    else:enum['label']='zebra'
                        self.rewrite_catalog_records(corrupt,'checkpoint' if checkpoint==1 else 'wal',mutate)
                        self.fails_startup(corrupt,'recover database')


if __name__=='__main__':unittest.main()
