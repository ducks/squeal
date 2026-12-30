"""Compare signed text field selection and character positions with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    upstream = [s for s in path.read_text().splitlines()
                if s.lower().startswith(('select split_part(', 'select strpos('))]
    assert len(upstream) == 22
    yield from upstream
    yield 'SELECT 868::regproc,2088::regproc'
    yield ('SELECT oid,proname,prosrc,proargtypes,prorettype,provolatile,proisstrict '
           'FROM pg_proc WHERE oid IN (868,2088) ORDER BY oid')
    yield 'CREATE TABLE fields(id int, content text, sep text)'
    yield """INSERT INTO fields VALUES (1,'aaaaa','aa'),(2,'ababa','aba'),
              (3,'é💗字↯字','字'),(4,'é::日本::::','::'),(5,'',';'),
              (6,NULL,'/'),(7,'é',NULL),(8,'abc',''),(9,'',''),(10,'nana','x')"""
    yield "SELECT id, strpos(content,sep),position(sep in content) FROM fields ORDER BY id"
    for field in ['-2147483648', '-922::int2', *range(-6, 0), *range(1, 7), 2147483647, 'NULL']:
        yield f"SELECT id, split_part(content, sep, {field}) FROM fields ORDER BY id"
    yield "SELECT pg_catalog.strpos('aé🙂b','b'), pg_catalog.split_part('a🙂b','🙂',-1)"
    yield "SELECT strpos('ab'::varchar, 'a'::name), split_part('xx'::varchar, 'x', '1')"
    yield "SELECT split_part(NULL,'',0),split_part('',NULL,0),strpos(NULL,'')"
    yield "SELECT split_part('','',0)"
    yield "SELECT strpos('abc'::bytea,'bc'::bytea)"
    yield "SELECT split_part(repeat('ab',20000),'ba',-1),strpos(repeat('é',20000)||'Z','Z')"


def observe(port):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def record(sql, events):
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            data = [e['value_hex'] for e in events if e['tag'] == 'D']
            errors = [tuple(e['fields'].get(k) for k in 'CMDHPW') for e in events if e['tag'] == 'E']
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            results.append((sql, columns, data, errors, params))

        for sql in statements():
            record(sql, query(client, sql))
        sql = 'SELECT split_part($1,$2,$3),strpos($1,$2)'
        events = client.parse(sql, [])
        assert not error_code(events), events
        record(sql, events + client.describe('S'))
        for i in [-2147483648, -3, -1, 1, 2, 3, 2147483647]:
            events = client.bind(['字✦a✦b'.encode(), '✦'.encode(), i.to_bytes(4,'big',signed=True)],
                                 formats=[1], results=[1])
            assert not error_code(events), events
            record((sql,i), events + client.execute() + client.sync())
            client.events.clear()
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-split-part-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        diff = [(a,b) for a,b in zip(expected, actual, strict=True) if a != b]
        assert not diff, diff[:5]
        print(len(actual), 'split_part and strpos observations matched PostgreSQL')
