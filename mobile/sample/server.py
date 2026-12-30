import copy
import json
import re
import time
import zipfile
from datetime import date, timedelta
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from settings import Settings

FOLDER = Path(__file__).parent
EPUB = next(FOLDER.glob("*.epub"))
NOTES = FOLDER.parent.parent / "reader/sample/sample.epub"
COOKIE = "shelfmark_session=" + "a" * 64
NAMES = ("session", "books", "book", "searches", "found", "news", "stats", "ideas", "countries", "wishes", "devices", "files", "audiobooks", "matches", "inside")
ANSWERS = {name: json.loads((FOLDER / f"{name}.json").read_text()) for name in NAMES}
ANSWERS["news"]["books"].append({"book": 3, "pages": 44, "seconds": 0, "fraction": 0.0})
for book, on_device in ((2, True), (3, False), (4, True)):
    sent = next(row for row in ANSWERS["books"] if row["id"] == book)
    state = {"queued": "2026-12-20T18:00:00.000Z", "delivered": "2026-12-21T07:00:00.000Z", "onDevice": on_device}
    ANSWERS["devices"]["queue"].append({**ANSWERS["devices"]["queue"][0], **{part: sent[part] for part in ("title", "authors")}, "bookId": book, **state})
with zipfile.ZipFile(EPUB) as book:
    COVER = book.read(next(name for name in book.namelist() if name.endswith("cover.jpg")))


def stats(goals):
    today = date.today()
    epoch = date(1970, 1, 1)
    days = []
    for back in range(330, -1, -1):
        if back % 9 in (3, 7):
            continue
        seconds = 600 + back * 37 % 50 * 60 * (1 + back // 40 % 3)
        day = today - timedelta(days=back)
        listened = 1500 if back % 5 == 0 else 0
        met = seconds + listened >= goals["secondsDay"] if goals["secondsDay"] else None
        found = {"day": (day - epoch).days, "date": str(day), "seconds": seconds, "listened": listened, "pages": seconds // 80, "met": met}
        days.append(found)

    def total(start):
        found = [day for day in days if day["date"].startswith(start)]
        return {**{part: sum(day[part] for day in found) for part in ("seconds", "listened", "pages")}, "days": len(found)}

    def reached(start, **more):
        found = total(start)
        return {"seconds": found["seconds"] + found["listened"], "pages": found["pages"], "days": found["days"], **more}

    months = [divmod(today.year * 12 + today.month - 1 - back, 12) for back in range(11, -1, -1)]
    week = [day for day in days if day["day"] >= (today - epoch).days - today.weekday()]
    books = [book for book in ANSWERS["books"] if "EPUB" in book["formats"]]
    read = {str(year): total(str(year)) for year in (today.year, today.year - 1)}
    return {
        **ANSWERS["stats"],
        **{part: sum(day[part] for day in days) for part in ("seconds", "listened", "pages")},
        **{"streak": 3, "longestStreak": 4, "goalStreak": 1, "today": (today - epoch).days, "days": days, "goals": goals},
        "progress": {
            "today": reached(str(today)),
            "week": {"days": len(week), "seconds": sum(day["seconds"] + day["listened"] for day in week)},
            "month": reached(str(today)[:7]),
            "year": reached(str(today.year), books=3),
        },
        "months": [{"month": f"{year}-{month + 1:02}", **total(f"{year}-{month + 1:02}")} for year, month in months],
        "years": [{"year": int(year), **found, "books": 3} for year, found in read.items() if found["days"]],
        "finished": [
            {"bookId": book["id"], "title": book["title"], "authors": book["authors"], "date": str(today - timedelta(days=back * 16))}
            for back, book in enumerate(books)
        ],
        "books": [
            {"bookId": book["id"], "title": book["title"], "seconds": 30000 - back * 7000, "pages": 380 - back * 90}
            for back, book in enumerate(books)
        ],
        "audiobooks": [
            {"audiobookId": book["audiobookId"], "title": book["title"], "listened": 41000}
            for book in ANSWERS["books"]
            if book["audiobookId"]
        ],
    }


def tips():
    found = {tip["key"]: tip for tip in ANSWERS["wishes"]}
    looking_glass = {
        **found["gutenberg:1"],
        **{"key": "gutenberg:12", "gutenbergId": 12, "title": "Through the Looking-Glass", "authors": ["Lewis Carroll"], "year": 1871},
        **{"mark": None, "coverUrl": "/cover.jpg"},
    }
    return {looking_glass["key"]: looking_glass, **found}


def change_devices(name, asked):
    device, queue, files = ANSWERS["devices"]["devices"][0], ANSWERS["devices"]["queue"], ANSWERS["files"]["files"]
    if name == "set_auto":
        device["auto"] = asked["auto"]
    if name == "set_remove_finished":
        device["removeFinished"] = asked["on"]
    if name == "remove_files":
        for file in files:
            file["removing"] = asked["remove"] if file["path"] in asked["paths"] else file["removing"]
    wanted = asked.get("ids", [asked.get("bookId")])
    if name == "remove_from_device":
        for row in queue:
            row["removing"] = row["removing"] or row["bookId"] in wanted
    if name in ("send", "remove"):
        queue[:] = [row for row in queue if row["bookId"] not in wanted]
    if name == "send":
        now = {"queued": "2026-12-24T18:00:00.000Z", "delivered": None, "error": None, "onDevice": False, "removing": False}
        books = [book for book in ANSWERS["books"] if book["id"] in wanted]
        queue[:0] = [{"target": asked["target"], "bookId": book["id"], "title": book["title"], "authors": book["authors"], **now} for book in books]


class Books:
    def __init__(self, version=0):
        self.version = version
        self.all = copy.deepcopy(ANSWERS["books"])

    def find(self, wanted):
        return next(book for book in self.all if book["id"] == wanted)

    def change(self, wanted, **patch):
        self.version += 1
        self.find(wanted).update(patch, lastModified=f"2026-12-25T18:00:00.{self.version:06}+00:00")

    def add(self, name):
        self.version += 1
        title, kind = name.rsplit(".", 1)
        if any(book["title"] == title for book in self.all):
            return {"path": name, "bookId": None, "error": "This book is already in the library"}
        found = {**ANSWERS["books"][-2], "id": 100 + self.version, "title": title, "sort": title, "authors": ["Unknown"], "formats": [kind.upper()]}
        self.all.append({**found, "series": None, "timestamp": "2026-12-25T18:00:00+00:00"})
        return {"path": name, "bookId": found["id"], "error": None}


def edit(books, name, asked):
    if name == "update_book":
        books.change(asked["id"], **asked["patch"])
    if name in ("set_cover_from_url", "set_cover_from_file", "remove_cover"):
        books.change(asked["id"], hasCover=name != "remove_cover")
    if name in ("add_format", "remove_format"):
        formats = books.find(asked["id"])["formats"]
        added = [asked["path"].rsplit(".", 1)[1].upper()] if "path" in asked else []
        books.change(asked["id"], formats=[kind for kind in formats if kind != asked.get("format")] + added)
    if name == "delete_books":
        books.version += 1
        books.all = [book for book in books.all if book["id"] not in asked["ids"]]


EDITS = ("update_book", "set_cover_from_url", "set_cover_from_file", "remove_cover", "add_format", "remove_format", "delete_books")

SETTINGS = ("/api/rpc/audible_", "/api/rpc/audio_", "/api/rpc/browse_dirs", "/api/rpc/job_cancel")


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    online = True
    read = False
    goals = ANSWERS["stats"]["goals"]
    tips = tips()
    books = Books()
    settings = Settings()
    prefs = {}
    tuned = {}

    def send_tips(self, wanted):
        host = self.headers["Host"]
        found = [{**tip, "coverUrl": f"http://{host}{tip['coverUrl']}" if tip["coverUrl"] else None} for tip in Handler.tips.values() if wanted(tip)]
        self.answer(200, json.dumps(found).encode())

    def answer(self, status, body=b"", kind="application/json", **headers):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()
        self.wfile.write(body)

    def play(self, file):
        sound = file.read_bytes()
        wanted = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range") or "")
        if not wanted:
            return self.answer(200, sound, "audio/mp4", Accept_Ranges="bytes")
        start, end = int(wanted[1]), min(int(wanted[2] or len(sound)), len(sound) - 1)
        headers = {"Accept_Ranges": "bytes", "Content_Range": f"bytes {start}-{end}/{len(sound)}"}
        self.answer(206, sound[start : end + 1], "audio/mp4", **headers)

    def respond(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0)) or b"{}"
        path = self.path.split("?")[0].replace("/api/v1/", "/api/", 1)
        if path in ("/offline", "/online"):
            Handler.online = path == "/online"
            return self.answer(204)
        if path == "/read":
            Handler.read = True
            return self.answer(204)
        if path == "/fresh":
            Handler.settings = Settings()
            return self.answer(204)
        if path == "/connect":
            Handler.settings.connect()
            Handler.books.version += 1
            return self.answer(204)
        if path == "/cover.jpg":
            return self.answer(200, COVER, "image/jpeg")
        if not Handler.online:
            self.close_connection = True
            return
        signed_in = self.headers.get("Cookie") == COOKIE
        if path == "/api/session":
            session = ANSWERS["session"]
            if not signed_in:
                session = {**session, "authenticated": False, "user": None}
            return self.answer(200, json.dumps(session).encode())
        if path == "/api/login":
            login = json.loads(body)
            if (login["name"], login["password"]) != ("admin", "correct horse"):
                return self.answer(401, b'{"error":"Wrong name or password"}')
            if login.get("code") != "123456":
                return self.answer(403, b'{"error":"Wrong code","reason":"code"}')
            Handler.books = Books(Handler.books.version + 1)
            Handler.settings = Settings()
            Handler.prefs = {}
            Handler.tuned = {}
            return self.answer(204, Set_Cookie=f"{COOKIE}; Path=/; HttpOnly; SameSite=Strict; Max-Age=2592000")
        if not signed_in:
            return self.answer(401, b'{"error":"unauthorized"}')
        if path == "/api/logout":
            return self.answer(204)
        if path.startswith(("/api/jobs/", "/api/account/", "/api/users")):
            found = Handler.settings.rest(self.command, path, json.loads(body))
            return self.answer(400 if found and "error" in found else 200, json.dumps(found).encode())
        if path.startswith(SETTINGS):
            return self.answer(200, json.dumps(Handler.settings.rpc(path.removeprefix("/api/rpc/"), json.loads(body))).encode())
        if path == "/api/rpc/get_prefs":
            return self.answer(200, json.dumps(Handler.prefs).encode())
        if path == "/api/rpc/set_prefs":
            asked = json.loads(body)
            Handler.prefs = {**Handler.prefs, asked["key"]: asked["value"]}
            return self.answer(200, b"null")
        if path == "/api/rpc/saved_searches":
            return self.answer(200, json.dumps(ANSWERS["searches"]).encode())
        if path == "/api/rpc/sync":
            Handler.tuned |= {setting["name"]: setting["value"] for setting in json.loads(body).get("settings") or []}
            news = {**ANSWERS["news"], "settings": [{"name": name, "value": value} for name, value in Handler.tuned.items()]}
            if Handler.read:
                Handler.read = False
                at = time.time_ns() // 1_000_000
                news = {**news, "positions": [{**position, "at": at} for position in news["positions"]]}
            elif json.loads(body).get("cursor"):
                news = {**news, "positions": [], "annotations": [], "statuses": [], "words": [], "listened": []}
            return self.answer(200, json.dumps(news).encode())
        if path == "/api/rpc/set_reading_goals":
            Handler.goals = {**Handler.goals, **json.loads(body)["goals"]}
            return self.answer(200, json.dumps(Handler.goals).encode())
        if path == "/api/rpc/reading_stats":
            return self.answer(200, json.dumps(stats(Handler.goals)).encode())
        if path == "/api/rpc/search_inside":
            found = ANSWERS["inside"]
            if "xyz" in json.loads(body)["query"]:
                found = {**found, "books": [], "more": False, "unread": 1}
            return self.answer(200, json.dumps(found).encode())
        if path == "/api/rpc/list_books" and json.loads(body)["query"].get("search"):
            return self.answer(200, json.dumps(ANSWERS["found"]).encode())
        if path == "/api/rpc/list_books":
            tag = f'W/"{Handler.books.version}-{len(Handler.settings.owned)}-{Handler.settings.audible["source"]}"'
            if self.headers.get("If-None-Match") == tag:
                return self.answer(304, ETag=tag)
            found = Handler.books.all + Handler.settings.purchases(ANSWERS["books"][-1])
            return self.answer(200, json.dumps(found).encode(), ETag=tag)
        if path == "/api/rpc/get_book":
            found = Handler.books.find(json.loads(body)["id"])
            comments = ANSWERS["book"]["comments"] if found["id"] == 1 else None
            return self.answer(200, json.dumps({**ANSWERS["book"], "comments": comments, **found}).encode())
        if path == "/api/rpc/identify":
            found = json.dumps(ANSWERS["matches"]).replace("https://example.com/cover.jpg", f"http://{self.headers['Host']}/cover.jpg")
            return self.answer(200, found.encode())
        if path == "/api/uploads":
            return self.answer(200, json.dumps({"token": parse_qs(urlsplit(self.path).query)["name"][0]}).encode())
        if path == "/api/rpc/add_books":
            return self.answer(200, json.dumps([Handler.books.add(name) for name in json.loads(body)["paths"]]).encode())
        if path.removeprefix("/api/rpc/") in EDITS:
            edit(Handler.books, path.removeprefix("/api/rpc/"), json.loads(body))
            return self.answer(200, b"null")
        if path == "/api/rpc/audiobook":
            return self.answer(200, json.dumps(ANSWERS["audiobooks"][str(json.loads(body)["id"])]).encode())
        if path.startswith("/api/audiobooks/"):
            return self.play(FOLDER / f"Songs of the Estuary {int(path.rsplit('/', 1)[1]) + 1}.m4a")
        if path == "/api/rpc/discover_shelves":
            return self.answer(200, json.dumps(ANSWERS["ideas"]).encode())
        if path == "/api/rpc/discover_countries":
            return self.answer(200, json.dumps(ANSWERS["countries"]).encode())
        if path == "/api/rpc/discover_shelf":
            return self.send_tips(lambda tip: tip["kind"] == "ebook")
        if path == "/api/rpc/discover_search":
            text = json.loads(body)["text"].lower()
            return self.send_tips(lambda tip: text in f"{tip['title']} {tip['authors']}".lower())
        if path == "/api/rpc/wishlist":
            return self.send_tips(lambda tip: tip["mark"])
        if path == "/api/rpc/wishlist_set":
            asked = json.loads(body)
            Handler.tips[asked["item"]["key"]]["mark"] = asked.get("mark")
            return self.answer(200, b"null")
        if path == "/api/rpc/discover_description":
            return self.answer(200, b'"A lighthouse keeper finds letters that were never sent."')
        if path == "/api/rpc/discover_add":
            wanted = json.loads(body)["gutenbergId"]
            next(tip for tip in Handler.tips.values() if tip["gutenbergId"] == wanted)["owned"] = 1
            return self.answer(200, b"1")
        if path == "/api/rpc/kindle_status":
            return self.answer(200, json.dumps(ANSWERS["devices"]).encode())
        if path == "/api/rpc/kindle_device_files":
            return self.answer(200, json.dumps(ANSWERS["files"]).encode())
        if path.startswith("/api/rpc/kindle_"):
            change_devices(path.removeprefix("/api/rpc/kindle_"), json.loads(body))
            return self.answer(200, b"null")
        if path.startswith("/api/covers/"):
            return self.answer(200, COVER, "image/jpeg")
        if path.startswith("/api/books/") and path.count("/") == 4:
            kind = path.rsplit("/", 1)[1].lower()
            file = NOTES if path.lower() == "/api/books/3/epub" else next(FOLDER.glob(f"*.{kind}"))
            return self.answer(200, file.read_bytes(), "application/octet-stream")
        self.answer(404, b'{"error":"not found"}')

    do_GET = do_POST = do_PATCH = do_DELETE = respond


ThreadingHTTPServer(("", 8765), Handler).serve_forever()
