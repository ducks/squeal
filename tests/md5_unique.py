"""Compare unique md5() text keys against pinned PostgreSQL."""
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
        sql('CREATE TABLE media (post_id bigint, url varchar(128))')
        sql("INSERT INTO media VALUES (1,'/A'),(1,'/a'),(1,NULL),(1,NULL),(2,'/A')")
        sql('CREATE UNIQUE INDEX by_url ON public.media USING btree (post_id, md5((url)::text))')
        sql("INSERT INTO media VALUES (1,'/A')", '23505')
        sql("INSERT INTO media VALUES (1,NULL),(2,'/a'),(3,'/A')")
        sql("INSERT INTO media VALUES (4,'/new'),(2,'/a')", '23505')
        sql('SELECT * FROM media ORDER BY post_id,url')
        sql('BEGIN')
        sql('DROP INDEX by_url')
        sql("INSERT INTO media VALUES (1,'/A')")
        sql('ROLLBACK')
        sql("INSERT INTO media VALUES (1,'/A')", '23505')
        sql('CREATE UNIQUE INDEX bad ON media (md5(url))', '23505')
        sql('CREATE UNIQUE INDEX bad ON media (md5(post_id))', '42883')
        sql('CREATE UNIQUE INDEX bad ON media (md5(missing))', '42703')
        sql("SELECT 'bad'::regclass", '42P01')

        sql('CREATE TABLE routes (host text, path text, active bool)')
        sql("INSERT INTO routes VALUES ('Site','/A',true),('site','/A',false),('site','/A',NULL)")
        sql('CREATE UNIQUE INDEX ON routes (lower(host),md5(path)) NULLS NOT DISTINCT WHERE active')
        sql("SELECT 'routes_lower_md5_idx'::regclass")
        sql("INSERT INTO routes VALUES ('SITE','/A',true)", '23505')
        sql("INSERT INTO routes VALUES ('SITE','/a',true),('site','/A',false),('site','/A',NULL)")
        sql("INSERT INTO routes VALUES ('site',NULL,true),('Site',NULL,false)")
        sql("INSERT INTO routes VALUES ('SITE',NULL,true)", '23505')
        sql('SELECT * FROM routes ORDER BY host,path,active')

        sql('CREATE TABLE links (url text)')
        assert error_code(client.named_parse('INSERT INTO links VALUES ($1)', 'add_link')) is None
        client.sync()
        sql('CREATE UNIQUE INDEX ON links (md5(url))')
        sql("SELECT 'links_md5_idx'::regclass")
        for value, code in [(b'', None), (b'', '23505'), (b'Link', None), (b'link', None)]:
            assert error_code(client.named_bind('add_link', values=[value])) is None
            events = client.named_execute()
            assert error_code(events) == code, events
            client.sync()
        assert error_code(copy(client, 'links', b'new\nnew\n', chunk=1)) == '23505'
        assert error_code(copy(client, 'links', b'new\nLink\n', chunk=1)) == '23505'
        assert error_code(copy(client, 'links', 'new\ncafé\n\\N\n\\N\n'.encode(), chunk=1)) is None
        sql("INSERT INTO links VALUES ('café')", '23505')
        sql('SELECT url FROM links ORDER BY url')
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
