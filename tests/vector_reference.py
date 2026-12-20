"""Generate live pgvector observations for native dense-vector primitives."""
import json
import random
import struct
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from extended_protocol_reference import Client
from halfvec_reference import reference, rows
from pg_trgm_reference import literal
from storage import ROOT


def generate():
    report = {'postgresql': '18.7', 'pgvector': '0.8.7', 'text': [], 'binary': [], 'ordering': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        server = reference(Path(temporary))
        client = Client(server.port)
        try:
            def run(sql):
                events = query(client, sql)
                assert error_code(events) is None, (sql, events)
                return rows(events)
            oid = int(run("SELECT oid FROM pg_type WHERE typname='vector'")[0][0])
            texts = ['[1,2,3]', ' [ 1 , -2 , 3.5 ] ', '[0,-0]', '[1e-46,-1e-46]',
                     '[1e-45,-1e-45]', '[3.4028234663852886e38]', '[0x1p-149]',
                     '[1.000000059604644775390625]', '[1.000000059604644775390626]',
                     '[\t1\r,\n2\f,\v3 ]', '', '[]', '[ ]', '[1,]', '[NaN]', '[Infinity]',
                     '[-Infinity]', '[nan(payload)]', '[4e38]', '[1]x', '1', '[', '[,]',
                     '[1,,2]', '[猫]', '[1a]', '[1 2]', '[1', '[0x1p9999]', '[1e-9999]']
            rng = random.Random(1871068)
            for _ in range(400):
                texts.append('[' + ','.join(f'{rng.randrange(-1000000,1000000)}e{rng.randrange(-55,34)}'
                                          for _ in range(rng.randrange(1,12))) + ']')
            for text in texts:
                events = query(client, f"SELECT {literal(text)}::vector::text, encode(vector_send({literal(text)}::vector),'hex')")
                failures = [e['fields'] for e in events if e['tag'] == 'E']
                report['text'].append({'input': text, 'error': failures[0] if failures else None,
                                       'result': rows(events)})
            payloads = [b'', b'\0', b'\0\1', b'\0\1\0']
            for dim in [-1, 0, 16001]:
                payloads.append(struct.pack('!hh', dim, 0))
            payloads += [struct.pack('!hh',1,0), struct.pack('!hhI',1,1,0),
                         struct.pack('!hhI',1,-1,0), struct.pack('!hhII',1,0,0,0)]
            words = [0, 0x80000000, 1, 0x80000001, 0x007fffff, 0x00800000,
                     0x3f800000, 0x7f7fffff, 0xff7fffff, 0x7f800000, 0xff800000, 0x7fc00000]
            words += [rng.getrandbits(32) for _ in range(1000)]
            payloads += [struct.pack('!hhI',1,0,word) for word in words]
            payloads += [struct.pack('!hhIII',3,0,0x3f800000,0x80000000,1)]
            for payload in payloads:
                events = client.parse('SELECT $1::text AS text, $1 AS value', [oid])
                bound = client.bind([payload], [1], [0,1]); events += bound
                if error_code(bound) is None: events += client.execute()
                events += client.sync()
                failures = [e['fields'] for e in events if e['tag'] == 'E']
                values = [e['value_hex'] for e in events if e['tag'] == 'D']
                report['binary'].append({'input_hex':payload.hex(),'error':failures[0] if failures else None,
                                         'result':values})
            valid = [c['input'] for c in report['text'] if c['error'] is None]
            pairs = [('[-0]','[0]'),('[1,2]','[1,2,0]'),('[1,3]','[1,2,9]')]
            pairs += [(rng.choice(valid),rng.choice(valid)) for _ in range(200)]
            for a,b in pairs:
                result = run(f'SELECT {literal(a)}::vector < {literal(b)}::vector, {literal(a)}::vector = {literal(b)}::vector')
                report['ordering'].append({'left':a,'right':b,'result':result[0]})
        finally:
            client.close()
            server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(generate(), indent=2))
