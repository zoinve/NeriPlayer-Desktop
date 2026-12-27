"""Ephemeral Linux sign-in window. No JS bridge, shared profile or disk cookies."""
import json
import sys
import gi
gi.require_version("Gtk", "3.0")
gi.require_version("WebKit2", "4.1")
from gi.repository import Gtk, WebKit2 as W, GLib, Gio
from urllib.parse import urlsplit

url, manual, cert = json.loads(input())
context = W.WebContext.new_ephemeral()
if cert:
    context.allow_tls_certificate_for_host(Gio.TlsCertificate.new_from_file(cert), "127.0.0.1")
view = W.WebView.new_with_context(context)
manager = context.get_cookie_manager()
win = Gtk.Window(title="NeriPlayer · " + urlsplit(url).hostname)
win.set_default_size(500, 640)
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
win.add(box)
box.pack_start(view, True, True, 0)
busy = False

def ask(op, uri=None, **data):
    print(json.dumps(dict(op=op, uri=uri or view.get_uri(), **data)), flush=True)
    return json.loads(input())

def policy(_, decision, kind):
    if kind == W.PolicyDecisionType.NAVIGATION_ACTION:
        uri = decision.get_navigation_action().get_request().get_uri()
        if ask("allow", uri):
            decision.use()
        else:
            decision.ignore()
        return True
    if kind == W.PolicyDecisionType.NEW_WINDOW_ACTION:
        decision.ignore()
        return True
    return False

def read(confirm=False):
    global busy
    if busy or not view.get_uri():
        return True
    busy = True
    uri = view.get_uri()
    sites = iter(ask("sites", uri))
    cookies = {}
    def more(obj=None, result=None):
        global busy
        if result:
            try:
                for cookie in obj.get_cookies_finish(result):
                    cookies.setdefault(cookie.get_name(), cookie.get_value())
            except GLib.Error:
                pass
        site = next(sites, None)
        if site:
            manager.get_cookies(site, None, more)
        else:
            busy = False
            if cookies and view.get_uri() == uri:
                ask("check", uri, cookies=cookies, manual=confirm, ua=view.get_settings().get_user_agent())
    more()
    return True

def close(*_):
    print('{"op":"cancel"}', flush=True)
    Gtk.main_quit()

if manual:
    done = Gtk.Button(label="已完成登录")
    done.connect("clicked", lambda _: read(True))
    box.pack_end(done, False, False, 0)
else:
    GLib.timeout_add(500, read)
view.connect("decide-policy", policy)
view.connect("notify::uri", lambda *_: win.set_title("NeriPlayer · " + (urlsplit(view.get_uri() or "").hostname or "")))
win.connect("destroy", close)
GLib.timeout_add_seconds(300, close)
win.show_all()
view.load_uri(url)
Gtk.main()
