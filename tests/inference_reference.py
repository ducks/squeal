import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time

root = Path(__file__).resolve().parent.parent
bin = root / '.cache/reference/install/bin'
env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
with tempfile.TemporaryDirectory(prefix='squeal-inferred-parameters-') as tmp:
    env.update(HOME=tmp, LC_ALL='C', TZ='UTC')
    with socket.socket() as listener:
        listener.bind(('127.0.0.1', 0))
        port = listener.getsockname()[1]
    data = Path(tmp) / 'data'
    subprocess.run([str(bin / 'initdb'), '-D', str(data), '--no-locale', '--encoding=UTF8', '--auth=trust', '--username=tester'], env=env, stdout=subprocess.DEVNULL, check=True, timeout=30)
    with (Path(tmp) / 'postgres.log').open('w') as log:
        process = subprocess.Popen([str(bin / 'postgres'), '-D', str(data), '-h', '127.0.0.1', '-p', str(port), '-c', 'unix_socket_directories='], env=env, stdout=log, stderr=log)
        try:
            deadline = time.monotonic() + 10
            while True:
                ready = subprocess.run([str(bin / 'pg_isready'), '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres'], env=env, stdout=subprocess.DEVNULL, timeout=3)
                if ready.returncode == 0:
                    break
                if process.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError('reference startup failed')
                time.sleep(.05)
            result = subprocess.run(['ruby', str(root / 'tests/inference_reference.rb'), str(port)], env=env, capture_output=True, text=True, check=True, timeout=20)
            parsed = json.loads(result.stdout)
            assert parsed['server_version'] == 180007
            print(result.stdout)
        finally:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)
