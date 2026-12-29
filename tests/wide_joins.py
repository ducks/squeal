"""Wide native joins and the captured view SELECT, not CREATE VIEW qualification."""
import hashlib
import json
import re
import tempfile
from pathlib import Path
from copy_cases import error_code, query
from disabled_timeout import normalized
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify(kernel_fixture=None, stored_view=False):
    report = {'comparisons': 0, 'native_boundary_checks': 0, 'upstream_pass_credit': 0}
    setup = []
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            def compare(sql):
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) is None for e in events), (sql, events)
                assert normalized(events[0]) == normalized(events[1]), (sql, events)
                setup.append(sql)
                report['comparisons'] += 1

            columns = ','.join(f'c{i} int DEFAULT {i}' for i in range(128))
            compare(f'CREATE TABLE wide ({columns})')
            compare('CREATE TABLE extra (n int)')
            compare('INSERT INTO wide DEFAULT VALUES')
            for sources in ['wide a,wide b,wide c,wide d', 'wide a JOIN wide b ON true JOIN wide c ON true JOIN wide d ON true']:
                compare(f'SELECT coalesce(a.c0,NULL),coalesce(d.c127,NULL) FROM {sources}')
                compare(f'SELECT coalesce(a.c0,NULL),coalesce(d.c127,NULL) FROM {sources} LIMIT 0')
                # Origin OIDs differ between databases. Compare all projected values.
                sql = f'SELECT * FROM {sources}'
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) is None for e in events), sql
                assert rows(events[0]) == rows(events[1]) == [[str(i) for i in range(128)] * 4], sql
                report['comparisons'] += 1
                for sql in [f'SELECT *,1 FROM {sources}', f'SELECT 1 FROM {sources},extra e LIMIT 0']:
                    assert error_code(query(clients[1], sql)) == '54000', sql
                    report['native_boundary_checks'] += 1
            for c in clients:
                assert error_code(c.named_parse('SELECT coalesce(d.c127,NULL) FROM wide a,wide b,wide c,wide d WHERE a.c0=$1', 'wide')) is None
                assert error_code(c.named_bind('wide', values=(b'0',))) is None
                events = c.named_execute()
                assert error_code(events) is None and rows(events) == [['127']], events
                c.sync()
            report['prepared_engines'] = 2
            dump = ROOT / 'evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql'
            text = dump.read_text()
            body = re.search(r'^CREATE VIEW public.badge_posts AS\n(.*?);', text, re.M | re.S).group(1)
            for name in ['posts', 'topics', 'categories']:
                compare(re.search(r'^CREATE TABLE public\.' + name + r' \(.*?^\);', text, re.M | re.S).group())
            for id, restricted, badges in [(1, 'false', 'true'), (2, 'true', 'true'), (3, 'false', 'false')]:
                compare(f"INSERT INTO categories (id,name,name_lower,slug,created_at,updated_at,user_id,allow_badges,read_restricted) VALUES ({id},'category{id}','category{id}','category{id}','2026-01-01','2026-01-01',1,{badges},{restricted})")
            for id, category, visible, deleted in [(1,1,'true','NULL'), (2,2,'true','NULL'), (3,3,'true','NULL'), (4,1,'false','NULL'), (5,1,'true',"'2026-01-02'"), (6,99,'true','NULL')]:
                compare(f"INSERT INTO topics (id,title,created_at,updated_at,bumped_at,last_post_user_id,category_id,visible,deleted_at) VALUES ({id},'topic','2026-01-01','2026-01-01','2026-01-01',1,{category},{visible},{deleted})")
            for id, topic, kind, deleted in [(1,1,1,'NULL'),(2,1,4,'NULL'),(3,2,1,'NULL'),(4,3,1,'NULL'),(5,4,1,'NULL'),(6,5,1,'NULL'),(7,1,1,"'2026-01-02'"),(8,6,1,'NULL'),(9,1,2,'NULL'),(10,1,3,'NULL')]:
                compare(f"INSERT INTO posts (id,topic_id,post_number,raw,cooked,created_at,updated_at,last_version_at,post_type,deleted_at) VALUES ({id},{topic},{id},'body','body','2026-01-01','2026-01-01','2026-01-01',{kind},{deleted})")
            if stored_view:
                compare('CREATE VIEW public.badge_posts AS ' + body)
            target = 'SELECT * FROM public.badge_posts' if stored_view else body
            def view_body():
                events = [query(c, target) for c in clients]
                assert all(error_code(e) is None for e in events), events
                # Dynamic relation identities and column-origin metadata are separate gaps.
                schemas = [[{k:v for k,v in col.items() if k not in ['table','attribute']} for e in conversation if e['tag']=='T' for col in e['columns']] for conversation in events]
                assert schemas[0] == schemas[1], schemas
                values = [sorted(rows(e), key=lambda row: int(row[0])) for e in events]
                assert values[0] == values[1], values
                assert [row[0] for row in values[0]] == ['1','9','10'], values
                if kernel_fixture is not None:
                    kernel_fixture.write_text(json.dumps({
                        'setup': setup, 'query': body, 'rows': values[0],
                        'columns': [column['name'] for column in schemas[0]],
                    }))
                return {'output_columns': len(schemas[0]), 'matched_rows': len(values[0]), 'post_ids': ['1','9','10'], 'origin_metadata_compared': False}
            report['captured_select'] = view_body()
            if stored_view:
                for client in clients:
                    assert error_code(client.named_parse('SELECT id FROM public.badge_posts WHERE id=$1', 'view_read')) is None
                    assert error_code(client.named_bind('view_read', values=(b'1',))) is None
                    events = client.named_execute()
                    assert error_code(events) is None and rows(events) == [['1']], events
                    client.sync()
                report['prepared_view_engines'] = 2
            clients[1].close()
            sq.kill()
            sq = Server(base / 'squeal', base)
            clients[1] = NamedClient(sq.port)
            report['captured_select_after_restart'] = view_body()
            report['stored_view'] = stored_view
            report['dump_sha256'] = hashlib.sha256(dump.read_bytes()).hexdigest()
        finally:
            for c in clients: c.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
