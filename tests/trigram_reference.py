"""Generate live C-locale pg_trgm observations for the Rust primitive tests."""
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
    report = {'postgresql': '18.7', 'extension': 'pg_trgm 1.6', 'locale': 'C',
              'extraction': [], 'pairs': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        server = reference(Path(temporary))
        client = Client(server.port)
        try:
            def run(sql):
                events = query(client, sql)
                assert error_code(events) is None, (sql, events)
                return rows(events)
            assert run('SELECT datctype FROM pg_database WHERE datname=current_database()') == [['C']]
            assert run('SHOW server_encoding') == [['UTF8']]
            run('CREATE EXTENSION pg_trgm')
            assert run("SELECT extversion FROM pg_extension WHERE extname='pg_trgm'") == [['1.6']]
            inputs = ['', 'a', 'ab', 'abc', 'cat', 'cats', 'CAT', 'cat cat', 'foo-bar', 'foo_bar',
                      'foo  bar', '123', "can't", '\tcat\n', '!!!', 'café', '猫', 'a猫b', 'İ', 'é é']
            rng = random.Random(1871062)
            alphabet = "abAB019 -_'\\\t\né猫İ"
            for _ in range(400):
                inputs.append(''.join(rng.choice(alphabet) for _ in range(rng.randrange(300))))
            for text in inputs:
                result = run(f'SELECT array_to_json(show_trgm({literal(text)}))::text')
                report['extraction'].append({'input': text, 'trigrams': json.loads(result[0][0])})
            pairs = [('', ''), ('cat', 'cats'), ('CAT', 'cat cat'), ('a', 'b'), ('café', 'cafe'),
                     ('猫', '猫'), ('foo-bar', 'foo bar'), ('123', '1234')]
            for _ in range(300):
                pairs.append((rng.choice(inputs), rng.choice(inputs)))
            for a, b in pairs:
                result = run(f"SELECT encode(float4send(similarity({literal(a)},{literal(b)})), 'hex'), "
                             f"encode(float4send(similarity_dist({literal(a)},{literal(b)})), 'hex')")
                report['pairs'].append({'left': a, 'right': b, 'similarity': result[0][0], 'distance': result[0][1]})
        finally:
            client.close()
            server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(generate(), indent=2))
