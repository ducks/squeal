"""Compare large object fastpaths with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile
import struct
import subprocess
from storage import ROOT

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        def call(oid,*values):
            data = struct.pack("!IHHH",oid,1,1,len(values))
            for value in values:
                if isinstance(value, int):
                    value=struct.pack("!i",value)
                data+=struct.pack("!I",len(value))+value
            client.send("F",data+struct.pack("!H",1))
            events=client.read_until({"Z"})
            assert error_code(events) is None,events
            reply=[e["body_hex"] for e in events if e["tag"]=="V"]
            assert len(reply)==1,events
            results.append((oid,reply,events[-1]["status"]))

        if not restart:
            call(715, 420)
        check("BEGIN")
        call(952,420,393216)
        call(955,0,bytes(range(256))*9)
        call(956,0,2042,0)
        call(954,0,16)
        call(958,0)
        call(953,0)
        check("COMMIT")
        check("SELECT lo_get(420,2042,16)")
        if restart:
            call(964,420)
    with tempfile.TemporaryDirectory() as tmp:
        source=Path(tmp)/"source"
        output=Path(tmp)/"output"
        source.write_bytes(bytes(range(256))*140)
        script=f"\\lo_import '{source}'\n\\lo_export :LASTOID '{output}'\n\\lo_unlink :LASTOID\n"
        subprocess.run([str(ROOT/".cache/reference/install/bin/psql"),"-X","-q","-w","-v","ON_ERROR_STOP=1",
                        "-h","127.0.0.1","-p",str(port),"-U","tester","-d","postgres"],
                       input=script,text=True,check=True,timeout=15)
        assert output.read_bytes()==source.read_bytes()
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'large object fastpath observations matched PostgreSQL')
