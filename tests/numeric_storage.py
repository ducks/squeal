"""Real WAL/checkpoint recovery for exact numeric rows and defaults."""
import shutil
import unittest
import storage


class NumericStorageTest(unittest.TestCase):
    setUp=storage.StorageTest.setUp
    start=storage.StorageTest.start
    ok=storage.StorageTest.ok
    file=storage.StorageTest.file
    fails_startup=storage.StorageTest.fails_startup
    rewrite_catalog_records=storage.StorageTest.rewrite_catalog_records
    catalog_records=storage.StorageTest.catalog_records
    record=storage.StorageTest.record

    def test_numeric_rows_defaults_and_scale_changes_recover(self):
        for layout in ['append','preallocated']:
            for checkpoint in [1,1000]:
                with self.subTest(layout=layout,checkpoint=checkpoint):
                    root=self.path/f'{layout}-{checkpoint}'
                    server=self.start(root,layout=layout,checkpoint=checkpoint)
                    self.ok(server,'CREATE TABLE decimals (id int, n numeric DEFAULT 1.00, f float8 DEFAULT 0.1, i int DEFAULT 2.5)')
                    self.ok(server,'INSERT INTO decimals (id) VALUES (1)')
                    self.ok(server,'ALTER TABLE decimals ALTER COLUMN n SET DEFAULT 1.000')
                    self.ok(server,'INSERT INTO decimals VALUES (2,9007199254740993.001,1.0,2.5)')
                    expected=self.ok(server,'SELECT * FROM decimals ORDER BY id')
                    server.kill()
                    server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT * FROM decimals ORDER BY id'),expected)
                    self.ok(server,'INSERT INTO decimals (id) VALUES (3)')
                    self.assertEqual(self.ok(server,'SELECT n::text,f,i FROM decimals WHERE id=3'),'1.000|0.1|3\n')
                    server.kill()
                    server=self.start(root)
                    self.assertEqual(self.ok(server,'SELECT n::text FROM decimals WHERE id=3'),'1.000\n')
                    server.kill()

    def test_infinite_values_recover_with_existing_numeric_representations(self):
        for checkpoint in [1, 1000]:
            root = self.path / f"infinity-{checkpoint}"
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, "CREATE TABLE magnitudes (n numeric)")
            self.ok(server, "INSERT INTO magnitudes VALUES ('NaN'), ('inf'), (-2.500), ('-inf')")
            server.kill()
            server = self.start(root)
            self.assertEqual(self.ok(server, "SELECT n FROM magnitudes ORDER BY n"),
                             "-Infinity\n-2.500\nInfinity\nNaN\n")
            server.kill()

    def test_large_rows_recover_at_both_decimal_limits(self):
        for checkpoint in [1, 1000]:
            root = self.path / f"large-{checkpoint}"
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, "CREATE TABLE magnitudes (n numeric)")
            self.ok(server, "INSERT INTO magnitudes VALUES (-9e131071 - 1e-16383)")
            server.kill()
            server = self.start(root)
            self.assertEqual(self.ok(server, "SELECT n FROM magnitudes"),
                             "-9" + "0" * 131071 + "." + "0" * 16382 + "1\n")
            server.kill()

    def test_corrupt_numeric_default_payload_fails_recovery(self):
        for checkpoint in [1,1000]:
            root=self.path/f'source-{checkpoint}'
            server=self.start(root,checkpoint=checkpoint)
            self.ok(server,'CREATE TABLE decimals (n numeric DEFAULT 1.00)')
            self.ok(server,'INSERT INTO decimals VALUES (2.500)')
            server.kill()
            filename='checkpoint' if checkpoint==1 else 'wal'
            for index,value in enumerate(['bad','1e131072','NaN!',{'digits':'1'}]):
                corrupt=self.path/f'corrupt-{checkpoint}-{index}'
                shutil.copytree(root,corrupt)
                def mutate(catalog):
                    if 'decimals' in catalog['tables']:
                        catalog['tables']['decimals']['defaults']['0']['value']={'Numeric':value}
                self.rewrite_catalog_records(corrupt,filename,mutate)
                self.fails_startup(corrupt,'recover database')


if __name__=='__main__': unittest.main()
