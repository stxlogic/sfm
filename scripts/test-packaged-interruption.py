"""Run with python3 scripts/test-packaged-interruption.py path/to/sfm.deb."""
import hashlib
import os
from pathlib import Path
import signal
import subprocess as sp
import sys
import tempfile
import time


def xdo(*args):
    return sp.check_output(['xdotool', *args], text=True, timeout=10).strip()


def keys(*args):
    xdo('key', '--delay', '2', *args)


def navigate(folder):
    keys('ctrl+l')
    time.sleep(.1)
    keys('ctrl+a')
    xdo('type', '--delay', '3', str(folder))
    keys('Return')
    time.sleep(.45)


def launch(binary):
    proc = sp.Popen([binary])
    try:
        window = xdo('search', '--sync', '--onlyvisible', '--pid', str(proc.pid), '--name', '.+').splitlines()[0]
        xdo('windowfocus', window)
        time.sleep(1)
        return proc
    except BaseException:
        proc.kill()
        proc.wait()
        raise


def wait_until(proc, condition):
    deadline = time.monotonic() + 20
    while not condition():
        if proc.poll() is not None or time.monotonic() > deadline:
            raise RuntimeError('Packaged transfer did not reach expected state')
        time.sleep(.001)


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').digest()


def exercise(binary, root, case):
    print('Starting', case, flush=True)
    src, dst = root / 'src', root / 'dst'
    src.mkdir(parents=True)
    dst.mkdir()
    moving = case == 'move'
    folder = moving or case == 'merge'
    incoming, output = (src / 'tree', dst / 'tree') if folder else (src, dst)
    if folder:
        incoming.mkdir()
        output.mkdir()
    count = 512 if moving else 8 if folder else 1
    size = 4096 if moving else (4 if folder else 64) * 1024 * 1024
    expected = {}
    for i in range(count):
        path = incoming / f'file{i}'
        path.write_bytes((i + 1).to_bytes(4, 'little') * (size // 4))
        expected[path.name] = digest(path)
    target = output / 'file0'
    if case == 'overwrite':
        target.write_bytes(b'previous')
    unrelated = output / 'only-here'
    unrelated.write_bytes(b'keep')
    partial = {}
    committed = {}

    def published():
        return [name for name in os.listdir(output) if name in expected]

    def interrupted():
        if moving:
            return len(os.listdir(incoming)) < count
        if folder:
            return bool(published())
        return any(p.stat().st_size > 0 for p in output.glob('.efm-copy-*.tmp'))

    def verify():
        assert unrelated.read_bytes() == b'keep'
        for name, checksum in expected.items():
            if not moving or (incoming / name).exists():
                assert digest(incoming / name) == checksum
        for name, checksum in (partial | committed).items():
            assert digest(output / name) == checksum

    for retry in (False, True):
        proc = launch(binary)
        try:
            navigate(src)
            verify()
            if retry and not folder:
                if case == 'overwrite':
                    assert target.read_bytes() == b'previous'
                else:
                    assert not target.exists()
            matches = len(committed)
            keys('ctrl+a', 'ctrl+x' if moving else 'ctrl+c')
            time.sleep(.2)
            navigate(dst)
            print('Retry' if retry else 'Transfer', case, flush=True)
            keys('ctrl+v')
            if folder or case == 'overwrite':
                time.sleep(2)
                # Cancel is focused. The previous button is Merge or Overwrite.
                keys('shift+Tab', 'Return')
                if matches:
                    time.sleep(2)
                    if matches == 1:
                        keys('shift+Tab', 'Return')
                    else:
                        keys('Tab', 'Tab', 'Return')
            if not retry:
                wait_until(proc, interrupted)
                proc.kill()
                assert proc.wait() == -signal.SIGKILL
                partial = {p.name: digest(p) for p in output.glob('.efm-copy-*.tmp')}
                verify()
                if folder:
                    done = published()
                    committed = {name: expected[name] for name in done}
                    for name in done:
                        assert digest(output / name) == expected[name]
                    remaining = len(list(incoming.glob('file*')))
                    if moving:
                        assert len(done) == count and 0 < remaining < count
                    else:
                        assert 0 < len(done) < count
                    print('SIGKILL:', len(done), 'published,', remaining, 'remaining', flush=True)
                else:
                    assert len(partial) == 1, os.listdir(output)
                    length = (output / next(iter(partial))).stat().st_size
                    assert 0 < length < size, length
                    assert target.read_bytes() == b'previous' if case == 'overwrite' else not target.exists()
                    print('SIGKILL:', length, 'of', size, 'bytes staged', flush=True)
            else:
                wait_until(proc, lambda: not incoming.exists() if moving else
                           len(published()) == count and target.stat().st_size == size)
                time.sleep(.4)
                verify()
                for name, checksum in expected.items():
                    assert digest(output / name) == checksum
                assert set(os.listdir(output)) == set(expected) | set(partial) | {'only-here'}
                assert proc.poll() is None
                print('PASS', case, 'relaunch and retry', flush=True)
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=10)


def main():
    if not __debug__:
        raise RuntimeError('Assertions must be enabled')
    if len(sys.argv) == 2:
        with tempfile.TemporaryDirectory(prefix='sfm-kill-') as tmp:
            root = Path(tmp)
            sp.run(['dpkg-deb', '-x', sys.argv[1], root], check=True)
            env = os.environ.copy()
            for name in ('HOME', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME', 'XDG_DATA_HOME',
                         'XDG_STATE_HOME', 'XDG_RUNTIME_DIR'):
                (root / name).mkdir(mode=0o700)
                env[name] = str(root / name)
            for name in ('WAYLAND_DISPLAY', 'DBUS_SESSION_BUS_ADDRESS', 'WAYLAND_SOCKET'):
                env.pop(name, None)
            command = ['xvfb-run', '-a', 'dbus-run-session', '--', sys.executable,
                       __file__, '--isolated', root]
            raise SystemExit(sp.run(command, env=env).returncode)
    elif len(sys.argv) == 3 and sys.argv[1] == '--isolated':
        root = Path(sys.argv[2])
        for case in ('copy', 'overwrite', 'merge', 'move'):
            exercise(root / 'usr/bin/sfm', root / case, case)
    else:
        raise SystemExit(__doc__)


if __name__ == '__main__':
    main()
