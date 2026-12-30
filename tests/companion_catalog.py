"""Run the pinned psql client's live type discovery query on both servers."""
import os
from pathlib import Path
import subprocess
import tempfile

from storage import PSQL, Server
from transaction_timeout_reference import reference


def describe(port):
    script = r"""
CREATE ROLE catalog_reader;
CREATE TYPE work_span AS RANGE (subtype=text, collation="C", multirange_type_name=work_pieces);
ALTER TYPE work_span OWNER TO catalog_reader;
SET ROLE catalog_reader;
\dT+ *work_*
REVOKE USAGE ON TYPE work_span FROM PUBLIC;
\dT+ *work_*
CREATE TEMP TABLE sample (f work_pieces[]);
DROP TABLE sample;
RESET ROLE;
DROP TYPE work_span;
DROP ROLE catalog_reader;
CREATE SCHEMA inventory;
CREATE TYPE custom_span AS RANGE (subtype=int, multirange_type_name=inventory.parts);
SELECT t.typname,n.nspname,format_type(t.oid,NULL),pg_type_is_visible(t.oid)
  FROM pg_type t JOIN pg_namespace n ON n.oid=t.typnamespace
 WHERE t.typname IN ('parts','_parts') ORDER BY t.typname;
SELECT 'inventory.parts[]'::regtype,'{}'::inventory._parts::text;
DROP TYPE custom_span;
DROP SCHEMA inventory;
"""
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC')
    result = subprocess.run([PSQL, '-X', '-q', '-v', 'ON_ERROR_STOP=1', '-h', '127.0.0.1',
                             '-p', str(port), '-U', 'tester', '-d', 'postgres'],
                            input=script, text=True, capture_output=True, env=env, timeout=30)
    assert result.returncode == 0, (result.stdout, result.stderr)
    return result.stdout, result.stderr


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='companion-catalog-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = describe(pg.port)
            assert expected[0].count('work_pieces') == 4
            assert 'catalog_reader=U/catalog_reader' in expected[0]
        finally:
            pg.kill()
        server = Server(root / 'native', root)
        try:
            actual = describe(server.port)
        finally:
            server.kill()
        assert expected == actual, (expected, actual)
        print('Both verbose psql type listings matched PostgreSQL')
