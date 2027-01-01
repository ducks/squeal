"""Compare static support metadata and live catalog relationships."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart):
    result = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert not error_code(events), (sql, events[-4:])
            fields = [(f['name'], f['oid']) for e in events if e['tag'] == 'T'
                      for f in e['columns']]
            result.append((sql, fields, rows(events)))
        if not restart:
            check("CREATE TYPE pending_type")
            check("CREATE OPERATOR @! (RIGHTARG=int8, FUNCTION=factorial)")
            check("CREATE SEQUENCE ticket AS int START 42 INCREMENT 5")
            check("CREATE TABLE supplier (id int PRIMARY KEY)")
            check("CREATE TABLE shipment (supplier_id bigint REFERENCES supplier)")
            check("CREATE TABLE profile (id int, label text) PARTITION BY RANGE (id)")
            check("CREATE TABLE missing PARTITION OF profile DEFAULT")
            check("CREATE ROLE holder")
            check("CREATE ROLE observer")
            check("GRANT holder TO observer")
            check("ALTER ROLE observer SET search_path = tenant_data")
            check("COMMENT ON ROLE observer IS 'watcher'")
            check("ALTER DEFAULT PRIVILEGES FOR ROLE holder REVOKE INSERT ON TABLES FROM holder")
            check("CREATE FOREIGN DATA WRAPPER local_wrapper")
            check("CREATE SERVER external_source FOREIGN DATA WRAPPER local_wrapper")
            check("CREATE FOREIGN TABLE inventory (id int, note text) SERVER external_source")
            check("CREATE FUNCTION inspect() RETURNS trigger AS $$BEGIN RETURN NEW; END$$ LANGUAGE plpgsql")
            check("CREATE TRIGGER observe BEFORE INSERT ON supplier FOR EACH ROW EXECUTE FUNCTION inspect()")
        check("SELECT typname,typinput::oid,typoutput::oid,typisdefined FROM pg_type "
              "WHERE typname='pending_type'")
        check("SELECT oprname,proname,prosrc,prorettype,proargtypes FROM pg_operator "
              "JOIN pg_proc ON oprcode=pg_proc.oid WHERE oprname='@!'")
        check("SELECT oid,lanname,lanowner,lanplcallfoid,laninline,lanvalidator FROM pg_language ORDER BY oid")
        check("SELECT oid,proname,prolang FROM pg_proc WHERE oid IN (383,945,2247,12774) ORDER BY oid")
        check("SELECT cfgname,cfgnamespace,cfgowner,cfgparser FROM pg_ts_config ORDER BY cfgname")
        check("SELECT dictname,dicttemplate FROM pg_ts_dict ORDER BY dictname")
        check("SELECT pg_class.relname,seqtypid,seqstart,seqincrement FROM pg_sequence "
              "JOIN pg_class ON seqrelid=pg_class.oid WHERE relname='ticket'")
        check("SELECT conpfeqop,conppeqop,conffeqop FROM pg_constraint "
              "WHERE conrelid='shipment'::regclass AND contype='f'")
        check("SELECT partstrat,partnatts,partattrs,partclass,partcollation,partdefid='missing'::regclass "
              "FROM pg_partitioned_table WHERE partrelid='profile'::regclass")
        check("SELECT tgname,tgattr,proname FROM pg_trigger JOIN pg_proc ON tgfoid=pg_proc.oid "
              "WHERE tgrelid='supplier'::regclass AND tgname='observe'")
        check("SELECT r.rolname,s.rolname,m.admin_option FROM pg_auth_members m "
              "JOIN pg_authid r ON m.roleid=r.oid JOIN pg_authid s ON m.member=s.oid "
              "WHERE s.rolname='observer'")
        check("SELECT setdatabase, setconfig FROM pg_db_role_setting s JOIN pg_authid r ON "
              "s.setrole=r.oid WHERE r.rolname='observer'")
        check("SELECT description FROM pg_shdescription s JOIN pg_authid r ON "
              "s.objoid=r.oid WHERE r.rolname='observer' AND s.classoid=1260")
        check("SELECT defaclnamespace,defaclobjtype FROM pg_default_acl d JOIN pg_authid r ON "
              "d.defaclrole=r.oid WHERE r.rolname='holder'")
        check("SELECT s.srvname,w.fdwname FROM pg_foreign_table t JOIN pg_foreign_server s ON "
              "s.oid=t.ftserver JOIN pg_foreign_data_wrapper w ON w.oid=s.srvfdw "
              "WHERE t.ftrelid='inventory'::regclass")
        # The real audit should cover all objects above and again after replay.
        audit = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/oidjoins.sql'
        events = query(client, audit.read_text())
        messages = [e['fields']['M'] for e in events if e['tag'] == 'N']
        assert not error_code(events), events[-4:]
        assert len(messages) == 219, [m for m in messages if not m.startswith('checking ')]
        result.append((audit.name, messages))
        if restart:
            check("BEGIN")
            check("DROP SEQUENCE ticket")
            check("SELECT count(*) FROM pg_sequence")
            check("ROLLBACK")
            check("SELECT count(*) FROM pg_sequence")
    return result


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, False) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            sq = Server(base / 'sq', base)
            try:
                actual.extend(observe(sq.port, restart))
            finally:
                sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'catalog links matched PostgreSQL through restart')
