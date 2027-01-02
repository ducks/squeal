"""FunctionCall errors return ReadyForQuery without an extended Sync."""
from contextlib import closing
from pathlib import Path
import struct
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native):
    with closing(NamedClient(port)) as client:
        def call(code, status, payload):
            client.send('F',payload)
            result=client.read_until({'Z'})
            assert error_code(result)==code and result[-1]['status']==status,result

        # lo_unlink with a nonexistent OID. The native server has no LO storage.
        unlink = struct.pack('!IHHHIIH',964,1,1,1,4,42,1)
        code = '0A000' if native else '42704'
        call(code,'I',unlink)
        assert rows(query(client,"SELECT 1")) == [['1']]
        query(client,"BEGIN")
        query(client,"SAVEPOINT before_call")
        call(code,'E',unlink)
        call('25P02','E',unlink)
        assert error_code(query(client,"SELECT 1")) == '25P02'
        assert query(client,"ROLLBACK TO SAVEPOINT before_call")[-1]['status']=='T'
        assert rows(query(client,"SELECT 2")) == [['2']]
        assert query(client,"COMMIT")[-1]['status']=='I'
        if native:
            for bad in (b'',unlink[:-1],unlink+b'x',struct.pack('!IHHI',964,0,1,0xfffffffe)):
                call('08P01','I',bad)
            assert rows(query(client,"SELECT 3")) == [['3']]


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base=Path(tmp)
        for native in (False,True):
            server=Server(base / 'native',base) if native else reference(base)
            try:
                observe(server.port,native)
            finally:
                server.kill()
        print("FunctionCall recovery and savepoint checks passed")
