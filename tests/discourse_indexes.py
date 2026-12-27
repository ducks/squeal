"""Compare index names, definitions and pretty columns with a reference psql export."""
import argparse
from pathlib import Path
import shutil
import tempfile

from storage import Server

QUERY = """SELECT c.relname, pg_get_indexdef(i.indexrelid),
    ARRAY(SELECT pg_get_indexdef(i.indexrelid, k + 1, true)
          FROM generate_subscripts(i.indkey, 1) AS k ORDER BY k)
FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = 'public' ORDER BY c.relname"""


def compare(store, reference):
    expected = reference.read_text().splitlines()
    if not expected:
        raise ValueError('empty reference index export')
    with tempfile.TemporaryDirectory(prefix='squeal-index-restore-') as temp:
        work = Path(temp)
        shutil.copytree(store, work / 'store')
        server = Server(work / 'store', work)
        try:
            result = server.query(QUERY)
            if result.returncode:
                raise RuntimeError(result.stderr)
            actual = result.stdout.splitlines()
        finally:
            server.kill()
    if len(expected) != len(actual):
        raise AssertionError((len(expected), len(actual)))
    for pg, sq in zip(expected, actual, strict=True):
        if pg != sq:
            raise AssertionError((pg, sq))
    print(len(actual), 'public index definitions and column arrays matched PostgreSQL')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--print-query', action='store_true')
    parser.add_argument('--store', type=Path)
    parser.add_argument('--reference', type=Path)
    args = parser.parse_args()
    if args.print_query:
        print(QUERY)
    elif args.store and args.reference:
        compare(args.store, args.reference)
    else:
        parser.error('pass --print-query or both --store and --reference')
