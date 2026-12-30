"""Exercise index selection, posting maintenance and recovery separately from pg_regress."""
from pathlib import Path
from contextlib import closing
from search_path_reference import NamedClient
from copy_cases import query, error_code
import tempfile

from routine_languages import run
from storage import Server


def check(server):
    def query(sql):
        return run(server.port, sql)

    assert query("SELECT extversion FROM pg_extension WHERE extname='btree_gin'") == ['1.3']
    assert query("""SELECT opcname,amvalidate(oid) FROM pg_opclass
                    WHERE opcmethod=2742 AND opcname='int4_ops'""") == ['int4_ops|t']
    assert query("SELECT k FROM items WHERE k >= 3 ORDER BY k") == ['3', '3', '9']
    assert query("SELECT k FROM items WHERE k < 3 ORDER BY k") == ['-8', '1']
    assert query("SELECT k FROM items WHERE k IS NULL") == ['']
    plan = query("EXPLAIN (COSTS OFF) SELECT * FROM items WHERE k >= 3")
    assert any('Bitmap Index Scan on keys_idx' in line for line in plan), plan
    assert query("SELECT k FROM items WHERE k > 0 AND k <= 3 ORDER BY k") == ['1', '3', '3']


def main():
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        data = base / 'data'
        server = Server(data, base, layout='append')
        try:
            def execute(sql):
                return run(server.port, sql)
            with closing(NamedClient(server.port)) as client:
                for sql in ('BEGIN', 'CREATE EXTENSION btree_gin', 'ROLLBACK'):
                    assert error_code(query(client, sql)) is None
            assert execute("SELECT extname FROM pg_extension WHERE extname='btree_gin'") == []
            execute('CREATE TABLE items (id int, k int)')
            assert server.query('CREATE INDEX keys_idx ON items USING gin(k)').returncode
            execute("CREATE EXTENSION btree_gin")
            assert server.query("CREATE EXTENSION btree_gin").returncode
            execute("INSERT INTO items VALUES (1,1),(2,-8),(3,NULL),(4,3)")
            execute('CREATE INDEX keys_idx ON items USING gin(k)')
            execute('INSERT INTO items VALUES (5,3),(6,7),(7,42)')
            execute('UPDATE items SET k=9 WHERE id=6')
            execute('DELETE FROM items WHERE id=7')
            assert run(server.port, "SELECT cidr '10.0.0.0/8' < cidr '12.0.0.0/8', cidr '2.0.0.0/8' < cidr '10.0.0.0/8'") == ["t|t"]
            check(server)
        finally:
            server.kill()
        server = Server(data, base, layout='append')
        try:
            assert run(server.port, "SELECT cidr '10.0.0.0/8' < cidr '12.0.0.0/8', cidr '2.0.0.0/8' < cidr '10.0.0.0/8'") == ["t|t"]
            check(server)
            run(server.port, 'DROP INDEX keys_idx')
            assert run(server.port, 'SELECT k FROM items WHERE k >= 3 ORDER BY k') == ['3','3','9']
        finally:
            server.kill()
    print('scalar GIN posting and restart checks passed')


if __name__ == '__main__':
    main()
