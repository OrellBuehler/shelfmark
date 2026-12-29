import json
import os
import re
import shutil
import sys
import time
import urllib.request
import zipfile
from datetime import datetime, timedelta, timezone
from html import unescape
from pathlib import Path
from urllib.parse import quote

HERE = Path(__file__).parent
PLAN = json.loads((HERE / "books.json").read_text())
MINUTE = 60_000
DAY = 86_400_000
READER = {"id": "demo-ereader", "name": "E-reader"}


def load(address, file):
    if file.exists():
        return
    file.parent.mkdir(parents=True, exist_ok=True)
    part = file.with_suffix(".part")
    asked = urllib.request.Request(address, headers={"User-Agent": "shelfmark-demo"})
    for wait in (5, 20, 60, None):
        try:
            with urllib.request.urlopen(asked, timeout=60) as answer, part.open("wb") as saved:
                shutil.copyfileobj(answer, saved)
            break
        except OSError as problem:
            print(f"{address}: {problem}", flush=True)
            if wait is None:
                raise
            time.sleep(wait)
    part.rename(file)
    print(file.name, flush=True)
    time.sleep(2)


def fetch(folder):
    for book in PLAN["books"]:
        load(f"https://www.gutenberg.org/ebooks/{book['id']}.epub3.images", folder / f"books/{book['id']}.epub")
    for audio in PLAN["audiobooks"]:
        found = folder / "audiobooks" / audio["author"] / audio["title"]
        about = found / f"{audio['title']}.metadata.json"
        if about.exists():
            continue
        with urllib.request.urlopen(f"https://archive.org/metadata/{audio['item']}", timeout=60) as answer:
            files = json.load(answer)["files"]
        source = f"https://archive.org/download/{audio['item']}/"
        for file in files:
            if file["format"] == "64Kbps MP3":
                load(source + quote(file["name"]), found / file["name"])
        cover = next(file for file in files if file["format"] == "JPEG")
        load(source + quote(cover["name"]), found / "cover.jpg")
        texts = {"title": audio["title"], "publisher_name": "LibriVox", "publisher_summary": audio["about"]}
        people = {"authors": [{"name": audio["author"]}], "narrators": [{"name": audio["narrator"]}]}
        about.write_text(json.dumps({**texts, **people}))


class Server:
    def __init__(self, address, name, password):
        self.address = address.rstrip("/")
        self.cookie = None
        with self.open("POST", "login", {"name": name, "password": password}) as answer:
            self.cookie = answer.headers["Set-Cookie"].split(";")[0]

    def open(self, method, path, body=None):
        data = body if isinstance(body, bytes) else json.dumps(body or {}).encode()
        kind = "application/octet-stream" if isinstance(body, bytes) else "application/json"
        headers = {"Content-Type": kind, "X-Shelfmark": "1", **({"Cookie": self.cookie} if self.cookie else {})}
        asked = urllib.request.Request(f"{self.address}/api/v1/{path}", data if method != "GET" else None, headers, method=method)
        return urllib.request.urlopen(asked, timeout=300)

    def ask(self, path, body=None, method="POST"):
        with self.open(method, path, body) as answer:
            text = answer.read()
        return json.loads(text) if text else None

    def rpc(self, name, **asked):
        return self.ask(f"rpc/{name}", asked)

    def job(self, name, **asked):
        number = self.ask(f"jobs/{name}", asked)["id"]
        while True:
            event = self.ask(f"jobs/{number}", method="GET")["event"]
            if event["event"] == "done":
                return event["result"]
            if event["event"] != "progress":
                raise SystemExit(f"{name}: {event}")
            time.sleep(0.5)


class Epub:
    def __init__(self, file):
        self.parts = []
        with zipfile.ZipFile(file) as book:
            package = next(name for name in book.namelist() if name.endswith(".opf"))
            text = book.read(package).decode()
            items = {re.search(r'\bid="([^"]+)"', item)[1]: re.search(r'\bhref="([^"]+)"', item)[1] for item in re.findall(r"<item\b[^>]+>", text)}
            base = package.rpartition("/")[0]
            for key in re.findall(r'<itemref\b[^>]*\bidref="([^"]+)"', text):
                name = f"{base}/{items[key]}".lstrip("/")
                page = book.read(name).decode()
                body = re.sub(r"<[^>]+>", "", page[page.find("<body") :])
                self.parts.append((name, re.sub(r"\s+", " ", unescape(body))))
        self.length = sum(len(text) for _, text in self.parts)

    def find(self, words):
        before = 0
        for name, text in self.parts:
            at = text.find(words)
            if at >= 0:
                locator = {"href": name, "locations": {"progression": at / len(text)}, "text": {"highlight": text[at : at + max(len(words), 48)]}}
                return locator, (before + at) / self.length
            before += len(text)
        raise SystemExit(f"Not found: {words}")


def spans(book, first, last, end, now):
    days = [day for day in range(first, last - 1, -1) if day < 12 or day % 7 not in (2, 5)]
    midnight = now - now % DAY
    for count, day in enumerate(days):
        minutes = 24 + (day * 37 + book) % 29
        start = midnight - day * DAY + 19 * 60 * MINUTE + (day * 13 % 50) * MINUTE
        if day == 0:
            minutes = 34
            start = max(midnight, now - minutes * MINUTE)
        yield {
            "id": f"demo-{book}-{day}",
            "book": book,
            "start": start,
            "seconds": minutes * 60,
            "from": end * count / len(days),
            "to": end * (count + 1) / len(days),
        }


def fill(folder, address):
    server = Server(address, os.environ.get("SHELFMARK_ADMIN_USER", "admin"), os.environ["SHELFMARK_PASSWORD"])
    if server.rpc("list_books", query={}):
        print("The library has books already")
        return
    now = time.time_ns() // 1_000_000
    sent = {name: [] for name in ("positions", "spans", "annotations", "statuses", "words", "listened")}

    def shifted(day):
        return now - day * DAY

    for plan in PLAN["books"]:
        file = folder / f"books/{plan['id']}.epub"
        token = server.ask(f"uploads?name={quote(plan['title'])}.epub", file.read_bytes())["token"]
        added = server.rpc("add_books", paths=[token])[0]
        if added["error"]:
            raise SystemExit(f"{plan['title']}: {added['error']}")
        book = added["bookId"]
        series, number = plan.get("series", (None, None))
        patch = {"title": plan["title"], "tags": plan["tags"], "comments": f"<p>{plan['about']}</p>"}
        server.rpc("update_book", id=book, patch={**patch, **({"series": series, "seriesIndex": number} if series else {})})
        if "read" in plan:
            finished = plan["read"]
            sent["spans"] += spans(book, finished + 22, finished, 1.0, now)
            sent["statuses"].append({"book": book, "status": "read", "rating": plan["rating"], "at": shifted(finished)})
        elif "status" in plan:
            sent["statuses"].append({"book": book, "status": plan["status"], "at": now})
        if "at" in plan:
            epub = Epub(file)
            locator, fraction = epub.find(plan["at"])
            first, last = plan["days"]
            sent["spans"] += spans(book, first, last, fraction, now)
            sent["positions"].append({"book": book, "format": "EPUB", "at": shifted(last), "fraction": fraction, "locator": locator})
            sent["statuses"].append({"book": book, "status": "reading", "rating": plan.get("rating"), "at": shifted(first)})
            for count, mark in enumerate(plan["marks"]):
                locator, _ = epub.find(mark["text"])
                locator["text"]["highlight"] = mark["text"]
                made = shifted(first - 5 * count)
                stamp = datetime.fromtimestamp(made / 1000, timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")
                place = {"id": f"demo-mark-{book}-{count}", "book": book, "kind": "highlight", "locator": locator, "created": stamp, "updated": made}
                sent["annotations"].append({**place, "text": mark["text"], **{part: mark.get(part) for part in ("color", "chapter", "note")}})
        print(plan["title"], flush=True)

    server.rpc("audio_add_root", path=str((folder / "audiobooks").resolve()), inLibrary=False)
    server.job("audio_scan")
    books = {book["title"]: book for book in server.rpc("list_books", query={"scope": "all"})}
    for plan in PLAN["audiobooks"]:
        book = books[plan["title"]]
        length = book["audio"]["durationMs"]
        for step in range(4):
            seconds, at = 1500, shifted(plan["day"] + 9 - 3 * step)
            place = plan["heard"] * (step + 1) / 4
            heard = {"id": f"demo-{book['audiobookId']}-{step}", "audiobook": book["audiobookId"], "start": at - seconds * 1000, "at": at}
            sent["listened"].append({**heard, "seconds": seconds, "position": place * length, "fraction": place})
    for word, before, after in (
        ("panegyric", "This", "is for the benefit of Mr. Darcy"),
        ("countenance", "a pleasant", ", and easy, unaffected manners"),
        ("felicity", "a very good chance of", ""),
    ):
        looked = shifted(3)
        sent["words"].append({"word": word, "book": books["Pride and Prejudice"]["id"], "before": before, "after": after, "looked": looked, "due": now, "updated": looked})

    refused = server.rpc("sync", device=READER, sentAt=now, pull=False, **sent)["refused"]
    if refused:
        raise SystemExit(f"Refused: {refused}")
    server.rpc("set_reading_goals", goals={"secondsDay": 1800, "daysWeek": 5, "booksYear": 12})
    server.rpc("set_saved_searches", searches=[{"name": "Short stories", "query": 'tags:"short stories"'}, {"name": "For the children", "query": "tags:children"}])


if __name__ == "__main__":
    steps = {"fetch": fetch, "fill": fill}
    steps[sys.argv[1]](Path(sys.argv[2]), *sys.argv[3:])
