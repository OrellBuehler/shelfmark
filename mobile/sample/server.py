import json
import re
import time
import zipfile
from datetime import date, timedelta
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

FOLDER = Path(__file__).parent
EPUB = next(FOLDER.glob("*.epub"))
COOKIE = "shelfmark_session=" + "a" * 64
NAMES = ("session", "books", "book", "searches", "found", "news", "stats", "ideas", "countries", "wishes", "devices", "files", "audiobooks")
ANSWERS = {name: json.loads((FOLDER / f"{name}.json").read_text()) for name in NAMES}
BOOKS = json.dumps(ANSWERS["books"]).encode()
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
        met = seconds >= goals["secondsDay"] if goals["secondsDay"] else None
        days.append({"day": (day - epoch).days, "date": str(day), "seconds": seconds, "pages": seconds // 80, "met": met})

    def total(start):
        found = [day for day in days if day["date"].startswith(start)]
        return {"seconds": sum(day["seconds"] for day in found), "pages": sum(day["pages"] for day in found), "days": len(found)}

    months = [divmod(today.year * 12 + today.month - 1 - back, 12) for back in range(11, -1, -1)]
    week = [day for day in days if day["day"] >= (today - epoch).days - today.weekday()]
    books = [book for book in ANSWERS["books"] if "EPUB" in book["formats"]]
    read = {str(year): total(str(year)) for year in (today.year, today.year - 1)}
    return {
        **ANSWERS["stats"],
        **{"seconds": sum(day["seconds"] for day in days), "pages": sum(day["pages"] for day in days)},
        **{"streak": 3, "longestStreak": 4, "goalStreak": 1, "today": (today - epoch).days, "days": days, "goals": goals},
        "progress": {
            "today": total(str(today)),
            "week": {"days": len(week), "seconds": sum(day["seconds"] for day in week)},
            "month": total(str(today)[:7]),
            "year": {**total(str(today.year)), "books": 3},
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


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    online = True
    read = False
    goals = ANSWERS["stats"]["goals"]
    tips = tips()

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
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        path = self.path.split("?")[0]
        if path in ("/offline", "/online"):
            Handler.online = path == "/online"
            return self.answer(204)
        if path == "/read":
            Handler.read = True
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
            if json.loads(body) != {"name": "admin", "password": "correct horse"}:
                return self.answer(401, b'{"error":"Wrong name or password"}')
            return self.answer(204, Set_Cookie=f"{COOKIE}; Path=/; HttpOnly; SameSite=Strict; Max-Age=2592000")
        if not signed_in:
            return self.answer(401, b'{"error":"unauthorized"}')
        if path == "/api/logout":
            return self.answer(204)
        if path == "/api/rpc/saved_searches":
            return self.answer(200, json.dumps(ANSWERS["searches"]).encode())
        if path == "/api/rpc/sync":
            news = ANSWERS["news"]
            if Handler.read:
                Handler.read = False
                at = time.time_ns() // 1_000_000
                news = {**news, "positions": [{**position, "at": at} for position in news["positions"]]}
            elif json.loads(body)["cursor"]:
                news = {**news, "positions": [], "annotations": [], "statuses": [], "words": [], "listened": []}
            return self.answer(200, json.dumps(news).encode())
        if path == "/api/rpc/set_reading_goals":
            Handler.goals = {**Handler.goals, **json.loads(body)["goals"]}
            return self.answer(200, json.dumps(Handler.goals).encode())
        if path == "/api/rpc/reading_stats":
            return self.answer(200, json.dumps(stats(Handler.goals)).encode())
        if path == "/api/rpc/list_books" and json.loads(body)["query"].get("search"):
            return self.answer(200, json.dumps(ANSWERS["found"]).encode())
        if path == "/api/rpc/list_books":
            if self.headers.get("If-None-Match") == 'W/"books"':
                return self.answer(304, ETag='W/"books"')
            return self.answer(200, BOOKS, ETag='W/"books"')
        if path == "/api/rpc/get_book":
            wanted = json.loads(body)["id"]
            found = next(book for book in [ANSWERS["book"], *ANSWERS["books"]] if book["id"] == wanted)
            return self.answer(200, json.dumps(found).encode())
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
            Handler.tips[asked["item"]["key"]]["mark"] = asked["mark"]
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
        if path == "/api/covers/1":
            return self.answer(200, COVER, "image/jpeg")
        if path.startswith("/api/books/") and path.count("/") == 4:
            kind = path.rsplit("/", 1)[1].lower()
            return self.answer(200, next(FOLDER.glob(f"*.{kind}")).read_bytes(), "application/octet-stream")
        self.answer(404, b'{"error":"not found"}')

    do_GET = do_POST = respond


ThreadingHTTPServer(("", 8765), Handler).serve_forever()
