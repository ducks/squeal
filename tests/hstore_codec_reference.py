"""Generate live PostgreSQL expectations for native Rust hstore codec tests."""
import json
import random
import struct
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT
from transaction_timeout_reference import reference


def binary(pairs):
    out = struct.pack('!i', len(pairs))
    for key, value in pairs:
        out += struct.pack('!i', len(key)) + key
        out += struct.pack('!i', -1 if value is None else len(value))
        out += value or b''
    return out


def collect():
    texts = ['', ' ', 'a=>1', 'a=>NULL', 'a=>null', 'a=>"NULL"', 'a=>1,',
             'long=>2,a=>1', '猫=>值,a=>2', '""=>""', 'a=>\\NULL',
             'a=>1,a=>2', 'a,b=>c', 'a=>,', 'a=>=x', 'a=>a"b',
             '"a"=>"b"', 'a\\=b=>c\\,d', 'a=>\\n', '\t a \t=>\n b \r',
             'missing_arrow', 'a', 'a=', 'a= >b', 'a=>', 'a=>1,,',
             'a=>"unterminated', 'a=>"b"x', 'a=>b c', '=>x', 'a=>b\\',
             'a=>"b\\', ',','"a"x=>b', 'a=>b,猫=>"']
    rng = random.Random(1858)
    alphabet = 'ab=>, \\"\t猫é'
    for _ in range(100):
        texts.append(''.join(rng.choice(alphabet) for _ in range(rng.randrange(1, 32))))
    def quoted(text):
        return '"' + text.replace('\\', '\\\\').replace('"', '\\"') + '"'
    for _ in range(100):
        keys = {''.join(rng.choice(alphabet) for _ in range(rng.randrange(0, 12))) for _ in range(5)}
        texts.append(','.join(quoted(k) + '=>' + quoted(''.join(rng.choice(alphabet) for _ in range(8))) for k in sorted(keys)))
    good = binary([(b'long', b'1'), ('猫'.encode(), None), (b'a', b'')])
    binaries = [good, binary([]), binary([(b'a', b'1'), (b'a', b'2')]),
                struct.pack('!i', -1), struct.pack('!ii', 1, -1),
                binary([(b'\xff', b'1')]), binary([(b'a', b'\xff')]),
                binary([(b'a\0', b'1')]), binary([(b'a', b'1\0')]),
                struct.pack('!ii', 1, 2147483647),
                struct.pack('!ii', 1, 1) + b'a' + struct.pack('!i', -2),
                good + b'x', binary([]) + b'x']
    binaries.extend(good[:n] for n in range(len(good)))
    result = []
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        server = reference(Path(temporary))
        client = Client(server.port)
        try:
            assert error_code(query(client, 'CREATE EXTENSION hstore')) is None
            for item in [{'text': t} for t in texts] + [{'binary': list(b)} for b in binaries]:
                events = client.parse("SELECT $1::hstore::text, encode(hstore_send($1::hstore), 'hex')")
                assert error_code(events) is None, events
                data = item['text'].encode() if 'text' in item else bytes(item['binary'])
                events += client.bind([data], formats=[0 if 'text' in item else 1])
                if error_code(events) is None:
                    events += client.execute()
                code = error_code(events)
                item['error'] = code
                if code is None:
                    output, encoded = rows(events)[0]
                    item.update(output=output, encoded=list(bytes.fromhex(encoded)))
                item['events'] = events
                result.append(item)
                client.send('S')
                client.read_until({'Z'})
        finally:
            client.close()
            server.kill()
    return result


if __name__ == '__main__':
    print(json.dumps(collect(), indent=2))
