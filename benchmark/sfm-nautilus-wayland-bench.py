"""Benchmark SFM and Nautilus on a private, headless labwc session."""
import argparse
import json
import math
import mmap
import os
from pathlib import Path
import runpy
import signal
import socket
import struct
import subprocess
import tempfile
import time
import zlib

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
                                     (b'zwlr_foreign_toplevel_manager_v1', 5),
                                     (b'zwlr_screencopy_manager_v1', 7), (b'wl_output', 8), (b'wl_shm', 9)]:
            name = globals_by_interface[interface]
            wire_string = struct.pack('=I', len(interface) + 1) + interface + bytes(4 - len(interface) % 4)
            self.request(2, 0, struct.pack('=I', name) + wire_string + struct.pack('=II', 1, object_id))
            if object_id == 5:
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

    def capture(self):
        # wlr-screencopy v1, central listing only, without pointer or scrollbar.
        frame = self.next_id
        self.next_id += 1
        self.send(7, 1, frame, 0, 8, 350, 220, 600, 400)
        while True:
            obj, opcode, data = self.receive()
            if obj != frame:
                continue
            if opcode == 0:  # buffer
                fmt, width, height, stride = struct.unpack('=4I', data)
                if self.pixels is None:
                    self.format = data
                    size = stride * height
                    pool = self.next_id
                    self.buffer = pool + 1
                    self.next_id += 2
                    with tempfile.TemporaryFile() as file:
                        file.truncate(size)
                        self.pixels = mmap.mmap(file.fileno(), size)
                        # wl_shm.create_pool passes its file descriptor out of band.
                        self.connection.sendmsg([struct.pack('=4I', 9, 16 << 16, pool, size)],
                            [(socket.SOL_SOCKET, socket.SCM_RIGHTS, struct.pack('i', file.fileno()))])
                    self.send(pool, 0, self.buffer, 0, width, height, stride, fmt)
                    self.send(pool, 1)
                elif data != self.format:
                    raise RuntimeError('Capture format changed')
                self.send(frame, 0, self.buffer)
            elif opcode == 2:  # ready
                hi, lo, ns = struct.unpack('=3I', data)
                self.send(frame, 1)
                return ((hi << 32) + lo) * 1000 + ns / 1e6, zlib.crc32(self.pixels)
            elif opcode == 3:
                raise RuntimeError('Listing capture failed')

    def motion(self, reverse_after):
        self.next_id = 10
        self.pixels = None
        try:
            time.sleep(.5)
            # Isolated inputs measure time to the first observed pixel change.
            latency = []
            for _ in range(5):
                _, before = self.capture()
                start = time.monotonic()
                self.step(1)
                while time.monotonic() - start < .5:
                    if self.capture()[1] != before:
                        latency.append((time.monotonic() - start) * 1000)
                        break
                time.sleep(.3)
            first, previous = self.capture()
            samples = [first]
            changes = [first]
            steps = 0
            while samples[-1] - first < 4000:
                self.step(1 if steps % (2 * reverse_after) < reverse_after else -1)
                steps += 1
                stamp, pixels = self.capture()
                if stamp <= samples[-1]:
                    raise RuntimeError('Invalid capture timestamp')
                samples.append(stamp)
                if pixels != previous:
                    changes.append(stamp)
                previous = pixels
            if len(changes) < 2:
                raise RuntimeError('No visible scrolling in captured region')
            intervals = [b - a for a, b in zip(changes, changes[1:])]
            tail = samples[-1] - changes[-1]
            if tail:
                intervals.append(tail)
            ordered = sorted(intervals)
            duration = samples[-1] - first
            return dict(wheel_steps=steps, capture_hz=round(steps * 1000 / duration, 2),
                        max_capture_gap_ms=round(max(b-a for a,b in zip(samples, samples[1:])), 2),
                        visible_fps=round((len(changes)-1) * 1000 / duration, 2),
                        p95_ms=round(ordered[math.ceil(.95 * len(ordered))-1], 2),
                        p99_ms=round(ordered[math.ceil(.99 * len(ordered))-1], 2),
                        over_33_3_pct=round(100 * sum(t > 33.3 for t in intervals) / len(intervals), 2),
                        stalls_over_50_ms=sum(t > 50 for t in intervals),
                        input_to_change_ms=[round(t, 2) for t in latency], missed_inputs=5-len(latency),
                        intervals_ms=[round(t, 2) for t in intervals])
        finally:
            if self.pixels is not None:
                self.pixels.close()

    def step(self, direction):
        self.send(6, 5, 0)  # axis_source: wheel
        self.request(6, 7, struct.pack('=IIii', self.timestamp(), 0, 15 * 256 * direction, direction))
        self.send(6, 4)

    def scroll(self, direction):
        for _ in range(4):
            self.step(direction)
            time.sleep(.03)

    @staticmethod
    def timestamp():
        return int(time.monotonic() * 1000) & 0xffffffff


def benchmark(trials, sfm, view, files, themes):
    record = shared['result_writer'](f'xwayland-{view}-{files}')
    with tempfile.TemporaryDirectory(prefix='sfm-nautilus-wayland-') as temporary:
        root = Path(temporary)
        home = root / 'home'
        home.mkdir()
        for number in range(files):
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
                    if themes:
                        for theme in themes:
                            run_app('sfm', trial, root, home, sockets[0], sfm_env, record,
                                    sfm, view, compositor.pid, files, theme)
                        continue
                    for app in apps:
                        run_app(app, trial, root, home, sockets[0],
                                sfm_env if app == 'sfm' else env, record, sfm, view, compositor.pid, files)
            finally:
                if compositor.poll() is None:
                    compositor.terminate()
                compositor.wait(timeout=10)


def run_app(app, trial, root, home, display, env, record, sfm, view, compositor_pid, files, theme=None):
    profile = root / f'{app}-{trial}-{theme}'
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
    if theme:
        settings = profile / 'config/com.stxlogic.sfm/settings.json'
        settings.parent.mkdir(parents=True, exist_ok=True)
        prefs = json.loads(settings.read_text()) if settings.exists() else {'sfm.view.layout': 'grid'}
        prefs.update({'sfm.view.theme': theme, 'sfm.import.electron': 'true'})
        settings.write_text(json.dumps(prefs))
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
            # Keep the pointer away from scroll limits in the 60-file grid.
            reverse_after = 4 if files <= 60 else 60
            wheel = wayland.scroll if files > 60 else lambda direction: wayland.step(direction)
            scroll = phase(proc.pid, wheel, display_pids)
            if not idle['processes'] or not scroll['processes']:
                raise RuntimeError(f'Could not sample {app} processes')
            record(files=files, theme=theme, reverse_after=reverse_after,
                   motion=wayland.motion(reverse_after), app=app, view=view, executable=command[0], display_processes=len(display_pids),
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
    parser.add_argument('--files', type=int, nargs='+', default=[999, 1000, 10000])
    parser.add_argument('--themes', nargs='+', choices=['obsidian', 'smoked-glass', 'slate'],
                        help='Run only SFM with each selected theme')
    args = parser.parse_args()
    if min(args.files) < 1:
        parser.error('file counts must be positive')
    if args.trials < 1:
        parser.error('--trials must be at least 1')
    if not args.sfm.is_file() or not os.access(args.sfm, os.X_OK):
        parser.error(f'Cannot execute {args.sfm}')
    for files in args.files:
        benchmark(args.trials, args.sfm.resolve(), args.view, files, args.themes)
