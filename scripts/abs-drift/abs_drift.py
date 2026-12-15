#!/usr/bin/env python3
import argparse
import contextlib
import http.client
import json
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time
import traceback
import urllib.parse
from dataclasses import dataclass, field
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
IMAGE = "ghcr.io/advplyr/audiobookshelf:latest"
PASSWORD = "correct horse battery"
SECONDS = 60
CHAPTERS = [("One", 0, 20), ("Two", 20, 40), ("Three", 40, 60)]
TAGS = {
    "title": "Test Book",
    "artist": "Test Author",
    "album": "Test Book",
    "composer": "Test Narrator",
    "genre": "Fiction",
    "date": "2020",
    "description": "A tiny generated audiobook.",
    "grouping": "Test Series",
}
FREEFORM = {
    "SERIES-PART": "1",
    "SUBTITLE": "A Subtitle",
    "PUBLISHER": "Test Press",
    "LANGUAGE": "English",
    "ASIN": "B002V1A0WE",
    "ISBN": "9780441013593",
}
HEADERS = ["content-type", "accept-ranges", "content-range"]
KINDS = ["missing", "type", "null", "status", "header", "body"]
USER_AGENT = "Prologue/4.2 iOS"
DEVICE = {"deviceId": "abs-drift", "clientName": "Prologue", "clientVersion": "4.2", "manufacturer": "Apple", "model": "iPhone"}


class Failure(Exception):
    pass


@dataclass
class Reply:
    status: int
    headers: dict
    body: bytes

    @property
    def json(self):
        if "json" not in self.headers.get("content-type", ""):
            return None
        try:
            return json.loads(self.body)
        except ValueError:
            return None


class Client:
    def __init__(self, base):
        parts = urllib.parse.urlsplit(base)
        self.host, self.port = parts.hostname, parts.port

    def call(self, method, path, body=None, headers=None, token=None):
        headers = dict(headers or {})
        headers.setdefault("User-Agent", USER_AGENT)
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            headers["Content-Type"] = "application/json"
        if token:
            headers["Authorization"] = f"Bearer {token}"
        conn = http.client.HTTPConnection(self.host, self.port, timeout=30)
        try:
            conn.request(method, path, body=data, headers=headers)
            response = conn.getresponse()
            return Reply(response.status, {k.lower(): v for k, v in response.getheaders()}, response.read())
        finally:
            conn.close()


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def wait_for(what, ready, seconds=90):
    end = time.time() + seconds
    while time.time() < end:
        with contextlib.suppress(OSError, http.client.HTTPException, KeyError, IndexError, TypeError):
            if ready():
                return
        time.sleep(0.5)
    raise Failure(f"timed out waiting for {what}")


def run(command, **kw):
    done = subprocess.run(command, capture_output=True, text=True, **kw)
    if done.returncode:
        raise Failure(f"{' '.join(command[:3])} failed: {(done.stderr or done.stdout).strip()}")
    return done.stdout.strip()


def box(kind, payload):
    return struct.pack(">I4s", 8 + len(payload), kind) + payload


def freeform_atom(name, value):
    mean = box(b"mean", b"\0\0\0\0com.apple.iTunes")
    key = box(b"name", b"\0\0\0\0" + name.encode())
    data = box(b"data", struct.pack(">II", 1, 0) + value.encode())
    return box(b"----", mean + key + data)


def children(data, start, end):
    while start + 8 <= end:
        size, kind = struct.unpack_from(">I4s", data, start)
        yield kind, start, size
        start += size


def add_freeform(data):
    atoms = b"".join(freeform_atom(name, value) for name, value in FREEFORM.items())
    tops = list(children(data, 0, len(data)))
    kind, moov, size = tops[-1]
    if kind != b"moov":
        raise Failure("the generated audiobook has its moov box before its audio")
    grown, end = [moov], moov + size
    start = moov + 8
    for name, header in ((b"udta", 8), (b"meta", 12), (b"ilst", 8)):
        found = next(((at, length) for kind, at, length in children(data, start, end) if kind == name), None)
        if not found:
            raise Failure(f"the generated audiobook has no {name.decode()} box")
        grown.append(found[0])
        start, end = found[0] + header, found[0] + found[1]
    out = bytearray(data[:end] + atoms + data[end:])
    for at in grown:
        struct.pack_into(">I", out, at, struct.unpack_from(">I", out, at)[0] + len(atoms))
    return bytes(out)


def make_book(folder, scratch):
    folder.mkdir(parents=True)
    meta = [";FFMETADATA1"] + [f"{k}={v}" for k, v in TAGS.items()]
    for title, start, end in CHAPTERS:
        meta += ["[CHAPTER]", "TIMEBASE=1/1000", f"START={start * 1000}", f"END={end * 1000}", f"title={title}"]
    sheet = scratch / "meta.txt"
    sheet.write_text("\n".join(meta) + "\n")
    cover = scratch / "cover.jpg"
    run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x336699:s=64x64", "-frames:v", "1", str(cover)])
    path = folder / "Test Book.m4b"
    run([
        "ffmpeg", "-v", "error", "-y",
        "-f", "lavfi", "-i", "anullsrc=r=22050:cl=mono",
        "-i", str(cover), "-i", str(sheet), "-t", str(SECONDS),
        "-map", "0:a", "-map", "1:v", "-map_metadata", "2", "-map_chapters", "2",
        "-c:a", "aac", "-b:a", "16k", "-c:v", "copy", "-disposition:v", "attached_pic",
        "-f", "ipod", str(path),
    ])
    path.write_bytes(add_freeform(path.read_bytes()))
    old = time.time() - 3600
    os.utime(path, (old, old))
    for directory in (scratch, folder.parent.parent.parent, folder.parent.parent, folder.parent, folder):
        directory.chmod(0o755)
    path.chmod(0o644)


def checked(reply, what):
    if reply.status != 200 or reply.json is None:
        raise Failure(f"Audiobookshelf refused to {what}: {reply.status} {reply.body[:200]!r}")
    return reply.json


def start_abs(image, media, stack, pull):
    if pull:
        run(["docker", "pull", "--quiet", image])
    name = f"abs-drift-{os.getpid()}"
    run(["docker", "run", "-d", "--rm", "--name", name, "-p", "127.0.0.1::80", "-v", f"{media}:/audiobooks:ro", image])
    stack.callback(lambda: subprocess.run(["docker", "stop", "-t", "2", name], capture_output=True))
    mapped = run(["docker", "port", name, "80/tcp"]).splitlines()[0]
    client = Client(f"http://127.0.0.1:{mapped.rsplit(':', 1)[1]}")
    try:
        wait_for("Audiobookshelf to start", lambda: client.call("GET", "/status").status == 200)
    except Failure:
        raise Failure(f"Audiobookshelf did not start:\n{run(['docker', 'logs', '--tail', '30', name])}")
    return client


def setup_abs(client):
    made = client.call("POST", "/init", {"newRoot": {"username": "root", "password": PASSWORD}})
    if made.status != 200:
        raise Failure(f"Audiobookshelf refused to initialize: {made.status} {made.body[:200]!r}")
    root = checked(client.call("POST", "/login", {"username": "root", "password": PASSWORD}, {"x-return-tokens": "true"}), "log in")
    token = root["user"]["accessToken"]
    library = checked(client.call("POST", "/api/libraries", {"name": "Audiobooks", "folders": [{"fullPath": "/audiobooks"}], "mediaType": "book", "provider": "audible"}, token=token), "create the library")
    permissions = {"download": True, "update": False, "delete": False, "upload": False, "accessAllLibraries": True, "accessAllTags": True, "accessExplicitContent": True}
    checked(client.call("POST", "/api/users", {"username": "listener", "password": PASSWORD, "type": "user", "isActive": True, "permissions": permissions}, token=token), "create a user")
    client.call("POST", f"/api/libraries/{library['id']}/scan", token=token)
    wait_for("Audiobookshelf to scan the audiobook", lambda: client.call("GET", f"/api/libraries/{library['id']}/items", token=token).json["total"] == 1)
    wait_for("Audiobookshelf to read the cover", lambda: client.call("GET", f"/api/libraries/{library['id']}/items", token=token).json["results"][0]["media"]["coverPath"])
    return "listener"


def start_shelfmark(binary, work, media, stack):
    port = free_port()
    (work / "static").mkdir()
    env = {
        "PATH": os.environ.get("PATH", ""),
        "SHELFMARK_LIBRARY": str(work / "library"),
        "SHELFMARK_DATA_DIR": str(work / "data"),
        "SHELFMARK_MEDIA_ROOTS": str(media),
        "SHELFMARK_BIND": f"127.0.0.1:{port}",
        "SHELFMARK_STATIC_DIR": str(work / "static"),
        "SHELFMARK_PASSWORD": PASSWORD,
        "SHELFMARK_INSECURE_COOKIE": "1",
    }
    log = open(work / "shelfmark.log", "wb")
    proc = subprocess.Popen([str(binary)], env=env, stdout=log, stderr=subprocess.STDOUT)

    def stop():
        proc.terminate()
        try:
            proc.wait(10)
        except subprocess.TimeoutExpired:
            proc.kill()
        log.close()

    stack.callback(stop)
    client = Client(f"http://127.0.0.1:{port}")
    try:
        wait_for("Shelfmark to start", lambda: client.call("GET", "/ping").status == 200, 30)
    except Failure:
        raise Failure(f"Shelfmark did not start:\n{(work / 'shelfmark.log').read_text()[-2000:]}")
    return client


def setup_shelfmark(client, folder):
    admin = {"x-shelfmark": "1"}
    login = client.call("POST", "/api/login", {"name": "admin", "password": PASSWORD}, admin)
    if login.status != 204:
        raise Failure(f"Shelfmark refused the admin login: {login.status} {login.body[:200]!r}")
    admin["Cookie"] = login.headers["set-cookie"].split(";")[0]
    added = client.call("POST", "/api/rpc/audio_add_root", {"path": str(folder), "inLibrary": False}, admin)
    if added.status != 200:
        raise Failure(f"Shelfmark refused the audiobook folder: {added.status} {added.body[:200]!r}")
    job = client.call("POST", "/api/jobs/audio_scan", None, admin).json["id"]
    state = {}

    def finished():
        state.update(client.call("GET", f"/api/jobs/{job}", None, admin).json)
        return state["event"]["event"] != "progress"

    wait_for("Shelfmark to scan the audiobook", finished)
    if state["event"]["event"] != "done" or state["event"]["result"]["audiobooks"] != 1:
        raise Failure(f"Shelfmark scan did not find the audiobook: {state}")
    return "admin"


@dataclass
class Step:
    label: str
    method: str
    path: str
    route: str = ""
    body: object = None
    headers: dict = field(default_factory=dict)
    auth: bool = True
    after: object = None
    reshape: object = None
    sized: bool = False

    def __post_init__(self):
        self.route = f"{self.method} {self.route or self.path.split('?')[0]}"


def keep(**names):
    def after(ctx, reply):
        data = reply.json
        for name, pick in names.items():
            ctx[name] = pick(data)

    return after


def shelves(data):
    return {shelf["id"]: shelf for shelf in data}


def keyed(*names):
    def reshape(data):
        out = dict(data)
        for name in names:
            values = list(data.get(name, {}).values())
            if name in data:
                out[name] = {"*": values[0]} if values else {}
        return out

    return reshape


def play(ctx):
    return {"deviceInfo": DEVICE, "supportedMimeTypes": ["audio/flac", "audio/mpeg", "audio/mp4"], "mediaPlayer": "AVPlayer", "forceDirectPlay": True, "forceTranscode": False}


def progress(ctx, current, listened):
    return {"currentTime": current, "timeListened": listened, "duration": SECONDS}


ITEMS = "limit=10&page=0&sort=media.metadata.title&desc=0&minified=1"
STEPS = [
    Step("server status", "GET", "/status", auth=False),
    Step("ping", "GET", "/ping", auth=False),
    Step("login", "POST", "/login", body=lambda c: {"username": c["user"], "password": PASSWORD}, headers={"x-return-tokens": "true"}, auth=False,
         after=keep(token=lambda d: d["user"]["accessToken"], refresh=lambda d: d["user"]["refreshToken"], library=lambda d: d["userDefaultLibraryId"])),
    Step("refresh the token", "POST", "/auth/refresh", headers=lambda c: {"x-refresh-token": c["refresh"]}, auth=False),
    Step("authorize", "POST", "/api/authorize"),
    Step("no token", "GET", "/api/libraries", auth=False),
    Step("list libraries", "GET", "/api/libraries"),
    Step("get the library", "GET", "/api/libraries/{library}"),
    Step("filter data", "GET", "/api/libraries/{library}/filterdata"),
    Step("list items", "GET", "/api/libraries/{library}/items?" + ITEMS,
         after=keep(item=lambda d: d["results"][0]["id"])),
    Step("list items, series collapsed", "GET", "/api/libraries/{library}/items?" + ITEMS + "&collapseseries=1"),
    Step("item detail", "GET", "/api/items/{item}?expanded=1&include=progress"),
    Step("unknown item", "GET", "/api/items/00000000-0000-4000-8000-000000000000"),
    Step("list series", "GET", "/api/libraries/{library}/series?limit=10&page=0&sort=name&desc=0",
         after=keep(series=lambda d: d["results"][0]["id"])),
    Step("series in the library", "GET", "/api/libraries/{library}/series/{series}?include=progress"),
    Step("series detail", "GET", "/api/series/{series}?include=progress"),
    Step("list authors", "GET", "/api/libraries/{library}/authors",
         after=keep(author=lambda d: d["authors"][0]["id"])),
    Step("author detail", "GET", "/api/authors/{author}?include=items,series"),
    Step("search", "GET", "/api/libraries/{library}/search?q=test&limit=12"),
    Step("personalized shelves", "GET", "/api/libraries/{library}/personalized?limit=10", reshape=shelves),
    Step("narrators", "GET", "/api/libraries/{library}/narrators"),
    Step("library stats", "GET", "/api/libraries/{library}/stats"),
    Step("collections", "GET", "/api/libraries/{library}/collections?limit=10&page=0"),
    Step("playlists", "GET", "/api/libraries/{library}/playlists?limit=10&page=0"),
    Step("cover", "GET", "/api/items/{item}/cover", auth=False),
    Step("start playback", "POST", "/api/items/{item}/play", body=play,
         after=keep(session=lambda d: d["id"], track=lambda d: d["audioTracks"][0]["contentUrl"])),
    Step("range request on a track", "GET", "{track}", route="<audio track contentUrl>", headers={"Range": "bytes=0-99"}, sized=True),
    Step("stream by session", "GET", "/public/session/{session}/track/1", headers={"Range": "bytes=0-99"}, auth=False, sized=True),
    Step("stream by session, unknown track", "GET", "/public/session/{session}/track/9", auth=False),
    Step("stream by unknown session", "GET", "/public/session/00000000-0000-4000-8000-000000000000/track/1", auth=False),
    Step("sync playback", "POST", "/api/session/{session}/sync", body=lambda c: progress(c, 30.5, 30)),
    Step("progress of the item", "GET", "/api/me/progress/{item}"),
    Step("add a bookmark", "POST", "/api/me/item/{item}/bookmark", body={"time": 12, "title": "Drift"}),
    Step("current user", "GET", "/api/me"),
    Step("items in progress", "GET", "/api/me/items-in-progress"),
    Step("personalized shelves while listening", "GET", "/api/libraries/{library}/personalized?limit=10", reshape=shelves),
    Step("remove the bookmark", "DELETE", "/api/me/item/{item}/bookmark/12"),
    Step("close playback", "POST", "/api/session/{session}/close", body=lambda c: progress(c, 58, 28)),
    Step("progress once finished", "GET", "/api/me/progress/{item}"),
    Step("bookmarks", "GET", "/api/me/bookmarks"),
    Step("listening sessions", "GET", "/api/me/listening-sessions"),
    Step("listening stats", "GET", "/api/me/listening-stats", reshape=keyed("items", "days", "dayOfWeek")),
    Step("personalized shelves once finished", "GET", "/api/libraries/{library}/personalized?limit=10", reshape=shelves),
    Step("login with a wrong password", "POST", "/login", body=lambda c: {"username": c["user"], "password": "wrong password"}, auth=False),
]


def resolve(value, ctx):
    return value(ctx) if callable(value) else value


def drive(client, user, name):
    ctx = {"user": user, "token": None}
    out = []
    for step in STEPS:
        try:
            path = step.path.format(**ctx)
            reply = client.call(
                step.method, path, resolve(step.body, ctx), resolve(step.headers, ctx),
                ctx["token"] if step.auth else None,
            )
            if step.after:
                if reply.status >= 300:
                    raise Failure(f"step '{step.label}' answered {reply.status} on {name}: {reply.body[:200]!r}")
                step.after(ctx, reply)
        except (KeyError, IndexError, TypeError, ValueError) as err:
            raise Failure(f"step '{step.label}' could not continue on {name}: {err!r}")
        out.append(reply)
    return out


def kind_of(value):
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "boolean"
    if isinstance(value, (int, float)):
        return "number"
    if isinstance(value, str):
        return "string"
    return "array" if isinstance(value, list) else "object"


def shapes(value, path="", out=None):
    out = {} if out is None else out
    out.setdefault(path, set()).add(kind_of(value))
    if isinstance(value, dict):
        for key, child in value.items():
            shapes(child, f"{path}.{key}" if path else key, out)
    elif isinstance(value, list):
        for child in value:
            shapes(child, f"{path}[]", out)
    return out


def parent(path):
    if path.endswith("[]"):
        return path[:-2]
    return path.rpartition(".")[0]


def ancestors(path):
    while path:
        path = parent(path)
        yield path


def compare_json(up, sm):
    a, b = shapes(up), shapes(sm)
    found, extra, blocked = [], [], set()
    for path in sorted(a.keys() & b.keys()):
        old, new = a[path] - {"null"}, b[path] - {"null"}
        if "null" in b[path] and ("null" not in a[path] or (old and not new)):
            found.append(("null", path, f"Shelfmark returns null where upstream returns {'/'.join(sorted(old))}"))
            blocked.add(path)
        elif old and new and old != new:
            found.append(("type", path, f"upstream returns {'/'.join(sorted(old))}, Shelfmark returns {'/'.join(sorted(new))}"))
            blocked.add(path)
    for path in sorted(a.keys() - b.keys()):
        if parent(path) in b and not any(p in blocked or (p in a and p not in b) for p in ancestors(path)):
            note = "Shelfmark returns an empty list" if path.endswith("[]") else "missing in Shelfmark"
            found.append(("missing", path, f"{note} (upstream returns {'/'.join(sorted(a[path]))})"))
    for path in sorted(b.keys() - a.keys()):
        if parent(path) in a and not any(p not in a for p in ancestors(path)):
            extra.append(path)
    return found, extra


def media_type(reply):
    return reply.headers.get("content-type", "").split(";")[0].strip().lower()


def compare(step, up, sm):
    found, extra = [], []
    if up.status != sm.status:
        found.append(("status", f"{up.status}/{sm.status}", f"upstream answers {up.status}, Shelfmark answers {sm.status}"))
        return found, extra
    for name in HEADERS if up.status < 300 else []:
        old, new = up.headers.get(name), sm.headers.get(name)
        if name == "content-type":
            old, new = media_type(up) or None, media_type(sm) or None
        if old != new:
            found.append(("header", name, f"upstream sends {old!r}, Shelfmark sends {new!r}"))
    if step.sized and len(up.body) != len(sm.body):
        found.append(("body", "length", f"upstream sends {len(up.body)} bytes, Shelfmark sends {len(sm.body)}"))
    old, new = up.json, sm.json
    if old is not None and new is not None:
        if step.reshape:
            old, new = step.reshape(old), step.reshape(new)
        more, extra = compare_json(old, new)
        found += more
    return found, extra


def glob(pattern, text):
    return re.fullmatch(".*".join(map(re.escape, pattern.split("*"))), text) is not None


@dataclass
class Entry:
    route: str
    kind: str
    path: str
    group: str
    note: str
    line: int
    used: bool = False

    def matches(self, route, kind, path):
        return self.kind == kind and glob(self.route, route) and glob(self.path, path)


def load_allowlist(path):
    entries, group = [], None
    for number, line in enumerate(path.read_text().splitlines(), 1):
        text, _, note = line.partition("#")
        text = text.strip()
        if not text:
            continue
        if text.startswith("["):
            group = text.strip("[]").strip()
            continue
        parts = text.split()
        if group is None or len(parts) != 4 or parts[2] not in KINDS:
            raise Failure(f"{path}:{number}: expected '[group]' or '<METHOD> <route> <{'|'.join(KINDS)}> <path>  # why'")
        entries.append(Entry(f"{parts[0]} {parts[1]}", parts[2], parts[3], group, note.strip(), number))
    return entries


def judge(results, entries):
    fresh, allowed, extras = [], [], []
    for step, found, extra in results:
        for kind, path, detail in found:
            hits = [e for e in entries if e.matches(step.route, kind, path)]
            for hit in hits:
                hit.used = True
            if hits:
                allowed.append((step, kind, path, detail, hits[0]))
            else:
                fresh.append((step, kind, path, detail))
        extras += [(step.route, path) for path in extra]
    return fresh, allowed, extras


def unique(items, key):
    seen, out = set(), []
    for item in items:
        if key(item) not in seen:
            seen.add(key(item))
            out.append(item)
    return out


def versions(up, sm):
    old, new = up[0].json or {}, sm[0].json or {}
    return old.get("serverVersion", "?"), new.get("serverVersion", "?")


def report(image, up, sm, results, fresh, allowed, extras, entries):
    old, new = versions(up, sm)
    fresh = unique(fresh, lambda f: (f[0].route, f[1], f[2]))
    allowed = unique(allowed, lambda f: (f[0].route, f[1], f[2]))
    stale = [e for e in entries if not e.used]
    h = lambda text: f"\n{text}"
    lines = [f"upstream:  {image} (Audiobookshelf {old})", f"shelfmark: advertises Audiobookshelf {new}"]
    if old != new:
        lines.append(f"note: upstream is {old} but Shelfmark advertises {new}; bump VERSION in crates/app/src/abs.rs when the API matches")
    lines.append(h(f"steps ({len(results)})"))
    for step, found, _ in results:
        new_here = [f for f in found if not any(e.matches(step.route, f[0], f[1]) for e in entries)]
        state = "DIFF" if new_here else ("allowed" if found else "ok")
        lines.append(f"  {state:8} {step.label}: {step.route}")
    if fresh:
        lines.append(h(f"new differences ({len(fresh)})"))
        last = None
        for step, kind, path, detail in sorted(fresh, key=lambda f: f[0].route):
            if step.route != last:
                lines.append(f"  {step.route}")
                last = step.route
            lines.append(f"    {kind} {path}: {detail}")
        lines.append(h("to accept them, add to scripts/abs-drift/allowlist.txt"))
        for step, kind, path, _ in fresh:
            lines.append(f"  {step.route} {kind} {path}")
    if stale:
        lines.append(h(f"allowlist entries that no longer differ ({len(stale)})"))
        for e in stale:
            lines.append(f"  line {e.line}: {e.route} {e.kind} {e.path}")
    lines.append(h("summary"))
    groups = {}
    for *_, hit in allowed:
        groups[hit.group] = groups.get(hit.group, 0) + 1
    split = ", ".join(f"{n} {g}" for g, n in sorted(groups.items())) or "none"
    lines.append(f"  {len(fresh)} new, {len(allowed)} allowed ({split}), {len(stale)} stale, {len(unique(extras, lambda e: e))} Shelfmark-only fields")
    return "\n".join(lines)


def main():
    target = Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target")
    parser = argparse.ArgumentParser(
        description="Compare the Audiobookshelf API of Shelfmark with the real Audiobookshelf server. Needs docker, ffmpeg and a built shelfmark-server.",
        epilog="Exits 0 when there is no difference beyond the allowlist, 1 when there is a new difference, 2 when the check could not run.",
    )
    parser.add_argument("--server", type=Path, default=target / "debug" / "shelfmark-server", help="the shelfmark-server binary")
    parser.add_argument("--image", default=IMAGE, help="the Audiobookshelf image to compare with")
    parser.add_argument("--allowlist", type=Path, default=HERE / "allowlist.txt", help="the known and accepted differences")
    parser.add_argument("--report", type=Path, help="also write the report as markdown to this file")
    parser.add_argument("--no-pull", action="store_true", help="use the local copy of the image")
    parser.add_argument("--verbose", action="store_true", help="also list allowed differences and Shelfmark-only fields")
    args = parser.parse_args()
    for tool in ("docker", "ffmpeg"):
        if not shutil.which(tool):
            raise Failure(f"{tool} is not installed")
    if not args.server.is_file():
        raise Failure(f"{args.server} does not exist; build it with: cargo build -p shelfmark-server")
    entries = load_allowlist(args.allowlist)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    with tempfile.TemporaryDirectory(prefix="abs-drift-") as work, contextlib.ExitStack() as stack:
        work = Path(work)
        shelf = work / "media" / "audiobooks"
        make_book(shelf / "Test Author" / "Test Book", work)
        absolute = start_abs(args.image, shelf, stack, not args.no_pull)
        shelfmark = start_shelfmark(args.server.resolve(), work, work / "media", stack)
        upstream_user = setup_abs(absolute)
        shelfmark_user = setup_shelfmark(shelfmark, shelf)
        up = drive(absolute, upstream_user, "Audiobookshelf")
        sm = drive(shelfmark, shelfmark_user, "Shelfmark")
    results = [(step, *compare(step, a, b)) for step, a, b in zip(STEPS, up, sm)]
    fresh, allowed, extras = judge(results, entries)
    text = report(args.image, up, sm, results, fresh, allowed, extras, entries)
    print(text)
    if args.verbose:
        print("\nallowlist entries and the differences they cover")
        for entry in entries:
            count = len({(f[0].route, f[1], f[2]) for f in allowed if f[4] is entry})
            print(f"  [{entry.group}] line {entry.line}: {entry.route} {entry.kind} {entry.path} ({count})")
        print("\nShelfmark-only fields")
        for route, path in unique(extras, lambda e: e):
            print(f"  {route} {path}")
    if args.report:
        args.report.write_text(f"```text\n{text}\n```\n")
    return 1 if fresh else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Failure as err:
        print(f"abs-drift: {err}", file=sys.stderr)
        sys.exit(2)
    except Exception:
        traceback.print_exc()
        sys.exit(2)
