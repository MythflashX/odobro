#!/usr/bin/env python3
"""End-to-end proof that the isolation guarantee actually holds.

    scripts/verify-isolation.py

The Rust suite can assert that two workspaces get two different directories.
It cannot assert that the *engine* keeps their cookies apart, and that is the
only thing the product actually promises:

    HTTP cookies ignore ports, so localhost:9018 and localhost:9019 are one
    cookie domain, and every Odoo names its cookie `session_id`. Two tabs
    sharing a jar log each other out. Isolation is the only thing stopping it.

This drives real WebKitGTK webviews against a local server and checks whether
a cookie set in one is visible in another. It needs `gi` (PyGObject) and runs
headless under Xvfb:

    xvfb-run -a scripts/verify-isolation.py

Exit status is 0 only if the control leaks AND every isolated case does not.
The control matters: if cookies never arrive at all the isolated cases would
"pass" for entirely the wrong reason, so a silent probe failure must not read
as a guarantee.
"""
import http.server
import os
import sys
import tempfile
import threading

try:
    import gi

    gi.require_version("Gtk", "3.0")
    gi.require_version("WebKit2", "4.1")
    from gi.repository import GLib, WebKit2
except (ImportError, ValueError) as exc:  # pragma: no cover - environment guard
    sys.exit(f"needs PyGObject with Gtk 3.0 + WebKit2 4.1: {exc}")

COOKIE = "session_id=FIRST"
seen = {}


class Handler(http.server.BaseHTTPRequestHandler):
    """Stands in for Odoo: sets `session_id` on /set, reports it on /check."""

    def do_GET(self):
        seen[self.path] = self.headers.get("Cookie", "")
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        if self.path == "/set":
            self.send_header("Set-Cookie", f"{COOKIE}; Path=/")
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"ok")

    def log_message(self, *_):
        pass


httpd = http.server.HTTPServer(("127.0.0.1", 0), Handler)
PORT = httpd.server_port
threading.Thread(target=httpd.serve_forever, daemon=True).start()
ROOT = tempfile.mkdtemp(prefix="odobro-verify-")


def ephemeral():
    """What TabMode::Isolated asks for: wry maps incognito to this."""
    return WebKit2.WebContext.new_ephemeral()


def on_disk(name):
    """What a per-workspace profile asks for, exactly as wry builds it.

    Note the nesting: profiles live *inside* the chrome webview's own base
    data directory, which is how odobro lays the app-data root out.
    """
    path = os.path.join(ROOT, "profiles", name)
    os.makedirs(path, exist_ok=True)
    manager = WebKit2.WebsiteDataManager(
        base_data_directory=path, base_cache_directory=path
    )
    cookies = manager.get_cookie_manager()
    if cookies:
        cookies.set_persistent_storage(
            os.path.join(path, "cookies"), WebKit2.CookiePersistentStorage.TEXT
        )
    return WebKit2.WebContext.new_with_website_data_manager(manager)


def leaks(first, second):
    """True when a cookie set in `first` is sent by `second`."""
    seen.pop("/set", None)
    seen.pop("/check", None)
    view_a = WebKit2.WebView.new_with_context(first)
    view_b = WebKit2.WebView.new_with_context(second)
    loop = GLib.MainLoop()
    step = {"n": 0}

    def advance(_view, event):
        if event != WebKit2.LoadEvent.FINISHED:
            return
        if step["n"] == 0:
            step["n"] = 1
            view_b.load_uri(f"http://127.0.0.1:{PORT}/check")
        else:
            loop.quit()

    view_a.connect("load-changed", advance)
    view_b.connect("load-changed", advance)
    GLib.timeout_add_seconds(30, loop.quit)
    view_a.load_uri(f"http://127.0.0.1:{PORT}/set")
    loop.run()
    return COOKIE in seen.get("/check", "")


print(
    f"WebKitGTK {WebKit2.get_major_version()}.{WebKit2.get_minor_version()}"
    f".{WebKit2.get_micro_version()}\n"
)

shared = ephemeral()
control = leaks(shared, shared)
print(f"  control      one shared context  leaked={control}   (must be True)")
if not control:
    sys.exit(
        "\nFAIL: the control did not leak, so this probe cannot detect a leak "
        "at all.\nEvery result below would be a false pass. Fix the probe."
    )

cases = {
    "TabMode::Isolated   (two ephemeral contexts)": leaks(ephemeral(), ephemeral()),
    "per-workspace       (two profile dirs)": leaks(on_disk("ws-a"), on_disk("ws-b")),
}

failed = []
for label, leaked in cases.items():
    print(f"  {label}  leaked={leaked}")
    if leaked:
        failed.append(label)

print()
if failed:
    for label in failed:
        print(f"FAIL: {label} shares a cookie jar.")
    print("\nTwo Odoo instances in this mode WILL log each other out.")
    sys.exit(1)

print("PASS: every isolation mode keeps cookies apart.")
