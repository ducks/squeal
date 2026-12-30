"""Compare Unicode escapes, character functions and fixed-width concatenation."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    script = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql').read_text()
    concat = script.split('-- E021-07 character concatenation')[1].split('-- test substr')[0]
    upstream = [line for line in concat.splitlines() if line.startswith('SELECT ')]
    upstream += [line for line in script.splitlines() if line.startswith(
        ('SELECT ascii(', 'SELECT unistr(', 'SELECT translate(', 'SELECT lpad(', 'SELECT rpad('))]
    assert len(upstream) == 31
    yield from upstream
    yield ('SELECT oid,proname,prosrc,proargtypes,prorettype,provolatile,proisstrict '
           'FROM pg_proc WHERE oid IN (873,874,878,879,880,1620,6198) ORDER BY oid')
    for value in [r'\0041\+000042\u0043\U00000044', r'\D83D\uDE00', r'\+00d83d\U0000DE00',
                  r'\U0001F600', r'\+10FFFF', r'\D800a', r'\DBFF\DFFF', r'\DC00', r'\D800\\',
                  r'\D83D\xyz', r'\D800\0000', r'\0000', r'\UFFFFFFFF', r'\u002', r'\+222',
                  r'\\u0041', 'aé🙂', '']:
        yield f"SELECT unistr('{value}')"
    yield "SELECT unistr(NULL), ascii(NULL), translate(NULL,'ab','cd'), lpad('x',5,NULL), rpad(NULL,2)"
    yield "SELECT ascii('🙂x'), ascii('é'), ascii('字'), ascii(' '::char(3))"
    yield "SELECT 'a '::char(3)||'b '::char(4), NULL::char(1)||'a', 'x'::bpchar||'y'"
    yield "SELECT translate('aabbbcc', 'aab', 'xzy'), translate('abc','abc','')"
    yield "SELECT translate('a🙂😀字🙂', '🙂字a', '字é'), translate('abc', '', 'abc')"
    yield "CREATE TABLE inputs (id int, t text, fill text)"
    yield "INSERT INTO inputs VALUES (1,'🙂x','☆ß'),(2,'é字中',''),(3,'','123'),(4,'é',NULL),(5,NULL,'?')"
    for width in [-1, 0, 1, 2, 7, 10]:
        yield (f"SELECT id,lpad(t,{width}),rpad(t,{width},fill),lpad(t,{width},fill),"
               f"ascii(t),translate(t,fill,'x') FROM inputs ORDER BY id")
    yield "SELECT lpad('x',3::int2,'💼'::varchar), rpad('xx'::char(6), 5)"


def observe(port, native=False):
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
        sql = 'SELECT ascii($1),unistr($1),translate($1,$2,$3),lpad($1,$4,$2),rpad($1,$4)'
        events = client.parse(sql, [])
        assert not error_code(events), events
        record(sql, events + client.describe('S'))
        for n in (-1, 1, 7):
            events = client.bind([rb'\u0061', 'éu'.encode(), b'xy', n.to_bytes(4, 'big', signed=True)],
                                 formats=[1], results=[1])
            assert not error_code(events), events
            record((sql, n), events + client.execute() + client.sync())
            client.events.clear()
        if native:
            # Keep the distinct-character ceiling separate from query and result byte limits.
            alphabet = ''.join(chr(i) for i in range(0x10000, 0x20001))
            events = query(client, f"SELECT translate('x','{alphabet}','')")
            assert error_code(events) == '54000'
            assert [e['fields']['M'] for e in events if e['tag'] == 'E'] == [
                'too many translation characters']
            for sql in ["SELECT lpad('a',2147483647)", "SELECT rpad('',262145,'🙂')",
                        "SELECT translate(repeat('x',262145),'x','🙂')"]:
                assert error_code(query(client, sql)) == '54000', sql
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-string-chars-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port, native=True)
        finally:
            sq.kill()
        diff = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        assert not diff, diff[:5]
        print(len(actual), 'character observations matched PostgreSQL and four native limits passed')
