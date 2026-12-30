"""Compare verbose plans and psql view descriptions with the pinned reference."""
import difflib
import subprocess
import tempfile
from pathlib import Path
from storage import ROOT, PSQL, Server
from transaction_timeout_reference import reference


def observe(port):
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/expressions.sql'
    lines = source.read_text().splitlines()
    script = '\n'.join(lines[48:95]) + '\n'
    script += '''
CREATE TABLE quantities(q numeric(9,2), r numeric);
INSERT INTO quantities VALUES (12.345, 19.876), (NULL, NULL);
CREATE VIEW adjusted AS SELECT q, q::numeric AS stripped, r::numeric(8,1) AS rounded FROM quantities;
SELECT pg_get_viewdef('adjusted',true);
EXPLAIN (VERBOSE,COSTS OFF) SELECT * FROM adjusted;
SELECT * FROM adjusted ORDER BY q;
SELECT rulename, ev_type, is_instead, pg_catalog.pg_get_ruledef(oid,true)
FROM pg_catalog.pg_rewrite WHERE ev_class = 'adjusted'::regclass;
CREATE RULE no_insert AS ON INSERT TO quantities DO INSTEAD NOTHING;
SELECT relhasrules FROM pg_class WHERE relname = 'quantities';
SELECT rulename, ev_type, is_instead, pg_catalog.pg_get_ruledef(oid,true)
FROM pg_catalog.pg_rewrite WHERE ev_class = 'quantities'::regclass;
DROP RULE no_insert ON quantities;
SELECT rulename FROM pg_rewrite WHERE ev_class = 'quantities'::regclass;
ALTER TABLE quantities RENAME TO amounts;
SELECT pg_get_viewdef('adjusted',true);
CREATE TABLE codes(c character(8) UNIQUE, label bpchar);
INSERT INTO codes VALUES ('red','R'), ('blue','B'), ('green','G'), (NULL,'N');
CREATE VIEW labels AS SELECT c,c::bpchar AS keyname,c::character(3) AS short,label FROM codes;
SELECT pg_get_viewdef('labels',true);
EXPLAIN (VERBOSE,COSTS OFF) SELECT * FROM labels WHERE c::bpchar = 'red';
SELECT * FROM labels WHERE c::bpchar = 'red';
SELECT label FROM labels WHERE c::bpchar = 'red   ';
SELECT label FROM labels WHERE c::bpchar = 'missing';
INSERT INTO codes VALUES ('new','N');
SELECT label FROM labels WHERE c::bpchar = 'new';
EXPLAIN (VERBOSE,COSTS OFF) SELECT random() NOT IN (0, 1, 3);
EXPLAIN (VERBOSE,COSTS OFF) SELECT random()::int IN (0, 2, NULL);
'''
    return subprocess.run(
        [str(PSQL), '-Xaqw', '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres'],
        input=script, text=True, check=True, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, timeout=30).stdout


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-expressions-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'native', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        if actual != expected:
            print(''.join(difflib.unified_diff(expected.splitlines(True), actual.splitlines(True))))
            raise AssertionError("different psql output")
        print("view descriptions and expression plans matched PostgreSQL")
