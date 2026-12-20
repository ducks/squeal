"""PostgreSQL/pgvector contract only. No Squeal compatibility credit."""
import hashlib
import json
import struct
import tarfile
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from extended_protocol_reference import Client
from halfvec_reference import reference, rows, digest, module
from pg_trgm_reference import literal
from storage import ROOT


def qualify():
    report = {'engine': 'PostgreSQL 18.7 with pgvector 0.8.7',
              'squeal_pass_credit': 0, 'upstream_pass_credit': 0,
              'cases': [], 'binary_cases': []}
    source = ROOT / '.cache/pgvector-reference/pgvector-0.8.7'
    report['source_hashes'] = {name: digest(source / name) for name in
                               ['vector.control', 'sql/vector.sql', 'src/vector.c']}
    builder = module('vector_contract_builder', ROOT / 'scripts/build-pgvector-reference.py')
    archive = ROOT / '.cache/pgvector-0.8.7.tar.gz'
    assert digest(archive) == builder.PIN['source_sha256']
    with tarfile.open(archive, 'r:gz') as tar:
        upstream_sql = tar.extractfile('pgvector-0.8.7/test/sql/vector_type.sql').read()
    report['source_hashes']['test/sql/vector_type.sql'] = hashlib.sha256(upstream_sql).hexdigest()
    report['reference_manifest_sha256'] = digest(ROOT / '.cache/pgvector-reference/manifest.json')
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        server = reference(Path(temporary))
        client = Client(server.port)
        try:
            def check(sql, expected=None, code=None):
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
                result = rows(events)
                if expected is not None:
                    assert result == expected, (sql, result, expected)
                report['cases'].append({'sql': sql, 'events': events})
                return result

            check('SHOW server_encoding', [['UTF8']])
            check('DROP EXTENSION vector')
            check("SELECT typname FROM pg_type WHERE typname IN ('vector','halfvec','sparsevec')", [])
            check('BEGIN')
            check('CREATE EXTENSION vector WITH SCHEMA public')
            old = check("SELECT oid FROM pg_extension WHERE extname='vector'")
            check("SELECT '[1,2]'::vector::text, '[1,2]'::halfvec::text", [['[1,2]', '[1,2]']])
            check('ROLLBACK')
            check("SELECT extname FROM pg_extension WHERE extname='vector'", [])
            check("SELECT typname FROM pg_type WHERE typname IN ('vector','halfvec','sparsevec')", [])
            # PostgreSQL will not adopt a pre-existing public type into the extension.
            check("CREATE TYPE halfvec AS ENUM ('legacy')")
            check('CREATE EXTENSION vector WITH SCHEMA public', code='42710')
            check("SELECT extname FROM pg_extension WHERE extname='vector'", [])
            check("SELECT typname,typtype FROM pg_type WHERE typname IN ('vector','halfvec','sparsevec')", [['halfvec', 'e']])
            check("SELECT 'legacy'::halfvec::text", [['legacy']])
            check('DROP TYPE halfvec')
            check('CREATE EXTENSION vector WITH SCHEMA public')
            current = check("SELECT oid FROM pg_extension WHERE extname='vector'")
            assert old != current
            check('CREATE EXTENSION vector', code='42710')
            check('CREATE EXTENSION IF NOT EXISTS vector')
            check("SELECT extversion,extrelocatable FROM pg_extension WHERE extname='vector'", [['0.8.7', 't']])
            check("SELECT obj_description(oid,'pg_extension') FROM pg_extension WHERE extname='vector'",
                  [['vector data type and ivfflat and hnsw access methods']])
            catalog = check("SELECT t.oid,t.typname,t.typlen,t.typtype,t.typinput::text,t.typreceive::text,t.typsend::text,t.typmodin::text,t.typmodout::text "
                            "FROM pg_type AS t WHERE t.typname IN ('vector','halfvec','sparsevec') ORDER BY t.typname")
            assert [row[1] for row in catalog] == ['halfvec', 'sparsevec', 'vector']
            assert all(row[2:4] == ['-1', 'b'] for row in catalog)
            vector_oid = int(next(row[0] for row in catalog if row[1] == 'vector'))
            check("SELECT t.typname FROM pg_depend AS d JOIN pg_type AS t ON d.objid=t.oid "
                  "JOIN pg_extension AS e ON d.refobjid=e.oid WHERE e.extname='vector' "
                  "AND d.classid='pg_type'::regclass AND d.refclassid='pg_extension'::regclass "
                  "AND d.deptype='e' ORDER BY t.typname", [['_halfvec'], ['_sparsevec'], ['_vector'], ['halfvec'], ['sparsevec'], ['vector']])
            check("SELECT amname FROM pg_am WHERE amname IN ('hnsw','ivfflat') ORDER BY amname", [['hnsw'], ['ivfflat']])
            check("SELECT 'vector_in'::regproc::text, 'halfvec_in'::regproc::text", [['vector_in', 'halfvec_in']])
            check("SELECT 'vector_dims'::regproc", code='42725')
            check("SET search_path='' ")
            check("SELECT '[1]'::vector", code='42704')
            check("SELECT '[1]'::public.vector::text, public.vector_dims('[1,2]'::public.vector)", [['[1]', '2']])
            check('SET search_path=public')
            check('BEGIN')
            check("COMMENT ON EXTENSION vector IS 'temporary'")
            check('ROLLBACK')
            check("SELECT obj_description(oid,'pg_extension') FROM pg_extension WHERE extname='vector'",
                  [['vector data type and ivfflat and hnsw access methods']])
            check("SELECT pg_typeof(vector_dims('[1,2]'::vector))::text, pg_typeof(vector_norm('[3,4]'::vector))::text", [['integer', 'double precision']])
            check("SELECT vector_dims('[1,2]'::vector), vector_norm('[3,4]'::vector), l2_distance('[0,0]'::vector,'[3,4]'::vector)", [['2', '5', '5']])
            check("SELECT '[1,2]'::vector < '[1,2,0]'::vector, '[-0]'::vector = '[0]'::vector", [['t', 't']])
            check("SELECT vector_dims(NULL::vector), vector_norm(NULL::vector)", [[None, None]])
            check("SELECT '[1,2]'::vector(3)", code='22000')
            check("SELECT NULL::vector(0)", code='22023')
            check("SELECT NULL::vector(16001)", code='22023')
            check("SELECT vector_dims(('[' || repeat('0,',15999) || '0]')::vector)", [['16000']])
            check("SELECT ('[' || repeat('0,',16000) || '0]')::vector", code='54000')
            for text in ['[1,2,3]', ' [ 1 , -2 , 3.5 ] ', '[0,-0]', '[1e-46,-1e-46]',
                         '[1e-45,-1e-45]', '[3.4028234663852886e38]', '[0x1p-149]',
                         '[1.000000059604644775390625]', '[1.000000059604644775390626]']:
                check(f"SELECT {literal(text)}::vector::text, encode(vector_send({literal(text)}::vector),'hex')")
            for text, code in [('', '22P02'), ('[]', '22000'), ('[1,]', '22P02'),
                               ('[NaN]', '22000'), ('[Infinity]', '22000'),
                               ('[4e38]', '22003'), ('[1]x', '22P02')]:
                check(f'SELECT {literal(text)}::vector', code=code)
            check('SET extra_float_digits=0')
            check("SELECT '[1.0000001]'::vector::text", [['[1.0000001]']])
            check('RESET extra_float_digits')
            # Capture unchanged upstream scalar statements with original errors intact.
            upstream = upstream_sql.decode().split('SELECT unnest', 1)[0]
            for sql in upstream.splitlines():
                if sql.startswith('SELECT ') and sql.endswith(';'):
                    report['cases'].append({'sql': sql, 'upstream_statement': True, 'events': query(client, sql)})
            payloads = [('null', None), ('short', b'\0'), ('empty', struct.pack('!hh', 0, 0)),
                        ('reserved', struct.pack('!hhf', 1, 1, 1)),
                        ('zero', struct.pack('!hhf', 1, 0, 0)),
                        ('negative_zero', struct.pack('!hhf', 1, 0, -0.0)),
                        ('subnormal', struct.pack('!hhI', 1, 0, 1)),
                        ('nan', struct.pack('!hhI', 1, 0, 0x7fc00000)),
                        ('infinity', struct.pack('!hhI', 1, 0, 0x7f800000)),
                        ('trailing', struct.pack('!hhff', 1, 0, 1, 2)),
                        ('mixed', struct.pack('!hhfff', 3, 0, 1, -0.0, 3.5))]
            for name, payload in payloads:
                for fmt in [0, 1]:
                    events = client.parse('SELECT $1 AS value', [vector_oid]) + client.describe('S')
                    bound = client.bind([payload], [1], [fmt])
                    events += bound
                    if error_code(bound) is None:
                        events += client.describe('P') + client.execute()
                    events += client.sync()
                    code = {'short': '08P01', 'empty': '22000', 'reserved': '22000',
                            'nan': '22000', 'infinity': '22000', 'trailing': '22P03'}.get(name)
                    assert error_code(events) == code, (name, events)
                    if code is None and fmt == 1:
                        values = [e['value_hex'] for e in events if e['tag'] == 'D']
                        assert values == [[None if payload is None else payload.hex()]], (name, values)
                    report['binary_cases'].append({'name': name, 'format': fmt, 'input_hex': None if payload is None else payload.hex(), 'events': events})
            check('CREATE TABLE embeddings (id int, value halfvec(2))')
            check("INSERT INTO embeddings VALUES (1,'[1,2]')")
            check('DROP EXTENSION vector', code='2BP01')
            check('BEGIN')
            check('DROP EXTENSION vector CASCADE')
            check("SELECT column_name FROM information_schema.columns WHERE table_name='embeddings' ORDER BY ordinal_position", [['id']])
            check('ROLLBACK')
            check('SELECT value::text FROM embeddings', [['[1,2]']])
            check('CREATE SCHEMA relocated')
            check('ALTER EXTENSION vector SET SCHEMA relocated')
            check("SELECT value::text FROM embeddings", [['[1,2]']])
            check("SELECT '[1]'::public.halfvec", code='42704')
            check("SELECT '[1]'::relocated.halfvec::text", [['[1]']])
            check('ALTER EXTENSION vector SET SCHEMA public')
            report['rolled_back_extension_oid'] = old
            report['installed_extension_oid'] = current
            report['type_catalog'] = catalog
        finally:
            client.close()
            server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
