"""Exercise the facilities required by the offline suites, inside the test namespace."""
import errno
import http.client
import os
from pathlib import Path
import shutil
import socket
import subprocess
import threading


def probe():
    assert socket.if_nameindex() == [(1, 'lo')]
    assert not any(os.environ.get(key) for key in (
        'DISPLAY', 'DBUS_SESSION_BUS_ADDRESS', 'WAYLAND_DISPLAY', 'GH_TOKEN', 'SSH_AUTH_SOCK'))
    assert not any(Path(p).exists() for p in ['/home', '/run/user', '/tmp/.X11-unix', '/sdk-other'])
    for folder in ['/sdk', '/input', '/usr']:
        try:
            (Path(folder) / 'probe').touch(exist_ok=False)
        except OSError as exc:
            assert exc.errno == errno.EROFS
        else:
            raise AssertionError('Writable input')
    for tool in ['WebKitWebDriver', 'Xvfb', 'dbus-run-session', 'firefox', 'rustc', 'rustdoc', 'node']:
        assert shutil.which(tool), tool
    for family, expected in [('Arial', b'Liberation Sans'), ('sans-serif', b'Noto Sans'),
                             ('monospace', b'DejaVu Sans Mono')]:
        assert subprocess.check_output(['fc-match', '-f', '%{family}', family]) == expected
    assert subprocess.check_output(['git', 'remote']) == b''
    with socket.socket(socket.AF_UNIX) as ipc:
        ipc.bind('/tmp/private.sock')
    os.unlink('/tmp/private.sock')
    with socket.socket() as server:
        server.bind(('127.0.0.1', 0))
        server.listen()

        def respond():
            with server.accept()[0] as conn:
                assert conn.recv(1024).startswith(b'GET /probe ')
                conn.sendall(b'HTTP/1.0 200 OK\r\n\r\nlocal')

        thread = threading.Thread(target=respond)
        thread.start()
        client = http.client.HTTPConnection(*server.getsockname(), timeout=5)
        client.request('GET', '/probe')
        assert client.getresponse().read() == b'local'
        client.close()
        thread.join()
    print('PASS private IPC, simulated HTTP, read-only inputs, offline tools')


if __name__ == '__main__':
    if not __debug__:
        raise SystemExit(78)
    probe()
