import importlib.util
import shutil
import re
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def load_script(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


validator = load_script("check-specs")
fetcher = load_script("fetch-upstream")


class SpecsTest(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        shutil.copytree(ROOT / ".arf", self.root / ".arf")
        shutil.copy(ROOT / "upstream.toml", self.root / "upstream.toml")
        self.first = self.root / ".arf/specs/000-regression-runner.arf"

    def replace(self, old, new):
        self.first.write_text(self.first.read_text().replace(old, new))

    def test_valid_specs(self):
        count = validator.validate(self.root)
        self.assertGreaterEqual(count, 141)
        self.assertEqual(count, len(list((self.root / '.arf/specs').glob('*.arf'))))

    def test_missing_dependency(self):
        self.replace("depends_on = []", 'depends_on = ["absent"]')
        with self.assertRaisesRegex(ValueError, "unknown dependency"):
            validator.validate(self.root)

    def test_cycle(self):
        self.replace("depends_on = []", 'depends_on = ["001-wire-session"]')
        with self.assertRaisesRegex(ValueError, "dependency cycle"):
            validator.validate(self.root)

    def test_unsubstantiated_completion(self):
        contents = re.sub(r'^status = .*$', 'status = "complete"', self.first.read_text(), flags=re.M)
        self.first.write_text(re.sub(r'^evidence = .*\n', '', contents, flags=re.M))
        with self.assertRaisesRegex(ValueError, "complete without evidence"):
            validator.validate(self.root)

    def test_source_version_drift(self):
        self.replace('upstream = "PostgreSQL 18.7"', 'upstream = "PostgreSQL 99.0"')
        with self.assertRaisesRegex(ValueError, "version mismatch"):
            validator.validate(self.root)

    def test_corrupt_archive_rejected(self):
        archive = self.root / "corrupt.tar.bz2"
        archive.write_bytes(b"not the upstream archive")
        with self.assertRaisesRegex(ValueError, "Checksum mismatch"):
            fetcher.verify(archive, "0" * 64)
