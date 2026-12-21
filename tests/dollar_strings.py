"""Dollar quoting through real simple and extended protocol connections."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from transaction_timeout_reference import reference
from search_path_reference import NamedClient
from storage import ROOT, Server


def qualify():
    report = {'exact_conversations': 0, 'error_checks': 0, 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            def check(sql, code=None):
                events = [query(client, sql) for client in clients]
                assert all(error_code(e) == code for e in events), (sql, events)
                if code is None:
                    assert normalized(events[0]) == normalized(events[1]), (sql, events)
                    report['exact_conversations'] += 1
                else:
                    report['error_checks'] += 1
                return events

            for tag in ['', 'body', '_tag9', 'é', '。', 'Case', 'x' * 1000]:
                for body in ['', "BEGIN; '$1'; -- hi\n/* comment */ END;", '雪\\n\\t', '$other$x$other$ tail', '$almost$ ' * 1000]:
                    check(f'SELECT ${tag}${body}${tag}$::text AS value')
            check('SELECT $a$x$A$y$a$::text AS value')
            check('SELECT /*é*/ $$。$$::text AS value, 42 AS number')
            check('CREATE TABLE dollar_values (id int, value text DEFAULT $body$BEGIN; RETURN NEW; END$body$)')
            check('INSERT INTO dollar_values (id) VALUES (1)')
            check("INSERT INTO dollar_values VALUES (2, $$don't split; $1 -- literal$$)")
            check('SELECT coalesce(id,NULL), coalesce(value,NULL) FROM dollar_values ORDER BY id')
            for sql in ['SELECT $$unclosed', 'SELECT $tag$unclosed', 'SELECT $a$x$A$',
                        'SELECT $1bad', 'SELECT $0tag$x$0tag$', 'SELECT $a-b$x$a-b$']:
                check(sql, '42601')
            events = check('SELECT /*é*/ $tag$unclosed', '42601')
            positions = [next(e['fields']['P'] for e in es if e['tag'] == 'E') for es in events]
            assert positions == ['14', '14'], positions
            conversations = []
            for client in clients:
                events = client.parse('SELECT $$literal $1;$$::text AS body, $1::text AS parameter', [25])
                events += client.bind([b'actual parameter'])
                events += client.describe('P')
                events += client.execute()
                client.send('S')
                events += client.read_until({'Z'})
                conversations.append(events)
            assert all(error_code(e) is None for e in conversations), conversations
            assert normalized(conversations[0]) == normalized(conversations[1]), conversations
            report['exact_conversations'] += 1
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    qualify()
