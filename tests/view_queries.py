"""Qualify the serialized native view query kernel against a live reference."""
import json
import os
import subprocess
import tempfile
from pathlib import Path

from storage import ROOT
from wide_joins import qualify


def main():
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        fixture = Path(temporary) / 'view-query.json'
        report = qualify(kernel_fixture=fixture)
        subprocess.run(
            ['cargo', 'test', 'captured_query_matches_reference_after_serialization',
             '--', '--ignored'],
            cwd=ROOT, env={**os.environ, 'SQUEAL_VIEW_QUERY_FIXTURE': str(fixture)},
            check=True,
        )
        report['serialized_query_kernel'] = 'passed'
        report['create_view_qualified'] = False
        print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
