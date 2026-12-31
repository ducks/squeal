"""Compare aggregate definition diagnostics with the pinned PostgreSQL server."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference

SETUP = [
    "CREATE FUNCTION minus(float8,float8) RETURNS float8 AS 'SELECT $1-$2' LANGUAGE SQL",
    "CREATE FUNCTION rounded(float8,float8) RETURNS int AS 'SELECT CAST($1-$2 AS INT)' LANGUAGE SQL",
    "CREATE FUNCTION plus(bigint,bigint) RETURNS bigint AS 'SELECT $1+$2' LANGUAGE SQL",
    "CREATE FUNCTION smaller(anycompatible, anycompatible) RETURNS anycompatible "
    "LANGUAGE SQL AS 'SELECT least($1,$2)'",
    "CREATE FUNCTION triple(bigint,bigint,bigint) RETURNS bigint AS 'SELECT $1+$2+$3' LANGUAGE SQL",
]
NUM = 'CREATE AGGREGATE total(numeric) (stype=internal, sfunc=numeric_avg_accum, '
MOV = 'CREATE AGGREGATE total(float8) (stype=float8, sfunc=float8pl, '
SER = 'serialfunc=numeric_avg_serialize, deserialfunc=numeric_avg_deserialize'
CASES = [
    NUM + 'finalfunc_modify=wrong)',
    MOV + 'hypothetical)',
    'CREATE AGGREGATE position_of(int ORDER BY text) (stype=internal, sfunc=ordered_set_transition_multi, hypothetical)',
    'CREATE AGGREGATE position_of(int ORDER BY variadic text[]) (stype=internal, sfunc=ordered_set_transition_multi)',
    'CREATE AGGREGATE position_of(int) (stype=int, sfunc=int4pl, finalfunc=int4pl, finalfunc_extra)',
    NUM + 'serialfunc=numeric_avg_serialize)',
    NUM + 'deserialfunc=numeric_avg_deserialize)',
    NUM + 'serialfunc=numeric_avg_deserialize, deserialfunc=numeric_avg_deserialize)',
    NUM + 'serialfunc=numeric_avg_serialize, deserialfunc=numeric_avg_serialize)',
    NUM + SER + ', combinefunc=int4larger)',
    MOV + SER + ')',
    MOV + 'mstype=float8)',
    MOV + 'mstype=float8, msfunc=float8pl)',
    MOV + 'msfunc=float8pl)',
    MOV + 'minvfunc=float8mi)',
    MOV + 'mstype=float8, msfunc=float8pl, minvfunc=minus)',
    MOV + 'mstype=float8, msfunc=float8pl, minvfunc=rounded)',
    MOV + 'parallel=maybe)',
    'CREATE AGGREGATE total(int4) (stype=int8, sfunc=plus)',
    'CREATE AGGREGATE total(int4) (stype=int8, sfunc=smaller)',
    'CREATE OR REPLACE AGGREGATE plus(bigint,bigint) (stype=int8, sfunc=triple)',
    'CREATE AGGREGATE total(*) (stype=int8, sfunc=int8inc)',
    'CREATE AGGREGATE total(int4,int4) (stype=int4, sfunc=int4pl)',
    'CREATE AGGREGATE total(basetype=int4, stype1=int4, sfunc1=int4eq)',
    'CREATE AGGREGATE total("Stype1"=int, "Sfunc1"=int4pl, "Basetype"=int)',
    'CREATE AGGREGATE total(int) ("Stype"=int, "Sfunc"=int4pl, "Initcond"=\'0\')',
    "COMMENT ON AGGREGATE absent(*) IS 'x'",
    "COMMENT ON AGGREGATE absent(int4) IS NULL",
]


def observe(port):
    results = []
    with closing(Client(port)) as client:
        for sql in SETUP:
            events = query(client, sql)
            assert not error_code(events), (sql, events)
        for sql in CASES:
            events = query(client, sql)
            assert error_code(events), (sql, events)
            fields = [tuple(e['fields'].get(k) for k in 'SCMDHP') for e in events if e['tag'] in 'EN']
            results.append((sql, fields))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-aggregate-definitions-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        differences = [(x, y) for x, y in zip(expected, actual, strict=True) if x != y]
        assert not differences, differences
        print(f'{len(actual)} aggregate definition diagnostics matched PostgreSQL')
