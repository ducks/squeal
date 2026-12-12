"""Clock defaults persist expressions and reject corrupt sources on real storage."""
import time
import unittest
import storage
from extended_protocol_reference import Client
from current_timestamp_cases import rows
from copy_cases import query


class ClockStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    copy=storage.StorageTest.copy
    file=storage.StorageTest.file
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record

    def ok(self, server, sql):
        # Keep session settings and explicit transactions across requests.
        if not hasattr(server, 'clock_client'):
            server.clock_client=Client(server.port)
            self.addCleanup(server.clock_client.close)
        return ''.join('|'.join(value if value is not None else '' for value in row)+'\n'
                       for row in rows(query(server.clock_client,sql)))

    def test_clock_defaults_recover_and_use_new_transaction_epoch_in_both_formats(self):
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,"SET TimeZone='America/Los_Angeles'")
                    self.ok(server,"CREATE TABLE clocks (id int, stamp timestamptz DEFAULT now(), local timestamp DEFAULT CURRENT_TIMESTAMP(3), fixed timestamptz DEFAULT '2000-01-01')")
                    self.ok(server,'BEGIN')
                    self.ok(server,'INSERT INTO clocks (id) VALUES (1)')
                    self.assertEqual(self.ok(server,'SELECT stamp=now(), local=CURRENT_TIMESTAMP(3)::timestamp FROM clocks'),'t|t\n')
                    self.ok(server,'COMMIT')
                    original=self.ok(server,'SELECT stamp::text, local::text FROM clocks')
                    self.ok(server,'BEGIN')
                    self.ok(server,'INSERT INTO clocks (id) VALUES (2)')
                    server.kill()
                    time.sleep(.02)
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,"SET TimeZone='America/Los_Angeles'")
                    self.assertEqual(self.ok(server,'SELECT stamp::text, local::text FROM clocks'),original)
                    self.ok(server,"SET TimeZone='UTC'")
                    self.ok(server,'BEGIN')
                    self.ok(server,'INSERT INTO clocks (id) VALUES (3)')
                    self.assertEqual(self.ok(server,'SELECT stamp=now(), local=CURRENT_TIMESTAMP(3)::timestamp FROM clocks WHERE id=3'),'t|t\n')
                    self.assertEqual(self.ok(server,"SELECT fixed='2000-01-01 08:00:00Z'::timestamptz FROM clocks WHERE id=3"),'t\n')
                    self.assertEqual(self.ok(server,'SELECT a.stamp<b.stamp FROM clocks AS a JOIN clocks AS b ON a.id=1 AND b.id=3'),'t\n')
                    self.ok(server,'COMMIT')
                    server.kill()
                    server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT id FROM clocks ORDER BY id'),'1\n3\n')
                    server.kill()

    def test_stored_clock_corruption_cannot_bypass_catalog_validation(self):
        for checkpoint in [1,1000]:
            root=self.path/f'clock-source-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,'CREATE TABLE clocks (stamp timestamptz DEFAULT CURRENT_TIMESTAMP(3))')
            server.kill()
            filename='checkpoint' if checkpoint==1 else 'wal'
            for field,value in [('source','unknown_clock'),('ty',{'Timestamptz':7}),('ty','Int8'),
                                ('value',{'Timestamptz':0}),('sequence_id',1)]:
                import shutil
                corrupt=self.path/f'corrupt-{checkpoint}-{field}-{str(value)}'
                shutil.copytree(root,corrupt)
                def mutate(catalog):
                    if 'clocks' in catalog['tables']:
                        catalog['tables']['clocks']['defaults']['0'][field]=value
                self.rewrite_catalog_records(corrupt,filename,mutate)
                self.fails_startup(corrupt,'recover database')


if __name__=='__main__':
    unittest.main()
