"""Run via test-packaged-desktop.sh in an isolated X11 session."""

import base64
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import json
import secrets
import socket
import subprocess as sp
import sys
import threading
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib


def run(*args):
    return sp.check_output(args, text=True, timeout=12).strip()


def key(*args):
    run("xdotool", "key", *args)
    time.sleep(.4)


def click(x, y):
    run("xdotool", "mousemove", "--window", window, str(x), str(y), "click", "1")
    time.sleep(.6)


def accessible_names(node):
    yield node.get_name()
    for i in range(node.get_child_count()):
        yield from accessible_names(node.get_child_at_index(i))


def sandbox():
    # Walk only the tested process tree. WebKit may have an intermediate bwrap.
    def descendants(pid):
        for task in Path(f"/proc/{pid}/task").glob("*/children"):
            for child in task.read_text().split():
                yield Path(f"/proc/{child}")
                yield from descendants(child)

    processes = [p for p in descendants(app.pid) if (p / "comm").read_text().startswith("WebKitWeb")]
    assert processes, "No WebKit content process"
    for process in processes:
        status = dict(line.split(":", 1) for line in (process / "status").read_text().splitlines())
        assert int(status["Seccomp"]) == 2 and int(status["NoNewPrivs"]) == 1
        assert len(status["NSpid"].split()) > len(Path("/proc/self/status").read_text().split("NSpid:")[1].splitlines()[0].split())
    print("PASS WebKit sandbox")


def browser_fixture():
    apps = Path("data/applications")
    apps.mkdir(parents=True, exist_ok=True)
    capture = Path.cwd() / "capture"
    capture.write_text('#!/bin/sh\nprintf "%s" "$1" > "$HOME/handoff"\n')
    capture.chmod(0o700)
    (apps / "fixture.desktop").write_text(
        f"[Desktop Entry]\nType=Application\nName=Fixture\nExec={capture} %u\nMimeType=x-scheme-handler/https;\n"
    )
    run("update-desktop-database", str(apps))
    Path("config/mimeapps.list").write_text("[Default Applications]\nx-scheme-handler/https=fixture.desktop\n")


def homepage():
    click(228, 16)
    click(248, 68)
    assert Gio.AppInfo.get_default_for_uri_scheme("https").get_id() == "fixture.desktop"
    click(600, 423)
    assert Path("home/handoff").read_text() == "https://github.com/stxlogic/sfm"
    key("Escape")
    print("PASS About desktop handoff")


def credentials(prompt):
    token = secrets.token_hex(12)
    auth = threading.Event()
    expected = "Basic " + base64.b64encode(("fixture:" + token).encode()).decode()

    class Share(BaseHTTPRequestHandler):
        def respond(self):
            if self.headers.get("Authorization") != expected:
                self.send_response(401)
                self.send_header("WWW-Authenticate", 'Basic realm="sfm-test"')
                self.end_headers()
                return
            auth.set()
            data = b""
            if self.command == "PROPFIND":
                data = (b'<?xml version="1.0"?><D:multistatus xmlns:D="DAV:"><D:response>'
                        b'<D:href>/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/>'
                        b'</D:resourcetype><D:displayname>Share</D:displayname></D:prop>'
                        b'<D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response></D:multistatus>')
            self.send_response(207 if data else 200)
            self.send_header("DAV", "1,2")
            self.send_header("Allow", "OPTIONS, PROPFIND")
            self.send_header("Content-Type", "application/xml")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        do_OPTIONS = do_PROPFIND = respond

    with ThreadingHTTPServer(("127.0.0.1", 0), Share) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        endpoint = f"127.0.0.1:{server.server_port}/"
        click(30, 16)
        click(80, 266)
        run("xdotool", "type", "dav://" + endpoint)
        key("Tab")
        run("xdotool", "type", "fixture")
        key("Tab")
        if prompt:
            key("Return")
            for _ in range(50):
                windows = run("xdotool", "search", "--onlyvisible", "--pid", str(app.pid)).splitlines()
                dialogs = [item for item in windows if item != window]
                if dialogs:
                    break
                time.sleep(.1)
            assert len(dialogs) == 1, windows
            run("xdotool", "windowfocus", dialogs[0])
        run("xdotool", "type", token)
        key("Return")
        assert auth.wait(15), "No authenticated WebDAV request"
        time.sleep(2)
        run("gio", "mount", "-u", "dav://fixture@" + endpoint)
        server.shutdown()
    settings = Path("config/com.stxlogic.sfm/settings.json").read_text()
    assert "dav://fixture@" + endpoint in settings
    for folder in ["config", "data", "state", "home", "cache"]:
        for path in Path(folder).rglob("*"):
            if path.is_file():
                assert token.encode() not in path.read_bytes(), path
    assert token.encode() not in Path("app.log").read_bytes()
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    items = bus.call_sync("org.freedesktop.secrets", "/org/freedesktop/secrets",
                          "org.freedesktop.Secret.Service", "SearchItems",
                          GLib.Variant("(a{ss})", ({},)), None, Gio.DBusCallFlags.NONE, 5000, None)
    assert not any(items.unpack()), "Unexpected stored credential in isolated keyring"
    print("PASS WebDAV authentication and password-free profile", "GTK" if prompt else "supplied")


def stalled_reconnect(listener, settings):
    # Accept TCP but never send the SSH banner. Navigation must finish while
    # the silent mount is still pending, before the eight-second deadline.
    def wait_for_folder(folder):
        for _ in range(80):
            session = json.loads(settings.read_text()).get("sfm.session.v1", {})
            if isinstance(session, str):
                session = json.loads(session)
            if session.get("tabs") and session["tabs"][0]["path"] == str(folder):
                return
            time.sleep(.05)
        raise AssertionError(f"Folder did not load: {folder}")

    connection, _ = listener.accept()
    with connection:
        started = time.monotonic()
        wait_for_folder(Path.home())
        target = Path.home() / "Navigation"
        key("ctrl+l")
        key("ctrl+a")
        run("xdotool", "type", str(target))
        key("Return")
        wait_for_folder(target)
        assert time.monotonic() - started < 7
        connection.settimeout(.2)
        try:
            while connection.recv(1024):
                pass
            raise AssertionError("SFTP disconnected before navigation finished")
        except socket.timeout:
            pass
    print("PASS Home and local navigation during pending SFTP automount")


def speech():
    folder = Path("src/TestFolder")
    folder.mkdir(parents=True)
    for i in range(1500):
        (folder / str(i)).write_bytes(b"abc" * 500)
    key("ctrl+l")
    key("ctrl+a")
    run("xdotool", "type", str(folder.parent.resolve()))
    key("Return")
    for shortcut in ["ctrl+a", "ctrl+c", "ctrl+v"]:
        time.sleep(1)
        key(shortcut)
    time.sleep(4)
    assert len(list(Path("src").rglob("*"))) == 3002
    for y in [44, 68]:
        click(228, 16)
        click(248, y)
        time.sleep(1)
        key("Escape")
    # Flush the final speech records before reading the Orca debug log.
    orca.terminate()
    orca.wait(timeout=10)
    spoken = [line.split("SPEECH OUTPUT: ", 1)[1].split(" {")[0]
              for line in Path("speech.log").read_text().splitlines() if "SPEECH OUTPUT: " in line]
    print("Orca", spoken[-24:])
    for phrase in ["Keyboard Shortcuts", "About", "percent", "selected", "Copied “TestFolder”"]:
        assert any(phrase in line for line in spoken), phrase


if __name__ == "__main__":
    mode = sys.argv[1]
    assert Path.home() == Path.cwd() / "home" and __debug__
    run("gsettings", "set", "org.gnome.desktop.interface", "toolkit-accessibility", "true")
    if mode in ("security", "prompt"):
        browser_fixture()
        sp.run(["gnome-keyring-daemon", "--unlock", "--components=secrets"],
               input=secrets.token_hex(16).encode(), check=True)
    if mode == "speech":
        orca = sp.Popen(["orca", "--debug", "--debug-file", str(Path.cwd() / "speech.log")])
        time.sleep(15)
    if mode == "automount":
        listener = socket.socket()
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        listener.settimeout(10)
        address = f"sftp://127.0.0.1:{listener.getsockname()[1]}/"
        settings = Path("config/com.stxlogic.sfm/settings.json")
        settings.parent.mkdir(parents=True, exist_ok=True)
        settings.write_text(json.dumps({"sfm.network.profiles": {address: True}}))
        (Path.home() / "Navigation").mkdir()
    with open("app.log", "wb") as log:
        launcher = "squashfs-root/AppRun" if mode == "appimage" else "usr/bin/sfm"
        app = sp.Popen([launcher], stdout=log, stderr=log)
    try:
        window = run("xdotool", "search", "--sync", "--onlyvisible", "--pid", str(app.pid),
                     "--name", ".+").splitlines()[0]
        run("xdotool", "windowfocus", window)
        if mode == "automount":
            with listener:
                stalled_reconnect(listener, settings)
        else:
            time.sleep(5)
        sandbox()
        if mode == "appimage":
            maps = Path(f"/proc/{app.pid}/maps").read_text()
            for module in ("libgvfsdbus.so", "libgioremote-volume-monitor.so"):
                assert f"/squashfs-root/usr/lib/gio/modules/{module}" in maps, module
            for library in ("libwebkit2gtk-4.1", "libjavascriptcoregtk-4.1"):
                paths = [line for line in maps.splitlines() if f"/{library}.so" in line]
                assert paths and all("/squashfs-root/" not in line for line in paths), library
            print("PASS AppImage system WebKit and bundled GVFS modules")
        elif mode == "policy":
            results = [name for name in accessible_names(Atspi.get_desktop(0)) if name.startswith("SFM ")]
            assert "SFM PASS app-info window-permission frame popup navigation" in results, results
            print(results)
        elif mode == "speech":
            speech()
        elif mode in ("security", "prompt"):
            homepage()
            credentials(mode == "prompt")
        elif mode != "automount":
            raise ValueError(mode)
    finally:
        app.terminate()
        app.wait(timeout=10)
        if mode == "speech" and orca.poll() is None:
            orca.terminate()
            orca.wait(timeout=10)
