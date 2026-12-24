#!/usr/bin/env python3
import argparse
import contextlib
import functools
import http.client
import io
import json
import os
import shutil
import signal
import struct
import subprocess
import sys
import tarfile
import threading
import time
import urllib.parse
import zipfile
from http.server import BaseHTTPRequestHandler, SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from xml.sax.saxutils import escape

RUN = Path("/run-dir")
CHECK = Path("/check")
KOREADER = Path("/koreader")
SERVER = "/server-bin"
PORT = 18411
OLD_PORT = 18412
WEB_PORT = 18413
SCREENS = {"screens_large": {"EMULATE_READER_W": "1236", "EMULATE_READER_H": "1648",
                             "EMULATE_READER_DPI": "300", "EMULATE_BB_TYPE": "BB8"}}
URL = f"http://127.0.0.1:{PORT}"
PASSWORD = "test password 1"
PHASE_SECONDS = 240
NEW_ROUTES = ("/api/device/files", "/api/device/sync", "/api/device/library", "/api/device/books/meta",
              "/api/device/look", "/api/device/screens", "/api/device/catalogue")
BOOKS = [
    ("Alice's Adventures in Wonderland", "Lewis Carroll", "Test Series", 2, ["Classic", "Fantasy"]),
    ("Moby Dick", "Herman Melville", None, None, ["Classic", "Sea"]),
    ("Pride and Prejudice", "Jane Austen", "Test Series", 1, ["Classic"]),
    ("Frankenstein", "Mary Shelley", None, None, ["Horror"]),
]
WORDS = ("river lantern quiet harbor meadow copper orchard window sparrow winter ledger compass "
         "thunder velvet marble cedar island pepper journey candle").split()


def paragraph(seed):
    words = [WORDS[(seed * 7 + i * 3 + i * i) % len(WORDS)] for i in range(70)]
    return f"Paragraph {seed} begins here. " + " ".join(words).capitalize() + "."


ODD = [
    """
    <h1 id="start">Odd
      markup</h1>
    <p>
      <i>Leading italics</i> and <b>bold</b>, then a
      broken   line with    spaces.<!-- a note --> After the note.
    </p>
    <div>Loose words before
      <p>an inner paragraph</p>
      loose words between
      <p>another inner paragraph</p>
      loose words at the end
    </div>
    <p><span>One</span> <span>two</span><br/>
      three<br/><br/>four</p>
    <pre>  kept   spaces
\tand a tab
  in three lines</pre>
    <ul>
      <li>first point</li>
      <li><p>second point</p> with a tail</li>
    </ul>
    <table><tr><td>left cell</td> <td>right cell</td></tr></table>
    <blockquote>quoted &amp; escaped &lt;words&gt; &#160; hard&#160;space so&#173;ft hyphen \U0001f600 after it</blockquote>
    <p><![CDATA[Raw words]]> and more</p>
    <p></p><p> </p>
    <section><h2>Inner heading</h2><figure><img src="none.png" alt=""/>
      <figcaption>caption words</figcaption></figure></section>
    <p>last <a href="#start">linked words</a>, <em> spaced </em> <ruby>\u6f22<rt>kan</rt></ruby> end</p>
    """,
    "<p>" + " ".join(f"word{number}" for number in range(4000)) + "</p>",
    """
    <p><span style="display: block">block span</span> after the span</p>
    <div style="display: inline">inline division</div> bare text <b>in the body</b>
    <span>before <p>paragraph in a span</p> tail of the span</span>
    <p>shown <span style="display: none">hidden words</span> shown again</p>
    <div> <span>first in a division</span> <p>then a paragraph</p> <span>and a span</span> </div>
    """,
]


def epub(title, author, series=None, index=None, tags=(), chapters=6, markup=lambda number, body: body):
    identifier = "urn:check:" + "".join(c for c in title.lower() if c.isalnum())
    meta = [
        f'<dc:identifier id="id">{escape(identifier)}</dc:identifier>',
        f"<dc:title>{escape(title)}</dc:title>",
        f"<dc:creator>{escape(author)}</dc:creator>",
        "<dc:language>en</dc:language>",
        '<meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>',
    ]
    meta += [f"<dc:subject>{escape(tag)}</dc:subject>" for tag in tags]
    if series:
        meta.append(f'<meta name="calibre:series" content="{escape(series)}"/>')
        meta.append(f'<meta name="calibre:series_index" content="{index}"/>')
    items = ['<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>']
    spine = []
    links = []
    pages = {}
    for number in range(1, chapters + 1):
        items.append(f'<item id="c{number}" href="c{number}.xhtml" media-type="application/xhtml+xml"/>')
        spine.append(f'<itemref idref="c{number}"/>')
        links.append(f'<li><a href="c{number}.xhtml">Chapter {number}</a></li>')
        body = "".join(f"<p>{paragraph(number * 100 + i)}</p>" for i in range(14))
        pages[f"OEBPS/c{number}.xhtml"] = (
            '<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml">'
            f"<head><title>Chapter {number}</title></head><body>{markup(number, f'<h1>Chapter {number}</h1>{body}')}</body></html>"
        )
    pages["OEBPS/nav.xhtml"] = (
        '<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" '
        'xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head>'
        f'<body><nav epub:type="toc"><ol>{"".join(links)}</ol></nav></body></html>'
    )
    pages["OEBPS/content.opf"] = (
        '<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" '
        'unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">'
        f'{"".join(meta)}</metadata><manifest>{"".join(items)}</manifest><spine>{"".join(spine)}</spine></package>'
    )
    pages["META-INF/container.xml"] = (
        '<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">'
        '<rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>'
        "</rootfiles></container>"
    )
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as archive:
        archive.writestr("mimetype", "application/epub+zip")
        for name, text in pages.items():
            archive.writestr(name, text, compress_type=zipfile.ZIP_DEFLATED)
    return out.getvalue()


def stardict(stem, bookname, entries):
    data, index = io.BytesIO(), io.BytesIO()
    for word in sorted(entries, key=lambda w: (w.lower(), w)):
        text = entries[word].encode()
        index.write(word.encode() + b"\0" + struct.pack(">II", data.tell(), len(text)))
        data.write(text)
    ifo = ["StarDict's dict ifo file", "version=2.4.2", f"bookname={bookname}", f"wordcount={len(entries)}",
           f"idxfilesize={len(index.getvalue())}", "sametypesequence=m"]
    return {
        f"{stem}/{stem}.ifo": ("\n".join(ifo) + "\n").encode(),
        f"{stem}/{stem}.idx": index.getvalue(),
        f"{stem}/{stem}.dict": data.getvalue(),
    }


def tarball(files, links=()):
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode="w:gz") as archive:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            archive.addfile(info, io.BytesIO(data))
        for name, kind, target in links:
            info = tarfile.TarInfo(name)
            info.type = kind
            info.linkname = target
            archive.addfile(info)
    return out.getvalue()


def dictionaries(web, heavy):
    web.mkdir(exist_ok=True)

    def plain(stem, bookname):
        return stardict(stem, bookname, {"river": f"{stem} river", "quiet": f"{stem} quiet"})

    swedish = io.BytesIO()
    with zipfile.ZipFile(swedish, "w") as archive:
        for name, data in plain("twin-sv", "Twin Lexicon").items():
            archive.writestr(name, data, compress_type=zipfile.ZIP_DEFLATED)
    made = {
        "alpha.tar.gz": tarball(plain("alpha", "Alpha Dictionary")),
        "en-sv.tar.gz": tarball(plain("twin-en", "Twin Lexicon")),
        "sv-en.zip": swedish.getvalue(),
        "gamma.tar.gz": tarball(plain("gamma", "Gamma Dictionary")),
        "delta.tar.gz": tarball(plain("delta", "Delta Dictionary")),
        "broken.tar.gz": tarball(plain("broken", "Broken Dictionary"))[:120],
        "up.tar.gz": tarball({**plain("up", "Upward Dictionary"), "../escaped.txt": b"x"}),
        "root.tar.gz": tarball({**plain("root", "Rooted Dictionary"), "/tmp/escaped.txt": b"x"}),
        "symlink.tar.gz": tarball(plain("symlink", "Linked Dictionary"), [("symlink/out", tarfile.SYMTYPE, "/tmp")]),
        "hardlink.tar.gz": tarball(plain("hardlink", "Hardlinked Dictionary"),
                                   [("hardlink/again", tarfile.LNKTYPE, "hardlink/hardlink.dict")]),
        "empty.tar.gz": tarball({"empty/readme.txt": b"nothing here"}),
        "page.tar.gz": b"<html><body>Not found</body></html>",
    }
    script = b'io.open("/run-dir/script-ran", "w"):close()\nreturn function(text) return text end\n'
    made["script.tar.gz"] = tarball({
        **plain("lex", "Scripted Dictionary"),
        "lex/lex.lua": script,
        "lex/other.LUA": script,
        "lex/trail.lua.": script,
    })
    made["noise.tar.gz"] = b"x" * 100000
    if heavy:
        made["huge.tar.gz"] = tarball({**plain("huge", "Huge Dictionary"), "huge/huge.pad": bytes(30 << 20)})
        made["many.tar.gz"] = tarball({**plain("many", "Crowded Dictionary"),
                                       **{f"many/{number:05d}": b"" for number in range(20001)}})
    for name, data in made.items():
        (web / name).write_bytes(data)


def installed_dictionaries(root):
    for folder, stem, bookname, extra in (
        ("local1", "local1", "Local One", b""),
        ("local2", "local2", "Local Two", b"lang=en-de\n"),
        ("Gamma Dictionary", "gamma", "Gamma Dictionary", b""),
    ):
        (root / folder).mkdir(parents=True)
        for name, data in stardict(stem, bookname, {"river": f"{stem} river", "quiet": f"{stem} quiet"}).items():
            (root / folder / Path(name).name).write_bytes(data + extra if name.endswith(".ifo") else data)


class Web(SimpleHTTPRequestHandler):
    def note(self):
        ours = any(self.headers.get(name) for name in ("authorization", "x-shelfmark"))
        with open(RUN / "web.log", "a") as log:
            log.write(f"{self.command} {self.path} {'token' if ours else 'plain'}\n")

    def served(self, prefix):
        if not self.path.startswith(prefix):
            return None
        name = self.path[len(prefix):]
        return next((file for file in Path(self.directory).iterdir() if file.name == name), None)

    def unsized(self, body):
        file = self.served("/unsized/")
        if not file:
            return False
        data = file.read_bytes()
        self.send_response(200)
        self.send_header("Connection", "close")
        self.end_headers()
        if body:
            self.wfile.write(data)
        self.close_connection = True
        return True

    def moved(self):
        file = self.served("/moved/")
        if not file:
            return False
        self.send_response(302)
        self.send_header("Location", "/" + file.name)
        self.send_header("Content-Length", "0")
        self.end_headers()
        return True

    def do_GET(self):
        self.note()
        if not self.moved() and not self.unsized(True):
            super().do_GET()

    def do_HEAD(self):
        self.note()
        if not self.moved() and not self.unsized(False):
            super().do_HEAD()

    def log_message(self, *args):
        pass


def send(method, path, body=None, cookie=None):
    headers = {"x-shelfmark": "1", "content-type": "application/json"}
    if cookie:
        headers["cookie"] = cookie
    connection = http.client.HTTPConnection("127.0.0.1", PORT, timeout=60)
    try:
        connection.request(method, path, body=body, headers=headers)
        reply = connection.getresponse()
        return reply.status, reply.headers, reply.read()
    finally:
        connection.close()


def call(method, path, body=None, cookie=None):
    if body is not None and not isinstance(body, bytes):
        body = json.dumps(body).encode()
    status, headers, data = send(method, path, body, cookie)
    if status >= 300:
        raise SystemExit(f"{method} {path}: {status} {data.decode(errors='replace')}")
    return headers, json.loads(data) if data else None


def add_books(cookie, files):
    tokens = [call("POST", "/api/uploads?name=" + urllib.parse.quote(name), data, cookie)[1]["token"]
              for name, data in files]
    _, added = call("POST", "/api/rpc/add_books", {"paths": tokens}, cookie)
    return [book["bookId"] for book in added]


@contextlib.contextmanager
def server(state):
    for name in ("server/library", "server/data", "static"):
        (RUN / name).mkdir(parents=True, exist_ok=True)
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(RUN),
        "SHELFMARK_LIBRARY": str(RUN / "server/library"),
        "SHELFMARK_DATA_DIR": str(RUN / "server/data"),
        "SHELFMARK_BIND": f"127.0.0.1:{PORT}",
        "SHELFMARK_STATIC_DIR": str(RUN / "static"),
        "SHELFMARK_PASSWORD": PASSWORD,
        "SHELFMARK_INSECURE_COOKIE": "1",
    }
    with open(RUN / "server.log", "ab") as out, open(RUN / "server.err", "ab") as err:
        process = subprocess.Popen([SERVER], env=env, stdout=out, stderr=err)
        try:
            deadline = time.monotonic() + 30
            while True:
                if process.poll() is not None or time.monotonic() > deadline:
                    raise SystemExit("the server did not start:\n" + (RUN / "server.err").read_text(errors="replace"))
                try:
                    send("GET", "/api/session")
                    break
                except OSError:
                    time.sleep(0.05)
            yield
        finally:
            state["server_alive"] = process.poll() is None
            process.terminate()
            try:
                process.wait(10)
            except subprocess.TimeoutExpired:
                process.kill()


class OlderServer(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def answer(self):
        path = self.path.split("?")[0]
        if any(path == route or path.startswith(route + "/") for route in NEW_ROUTES):
            self.close_connection = True
            self.reply(404, {"Connection": "close"}, b"")
            return
        length = int(self.headers.get("content-length") or 0)
        body = self.rfile.read(length) if length else None
        headers = {k: v for k, v in self.headers.items() if k.lower() not in ("host", "connection", "content-length")}
        upstream = http.client.HTTPConnection("127.0.0.1", PORT, timeout=60)
        try:
            upstream.request(self.command, self.path, body=body, headers=headers)
            reply = upstream.getresponse()
            data = reply.read()
        finally:
            upstream.close()
        kept = {k: v for k, v in reply.headers.items() if k.lower() in ("content-type", "cache-control")}
        self.reply(reply.status, kept, data)

    def reply(self, status, headers, data):
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = answer

    def log_message(self, *args):
        pass


class Quiet(ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, request, client_address):
        pass


def seed(_args):
    state = {}
    with server(state):
        headers, _ = call("POST", "/api/login", {"name": "admin", "password": PASSWORD})
        cookie = "; ".join(c.split(";")[0] for c in headers.get_all("set-cookie"))
        (RUN / "source").mkdir(exist_ok=True)
        for number, (title, author, series, index, tags) in enumerate(BOOKS, 1):
            data = epub(title, author, series, index, tags)
            (RUN / "source" / f"{number}.epub").write_bytes(data)
            book = add_books(cookie, [(f"{number}.epub", data)])[0]
            _, stored = call("POST", "/api/rpc/get_book", {"id": book}, cookie)
            if book != number or stored.get("series") != series or sorted(stored.get("tags", [])) != sorted(tags):
                raise SystemExit(f"book {number} was not imported as generated: {stored}")
        _, device = call("POST", "/api/account/devices", {"name": "Test reader", "kind": "koreader"}, cookie)
        if device["id"] != 1:
            raise SystemExit(f"expected device 1, got {device['id']}")
    (RUN / "env.json").write_text(json.dumps({"cookie": cookie, "token": device["token"]}))


def add(args):
    env = json.loads((RUN / "env.json").read_text())
    files = [
        (f"{args.prefix}-{number}.epub",
         epub(f"{args.prefix} {number:03d}", f"{args.prefix} Author {number:03d}", chapters=1))
        for number in range(1, args.count + 1)
    ]
    print(json.dumps(add_books(env["cookie"], files)))


def odd(_args):
    env = json.loads((RUN / "env.json").read_text())
    data = epub("Odd Markup", "Nobody", chapters=len(ODD), markup=lambda number, _: ODD[number - 1])
    print(json.dumps(add_books(env["cookie"], [("odd.epub", data)])))


def pdf(_args):
    env = json.loads((RUN / "env.json").read_text())
    text = b"BT /F1 24 Tf 60 700 Td (Words in a document) Tj ET"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
        b"<< /Length %d >>\nstream\n%s\nendstream" % (len(text), text),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    data, offsets = b"%PDF-1.4\n", []
    for number, body in enumerate(objects, 1):
        offsets.append(len(data))
        data += b"%d 0 obj\n%s\nendobj\n" % (number, body)
    start = len(data)
    data += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    data += b"".join(b"%010d 00000 n \n" % offset for offset in offsets)
    data += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, start)
    print(json.dumps(add_books(env["cookie"], [("document.pdf", data)])))


def wrap(args):
    title, author, series, index, tags = BOOKS[args.book - 1]
    data = epub(title, author, series, index, tags, markup=lambda _, body: f"<div><div>{body}</div></div>")
    Path(args.path).write_bytes(data)


def rpc(args):
    env = json.loads((RUN / "env.json").read_text())
    method, _, path = args.op.partition(" ")
    if not path:
        method, path = "POST", f"/api/rpc/{args.op}"
    body = args.body if args.body is not None else (None if method == "GET" else "{}")
    status, _, data = send(method, path, body.encode() if body is not None else None, env["cookie"])
    print(status, data.decode(errors="replace"))


def lua_string(value):
    return json.dumps(value)


def prepare(plugin, scenario):
    dictionaries(RUN / "web", scenario.startswith("dictionaries"))
    ko = RUN / "ko"
    if scenario.startswith(("dictionaries", "update")):
        installed_dictionaries(ko / "data/dict")
    plugins = ko / "plugins"
    shutil.copytree(plugin, plugins / "shelfmark.koplugin", copy_function=shutil.copyfile)
    shutil.copytree(CHECK / "driver.koplugin", plugins / "driver.koplugin", copy_function=shutil.copyfile)
    env = json.loads((RUN / "env.json").read_text())
    (plugins / "shelfmark.koplugin/config.lua").write_text(
        f"return {{ server = {lua_string(URL)}, token = {lua_string(env['token'])} }}\n"
    )
    home = str(RUN / "books")
    (ko / "settings").mkdir(parents=True, exist_ok=True)
    (ko / "settings.reader.lua").write_text(
        f'return {{ ["home_dir"] = {lua_string(home)}, ["lastdir"] = {lua_string(home)}, '
        '["quickstart_shown_version"] = 999999999999, ["language"] = "en", ["start_with"] = "filemanager", ["color_rendering"] = false, '
        f'["extra_plugin_paths"] = {{ {lua_string(str(plugins) + "/")} }} }}\n'
    )
    (ko / "settings/shelfmark.lua").write_text('return { ["auto"] = false }\n')
    for name in ("books", "shots"):
        (RUN / name).mkdir(exist_ok=True)


def koreader(scenario, phase):
    env = dict(
        os.environ,
        HOME=str(RUN),
        KO_HOME=str(RUN / "ko"),
        KO_MULTIUSER="1",
        LC_ALL="C.UTF-8",
        EMULATE_READER_W="600",
        EMULATE_READER_H="800",
        SDL_AUDIODRIVER="dummy",
        XDG_RUNTIME_DIR="/tmp",
        DRIVER_DIR=str(RUN),
        DRIVER_PHASE=str(phase),
        DRIVER_OUT=str(RUN / f"out-{phase}.txt"),
        DRIVER_SHOTS=str(RUN / "shots"),
        DRIVER_LIB=str(CHECK / "scenarios/lib.lua"),
        DRIVER_SCENARIO=str(CHECK / f"scenarios/{scenario}.lua"),
    )
    env.update(SCREENS.get(scenario, {}))
    width, height = int(env["EMULATE_READER_W"]) + 100, int(env["EMULATE_READER_H"]) + 100
    command = ["xvfb-run", "-a", "-s", f"-screen 0 {width}x{height}x24", "./reader.lua"]
    with open(RUN / f"ko-{phase}.log", "wb") as log:
        process = subprocess.Popen(
            command, cwd=KOREADER, env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True
        )
        try:
            return process.wait(PHASE_SECONDS)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
            return 124


def run(args):
    prepare(Path(args.plugin), args.scenario)
    codes = []
    state = {}
    proxy = Quiet(("127.0.0.1", OLD_PORT), OlderServer)
    web = Quiet(("127.0.0.1", WEB_PORT), functools.partial(Web, directory=str(RUN / "web")))
    for listener in (proxy, web):
        threading.Thread(target=listener.serve_forever, daemon=True).start()
    try:
        with server(state):
            phase, count = 1, 1
            while phase <= count:
                codes.append(koreader(args.scenario, phase))
                out = RUN / f"out-{phase}.txt"
                lines = out.read_text(errors="replace").splitlines() if out.exists() else []
                for line in lines:
                    if line.startswith("PHASES "):
                        count = int(line.split()[1])
                if codes[-1] != 0 or f"DONE {phase}" not in lines or any(x.startswith(("FAIL", "ERROR")) for x in lines):
                    break
                phase += 1
    finally:
        proxy.shutdown()
        web.shutdown()
        state["codes"] = codes
        (RUN / "result.json").write_text(json.dumps(state))


def main():
    parser = argparse.ArgumentParser()
    commands = parser.add_subparsers(required=True)
    commands.add_parser("seed").set_defaults(do=seed)
    sub = commands.add_parser("run")
    sub.add_argument("scenario")
    sub.add_argument("--plugin", default="/plugin")
    sub.set_defaults(do=run)
    sub = commands.add_parser("add")
    sub.add_argument("count", type=int)
    sub.add_argument("prefix")
    sub.set_defaults(do=add)
    commands.add_parser("odd").set_defaults(do=odd)
    commands.add_parser("pdf").set_defaults(do=pdf)
    sub = commands.add_parser("wrap")
    sub.add_argument("book", type=int)
    sub.add_argument("path")
    sub.set_defaults(do=wrap)
    sub = commands.add_parser("rpc")
    sub.add_argument("op")
    sub.add_argument("body", nargs="?")
    sub.set_defaults(do=rpc)
    args = parser.parse_args()
    args.do(args)


if __name__ == "__main__":
    sys.exit(main())
