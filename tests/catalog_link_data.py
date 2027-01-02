"""Extract linked bootstrap descriptors from the pinned PostgreSQL server."""
from contextlib import closing
import json
from pathlib import Path
import sys
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT
from transaction_timeout_reference import reference

TARGET = ROOT / 'src/server/sql/engine/catalog_links/bootstrap.json'

# Columns following pg_proc and pg_authid are appended to existing live
# snapshots. Other key descriptors are standalone system relations.
SOURCES = {
    'pg_statistic_ext_data': 'stxoid,stxdinherit',
    'pg_seclabel': 'objoid,classoid,objsubid,provider,label',
    'pg_shseclabel': 'objoid,classoid,provider,label',
    'pg_transform': 'oid,trftype,trflang,trffromsql::oid,trftosql::oid',
    'pg_subscription': 'oid,subdbid,subname,subowner',
    'pg_subscription_rel': 'srsubid,srrelid,srsubstate',
    'pg_user_mapping': 'oid,umuser,umserver',
    'pg_language': 'oid,lanname,lanowner,lanispl,lanpltrusted,lanplcallfoid,laninline,lanvalidator',
    'pg_ts_parser': 'oid,prsname,prsnamespace,prsstart::oid,prstoken::oid,prsend::oid,prsheadline::oid,prslextype::oid',
    'pg_ts_template': 'oid,tmplname,tmplnamespace,tmplinit::oid,tmpllexize::oid',
    'pg_ts_dict': 'oid,dictname,dictnamespace,dictowner,dicttemplate,dictinitoption',
    'pg_ts_config': 'oid,cfgname,cfgnamespace,cfgowner,cfgparser',
    'pg_ts_config_map': 'mapcfg,maptokentype,mapseqno,mapdict',
    'pg_shdescription': 'objoid,classoid,description',
    'pg_auth_members': 'oid,roleid,member,grantor,admin_option,inherit_option,set_option',
    'pg_authid': 'oid,rolname,rolsuper,rolinherit,rolcreaterole,rolcreatedb,rolcanlogin,rolreplication,rolbypassrls,rolconnlimit',
    'pg_proc': 'oid,proname,pronamespace,prorettype,pronargs,prosrc,provolatile,proisstrict,prosecdef,proparallel,prokind,proretset,proleakproof,proargtypes,prolang,provariadic,pronargdefaults,proargdefaults,probin,pg_get_function_sqlbody(oid) as prosqlbody,proallargtypes,proargmodes,proargnames,proowner,procost,prorows,prosupport::oid',
}


def extract(client):
    def get(sql):
        data = []
        while True:
            events = query(client, f"{sql} LIMIT 180 OFFSET {len(data)}")
            assert not error_code(events), events[:2]
            columns = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            batch = rows(events)
            data.extend(batch)
            if len(batch) < 180:
                return columns, data

    targets = {'pg_language', 'pg_ts_parser', 'pg_ts_template', 'pg_amproc', 'pg_operator', 'pg_range'}
    _, keys = get("SELECT * FROM pg_get_catalog_foreign_keys()")
    links = [f'SELECT {cols[1:-1]}::oid FROM {fk}' for fk, cols, pk, *_ in keys
             if fk in targets and pk == 'pg_proc']
    # Prefix operators created after initdb can reference factorial. The
    # bootstrap operator inventory has no remaining operator for this routine.
    links.append("SELECT 'pg_catalog.factorial(bigint)'::regprocedure::oid")
    # Built-in trigger entry points are installed without user pg_trigger
    # rows. Include their type input routine and support dependencies.
    links.append("SELECT oid FROM pg_proc WHERE prorettype = 'trigger'::regtype")
    predicates = {
        'pg_authid': 'WHERE oid <> 10',
        'pg_proc': f"""WHERE oid IN (WITH RECURSIVE dependencies(oid) AS (
                    ({' UNION '.join(links)}) UNION
                    SELECT p.prosupport::oid FROM dependencies d JOIN pg_proc p ON d.oid=p.oid
                    WHERE p.prosupport <> 0) SELECT oid FROM dependencies)""",
    }
    output = ['{']
    for table, fields in SOURCES.items():
        cols, data = get(f"SELECT {fields} FROM {table} {predicates.get(table, '')} ORDER BY ctid")
        output.append(f'"{table}": [{json.dumps(cols)}, [')
        output.append(',\n'.join(json.dumps(r, ensure_ascii=False) for r in data))
        output.append(']],')
    output[-1] = ']]'
    return '\n'.join(output + ['}', ''])


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        pg = reference(Path(tmp))
        try:
            with closing(NamedClient(pg.port)) as client:
                data = extract(client)
        finally:
            pg.kill()
    if sys.argv[1:] == ['--write']:
        TARGET.write_text(data)
    else:
        assert TARGET.read_text() == data
    print("Verified pinned linked catalog descriptors")
