"""Live C-locale lower() unique key comparisons against pinned PostgreSQL."""
import json
import tempfile
from pathlib import Path

from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    client = NamedClient(port)
    results = []

    def sql(statement, code=None):
        events = query(client, statement)
        assert error_code(events) == code, (statement, events)
        results.append(dict(sql=statement, sqlstate=code, rows=rows(events)))

    try:
        sql('CREATE TABLE labels (name varchar(64))')
        sql("INSERT INTO labels VALUES ('Red'),('ÄBC'),('äbc'),(NULL),(NULL)")
        sql('CREATE UNIQUE INDEX folded ON public.labels USING btree (lower((name)::text))')
        sql("INSERT INTO labels VALUES ('RED')", '23505')
        sql("INSERT INTO labels VALUES ('Äbc')", '23505')
        sql("INSERT INTO labels VALUES ('Green'),('gReEn')", '23505')
        sql("INSERT INTO labels VALUES ('Green'),(NULL)")
        sql('SELECT name FROM labels ORDER BY name')
        sql('BEGIN')
        sql('DROP INDEX folded')
        sql("INSERT INTO labels VALUES ('red')")
        sql('ROLLBACK')
        sql("INSERT INTO labels VALUES ('red')", '23505')
        sql('DROP INDEX folded')
        sql("INSERT INTO labels VALUES ('red')")
        sql('CREATE UNIQUE INDEX folded ON labels (lower(name))', '23505')
        sql("SELECT 'folded'::regclass", '42P01')

        sql('CREATE TABLE handles (tenant int, name text, active bool)')
        sql("INSERT INTO handles VALUES (1,'One',false),(1,'one',NULL),(1,'ONE',true)")
        sql('CREATE UNIQUE INDEX ON handles (tenant, lower(name)) NULLS NOT DISTINCT WHERE active')
        sql("SELECT 'handles_tenant_lower_idx'::regclass")
        sql("INSERT INTO handles VALUES (1,'one',true)", '23505')
        sql("INSERT INTO handles VALUES (2,'one',true),(1,'One',false),(1,'One',NULL)")
        sql('INSERT INTO handles VALUES (1,NULL,true),(2,NULL,true),(1,NULL,false)')
        sql('INSERT INTO handles VALUES (1,NULL,true)', '23505')
        sql('SELECT * FROM handles ORDER BY tenant,name,active')

        sql('CREATE UNIQUE INDEX bad ON handles (lower(tenant))', '42883')
        sql('CREATE UNIQUE INDEX bad ON handles (lower(missing))', '42703')
        sql('CREATE UNIQUE INDEX ON labels (name,lower(name))')
        sql("SELECT 'labels_name_lower_idx'::regclass")
        sql("INSERT INTO labels VALUES ('RED')")
        sql("INSERT INTO labels VALUES ('RED')", '23505')
        sql('CREATE UNIQUE INDEX ON labels (lower(name),lower(name))', '23505')

        sql('CREATE TABLE daily (d date, name varchar, category varchar)')
        sql("CREATE INDEX ON daily (d DESC) WHERE category::text = 'live'::text")
        sql("CREATE UNIQUE INDEX ON daily (d,lower(name::text)) WHERE category::text = 'live'::text")
        sql("INSERT INTO daily VALUES ('2026-01-01','A','live'),('2026-01-01','a','draft')")
        sql("INSERT INTO daily VALUES ('2026-01-02','A','live'),('2026-01-01','a','live')", '23505')
        sql("INSERT INTO daily VALUES ('2026-01-02','A','live')")
        sql('SELECT * FROM daily ORDER BY d,category')

        sql('CREATE TABLE emails (name text)')
        assert error_code(client.named_parse('INSERT INTO emails VALUES ($1)', 'add_email')) is None
        client.sync()
        sql('CREATE UNIQUE INDEX ON emails (lower(name))')
        sql("SELECT 'emails_lower_idx'::regclass")
        for value, code in [(b'User', None), (b'USER', '23505')]:
            assert error_code(client.named_bind('add_email', values=[value])) is None
            events = client.named_execute()
            assert error_code(events) == code, events
            client.sync()
        assert error_code(copy(client, 'emails', b'Admin\naDMIN\n', chunk=1)) == '23505'
        assert error_code(copy(client, 'emails', b'Admin\nuser\n', chunk=1)) == '23505'
        assert error_code(copy(client, 'emails', b'Admin\nGuest\n', chunk=1)) is None
        sql('SELECT name FROM emails ORDER BY name')
    finally:
        client.close()
    return results


def check():
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'squeal', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
    return dict(comparisons=len(actual), upstream_pass_credit=0, cases=actual)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
