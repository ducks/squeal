"""Exercise SQL mutations on a disposable copy of the stopped synthetic restore."""
from contextlib import closing
from pathlib import Path
import argparse
import shutil
import tempfile

from search_path_reference import NamedClient, rows
from storage import Server


def check(store):
    with tempfile.TemporaryDirectory(prefix='squeal-posts-') as temporary:
        base = Path(temporary)
        copy = shutil.copytree(store, base / 'store')
        snapshot = 'SELECT id,raw FROM posts WHERE topic_id=10 ORDER BY id'
        edit = "UPDATE posts SET raw='edited locally' WHERE id=12 RETURNING id,raw"
        remove = 'DELETE FROM posts WHERE id=13 RETURNING id'
        expected = [['12', 'edited locally']]
        server = Server(copy, base)
        try:
            with closing(NamedClient(server.port)) as client:
                before = rows(client.query(snapshot))
                assert [r[0] for r in before] == ['12', '13']
                assert before[0] != expected[0]
                for end in ['ROLLBACK', 'COMMIT']:
                    client.query('BEGIN')
                    assert rows(client.query(edit)) == expected
                    assert rows(client.query(remove)) == [['13']]
                    assert rows(client.query(snapshot)) == expected
                    client.query(end)
                    assert rows(client.query(snapshot)) == (before if end == 'ROLLBACK' else expected)
        finally:
            server.kill()
        server = Server(copy, base)
        try:
            with closing(NamedClient(server.port)) as client:
                assert rows(client.query(snapshot)) == expected
        finally:
            server.kill()
        print('Topic 10: post 12 edited and post 13 removed, rollback and committed restart verified')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('store', type=Path)
    check(parser.parse_args().store)
