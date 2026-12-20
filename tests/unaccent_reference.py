"""Live PostgreSQL observations, not Squeal SQL integration evidence."""
import hashlib
import json
import random
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT
from transaction_timeout_reference import reference
from pg_trgm_reference import literal


def generate():
    rules = ROOT / 'src/server/sql/unaccent_data/unaccent.rules'
    upstream = ROOT / '.cache/reference/postgresql-18.7/contrib/unaccent/unaccent.rules'
    assert rules.read_bytes() == upstream.read_bytes()
    sources = [line.split('\t')[0] for line in rules.read_text().splitlines()]
    inputs = sources + ['', 'foobar', 'ёлка', 'ЁЖИК', '˃˖˗˜', 'À', '℃℉', '℗', '1½', '〝', 'ℌ',
                        '猫 😀 \t\n', 'Hôtel Æsir Straße', ''.join(sources)]
    rng = random.Random(1871065)
    alphabet = sources + list('abcXYZ 019\t\n猫😀')
    for _ in range(400):
        inputs.append(''.join(rng.choice(alphabet) for _ in range(rng.randrange(150))))
    report = {'postgresql': '18.7', 'extension': 'unaccent 1.1',
              'rules_sha256': hashlib.sha256(rules.read_bytes()).hexdigest(), 'cases': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        server = reference(Path(temporary))
        client = Client(server.port)
        try:
            def run(sql):
                events = query(client, sql)
                assert error_code(events) is None, (sql, events)
                return rows(events)
            assert run('SHOW server_encoding') == [['UTF8']]
            run('CREATE EXTENSION unaccent')
            assert run("SELECT extversion FROM pg_extension WHERE extname='unaccent'") == [['1.1']]
            for text in inputs:
                result = run(f'SELECT unaccent({literal(text)})')
                report['cases'].append({'input': text, 'output': result[0][0]})
        finally:
            client.close()
            server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(generate(), indent=2))
