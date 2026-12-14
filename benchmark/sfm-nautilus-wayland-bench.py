"""Benchmark SFM and Nautilus on a private, headless labwc session."""
import argparse
import os
from pathlib import Path
import runpy
import signal
import socket
import struct
import subprocess
import tempfile
import time

shared = runpy.run_path(str(Path(__file__).with_name('sfm-nautilus-bench.py')))
phase = shared['phase']


class Wayland:
    """The registry, foreign toplevel and virtual pointer requests used here."""

    def __init__(self, connection):
        self.connection = connection
        self.reader = connection.makefile('rb')
        self.send(1, 1, 2)  # wl_display.get_registry
        self.send(1, 0, 3)  # wl_display.sync
        globals_by_interface = {}
        while True:
            object_id, opcode, data = self.receive()
            if object_id == 3:
                break
            if object_id == 2 and opcode == 0:
                name, size = struct.unpack_from('=II', data)
                interface = data[8:8 + size - 1]
                globals_by_interface[interface] = name
        for interface, object_id in [(b'zwlr_virtual_pointer_manager_v1', 4),
                                     (b'zwlr_foreign_toplevel_manager_v1', 5)]:
            name = globals_by_interface[interface]
            wire_string = struct.pack('=I', len(interface) + 1) + interface + bytes(4 - len(interface) % 4)
            self.request(2, 0, struct.pack('=I', name) + wire_string + struct.pack('=II', 1, object_id))
        self.send(4, 0, 0, 6)  # create_virtual_pointer, default seat

    def request(self, object_id, opcode, payload):
        header = struct.pack('=II', object_id, ((8 + len(payload)) << 16) | opcode)
        self.connection.sendall(header + payload)

    def send(self, object_id, opcode, *words):
        self.request(object_id, opcode, struct.pack(f'={len(words)}I', *words))

    def receive(self):
        header = self.reader.read(8)
        if not header:
            raise RuntimeError('Wayland compositor disconnected')
        object_id, size_opcode = struct.unpack('=II', header)
        opcode = size_opcode & 0xffff
        data = self.reader.read((size_opcode >> 16) - 8)
        if object_id == 1 and opcode == 0:
            raise RuntimeError(f'Wayland protocol error: {data[12:].rstrip(bytes(1)).decode()}')
        return object_id, opcode, data

    def maximize_window(self):
        handle = None
        title = ''
        while True:
            object_id, opcode, data = self.receive()
            if object_id == 5 and opcode == 0:
                handle, = struct.unpack('=I', data)
            if object_id == handle and opcode == 0:
                title = data[4:-1].rstrip(bytes(1)).decode()
            if object_id == handle and opcode == 5:  # done
                self.send(handle, 0)  # set_maximized
                return title

    def move_to_listing(self):
        self.send(6, 1, self.timestamp(), 800, 550, 1100, 750)
        self.send(6, 4)  # frame

    def scroll(self, direction):
        for _ in range(4):
            self.send(6, 5, 0)  # axis_source: wheel
            self.request(6, 7, struct.pack('=IIii', self.timestamp(), 0, 15 * 256 * direction, direction))
            self.send(6, 4)
            time.sleep(.03)

    @staticmethod
    def timestamp():
        return int(time.monotonic() * 1000) & 0xffffffff


def benchmark(trials, sfm, view):
    record = shared['result_writer']('xwayland-' + view)
    with tempfile.TemporaryDirectory(prefix='sfm-nautilus-wayland-') as temporary:
        root = Path(temporary)
        home = root / 'home'
        home.mkdir()
        for number in range(1000):
            (home / f'file-{number:04d}.txt').write_text('Benchmark fixture\n')
        runtime = root / 'runtime'
        runtime.mkdir(mode=0o700)
        env = dict(os.environ, HOME=str(home), XDG_RUNTIME_DIR=str(runtime),
                   WLR_BACKENDS='headless', WLR_HEADLESS_OUTPUTS='1', WLR_RENDERER='pixman',
                   GDK_BACKEND='wayland', XDG_SESSION_TYPE='wayland', GSETTINGS_BACKEND='memory',
                   GTK_USE_PORTAL='0', NO_AT_BRIDGE='1', GTK_A11Y='none')
        for name in ('DISPLAY', 'WAYLAND_DISPLAY', 'WAYLAND_SOCKET'):
            env.pop(name, None)
        config = root / 'labwc'
        config.mkdir()
        (config / 'rc.xml').write_text('<labwc_config/>')
        x11_display = runtime / 'x11-display'
        (config / 'autostart').write_text('printf "%s\\n" "$DISPLAY" > "$XDG_RUNTIME_DIR/x11-display"\n')
        with (root / 'labwc.log').open('w+') as log:
            compositor = subprocess.Popen(['labwc', '-C', str(config)], env=env, stdout=log, stderr=log, start_new_session=True)
            try:
                for _ in range(100):
                    sockets = [path for path in runtime.glob('wayland-*') if path.is_socket()]
                    if sockets and x11_display.is_file():
                        break
                    if compositor.poll() is not None:
                        break
                    time.sleep(.1)
                if not sockets or not x11_display.is_file():
                    log.seek(0)
                    raise RuntimeError(f'labwc did not open the requested display: {log.read()}')
                env['WAYLAND_DISPLAY'] = sockets[0].name
                display_name = x11_display.read_text().strip()
                if not display_name:
                    raise RuntimeError('labwc did not provide an Xwayland DISPLAY')
                sfm_env = dict(env, DISPLAY=display_name, GDK_BACKEND='x11')
                sfm_env.pop('XAUTHORITY', None)
                subprocess.run(['wlr-randr', '--output', 'HEADLESS-1', '--custom-mode', '1100x750@60Hz'],
                               env=env, check=True)
                for trial in range(1, trials + 1):
                    apps = ('sfm', 'nautilus') if trial % 2 else ('nautilus', 'sfm')
                    for app in apps:
                        run_app(app, trial, root, home, sockets[0],
                                sfm_env if app == 'sfm' else env, record, sfm, view, compositor.pid)
            finally:
                if compositor.poll() is None:
                    compositor.terminate()
                compositor.wait(timeout=10)


def run_app(app, trial, root, home, display, env, record, sfm, view, compositor_pid):
    profile = root / f'{app}-{trial}'
    profile.mkdir()
    app_env = dict(env, **{
        f'XDG_{kind.upper()}_HOME': str(profile / kind) for kind in ('config', 'data', 'cache', 'state')
    })
    if view == 'list':
        app_env['GSETTINGS_BACKEND'] = 'keyfile'
        if app == 'nautilus':
            for schema, key, value in [('preferences', 'default-folder-viewer', 'list-view'),
                                       ('list-view', 'default-zoom-level', 'small')]:
                subprocess.run(['gsettings', 'set', 'org.gnome.nautilus.' + schema, key, value],
                               env=app_env, check=True)
        else:
            settings = profile / 'config/com.stxlogic.sfm/settings.json'
            settings.parent.mkdir(parents=True)
            settings.write_text('{"sfm.view.layout":"list","sfm.view.listIconSize":"24",'
                                '"sfm.view.groupBy":"None","sfm.view.sort":"name:asc",'
                                '"sfm.import.electron":"true"}')
    command = [str(sfm) if app == 'sfm' else '/usr/bin/nautilus']
    if app == 'nautilus':
        command.extend(['--new-window', str(home)])
    with socket.socket(socket.AF_UNIX) as connection, (profile / 'log').open('w+') as log:
        connection.settimeout(15)
        connection.connect(str(display))
        wayland = Wayland(connection)
        proc = subprocess.Popen(command, env=app_env, stdout=log, stderr=log, start_new_session=True)
        try:
            title = wayland.maximize_window()
            time.sleep(3)
            xwayland = app_env['GDK_BACKEND'] == 'x11'
            if xwayland:
                result = subprocess.run(['xdotool', 'search', '--onlyvisible', '--pid', str(proc.pid)],
                                        env=app_env, capture_output=True, text=True)
                if result.returncode or not result.stdout.strip():
                    raise RuntimeError(f'Could not verify the Xwayland window: {result.stderr}')
            # XWayland can exit when the last X11 client closes. Only SFM uses it.
            display_pids = [compositor_pid]
            for path in (Path('/proc').glob('[0-9]*/comm') if xwayland else ()):
                try:
                    pid = int(path.parent.name)
                    if os.getpgid(pid) == compositor_pid and path.read_text().strip() == 'Xwayland':
                        display_pids.append(pid)
                except (OSError, ProcessLookupError):
                    continue
            if xwayland and len(display_pids) != 2:
                raise RuntimeError('Could not identify the private XWayland process')
            wayland.move_to_listing()
            idle = phase(proc.pid, display_pids=display_pids)
            scroll = phase(proc.pid, wayland.scroll, display_pids)
            if not idle['processes'] or not scroll['processes']:
                raise RuntimeError(f'Could not sample {app} processes')
            record(app=app, view=view, executable=command[0], display_processes=len(display_pids),
                   backend='xwayland' if xwayland else 'wayland',
                   trial=trial, title=title, idle=idle, scroll=scroll)
        except (TimeoutError, RuntimeError) as error:
            log.seek(0)
            raise RuntimeError(f'{app} trial {trial}: {error}\n{log.read()}') from error
        finally:
            try:
                os.killpg(proc.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            proc.wait(timeout=10)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--trials', type=int, default=3)
    parser.add_argument('--sfm', type=Path, default=Path('/usr/bin/sfm'),
                        help='SFM executable to compare (default: /usr/bin/sfm)')
    parser.add_argument('--view', choices=['default', 'list'], default='default')
    args = parser.parse_args()
    if args.trials < 1:
        parser.error('--trials must be at least 1')
    if not args.sfm.is_file() or not os.access(args.sfm, os.X_OK):
        parser.error(f'Cannot execute {args.sfm}')
    benchmark(args.trials, args.sfm.resolve(), args.view)
