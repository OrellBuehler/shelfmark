import json
import time
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

FOLDER = Path(__file__).parent
EPUB = next(FOLDER.glob("*.epub"))
COOKIE = "shelfmark_session=" + "a" * 64
ANSWERS = {name: json.loads((FOLDER / f"{name}.json").read_text()) for name in ("session", "books", "book", "searches", "found", "news")}
BOOKS = json.dumps(ANSWERS["books"]).encode()
with zipfile.ZipFile(EPUB) as book:
    COVER = book.read(next(name for name in book.namelist() if name.endswith("cover.jpg")))


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    online = True
    read = False

    def answer(self, status, body=b"", kind="application/json", **headers):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()
        self.wfile.write(body)

    def respond(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        path = self.path.split("?")[0]
        if path in ("/offline", "/online"):
            Handler.online = path == "/online"
            return self.answer(204)
        if path == "/read":
            Handler.read = True
            return self.answer(204)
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
                news = {**news, "positions": [], "annotations": [], "statuses": []}
            return self.answer(200, json.dumps(news).encode())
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
        if path == "/api/covers/1":
            return self.answer(200, COVER, "image/jpeg")
        if path.startswith("/api/books/") and path.endswith("/EPUB"):
            return self.answer(200, EPUB.read_bytes(), "application/epub+zip")
        self.answer(404, b'{"error":"not found"}')

    do_GET = do_POST = respond


ThreadingHTTPServer(("", 8765), Handler).serve_forever()
