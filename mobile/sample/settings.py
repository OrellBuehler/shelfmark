import copy
import json
import time
from pathlib import Path

FOLDER = Path(__file__).parent
PAGE = "https://www.amazon.com/robots.txt"
LANDING = "https://www.audible.com/ap/maplanding"
FIREFOX = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0"
TITLES = {11: ("The Winter Ferry", "Marta Holst", "Ida Holm"), 12: ("A Lamp for the Harbour", "Jonas Reed", "Tom Reyes")}
STEPS = {
    "audible_sync": [
        {"phase": "library", "done": 2, "total": 0, "current": "Ann"},
        {"phase": "covers", "done": 1, "total": 2, "current": None},
    ],
    "audible_download": [
        {"phase": "license", "done": 0, "total": 0, "current": None},
        {"phase": "downloading", "done": 30, "total": 100, "current": None},
        {"phase": "decrypting", "done": 80, "total": 100, "current": None},
    ],
    "audio_scan": [
        {"phase": "walking", "done": 4, "total": 0, "current": None},
        {"phase": "reading", "done": 1, "total": 2, "current": None},
    ],
}


def answer(name):
    return json.loads((FOLDER / f"{name}.json").read_text())


class Settings:
    def __init__(self):
        now = time.time_ns() // 1_000_000
        self.users = answer("users")
        self.logins = [{**answer("logins")[0], "lastSeen": now}, {**answer("logins")[0], "id": "f" * 16, "current": False, "agent": FIREFOX}]
        self.audio = answer("audio")
        self.target = answer("target")
        self.audible = {**answer("audible"), "source": None, "accounts": []}
        self.owned = set()
        self.jobs = {}

    def connect(self):
        self.audible = {**answer("audible"), "titles": 14, "notDownloaded": len(TITLES), "lastSync": "2026-12-25T06:00:00Z"}

    def purchases(self, model):
        if not self.audible["source"]:
            return []
        return [
            {
                **copy.deepcopy(model),
                **{"id": -number, "audiobookId": number, "title": title, "sort": title, "authors": [author], "authorSort": author},
                "audio": {**model["audio"], "narrators": [narrator], "state": "present" if number in self.owned else "remote"},
            }
            for number, (title, author, narrator) in TITLES.items()
        ]

    def rest(self, method, path, body):
        what, _, key = path.removeprefix("/api/").partition("/")
        if what == "jobs" and method == "POST":
            self.jobs[len(self.jobs) + 1] = {"op": key, "args": body, "polls": 0}
            return {"id": len(self.jobs)}
        if what == "jobs":
            return self.step(int(key))
        if path == "/api/account/sessions":
            return self.logins
        if what == "account" and method == "DELETE":
            self.logins = [login for login in self.logins if not key.endswith(login["id"])]
        if path == "/api/account/password" and body["current"] != "correct horse":
            return {"error": "The current password is wrong"}
        if what == "users":
            return self.people(method, int(key or 0), body)
        return None

    def people(self, method, wanted, body):
        if method == "GET":
            return self.users
        if method == "POST":
            self.users.append({"id": len(self.users) + 1, "disabled": False, "created": 1798000000000, "hasPassword": True, **body})
            return self.users[-1]
        user = next(user for user in self.users if user["id"] == wanted)
        if method == "DELETE":
            self.users.remove(user)
        user.update(body or {})
        return user

    def step(self, number):
        job = self.jobs[number]
        steps = STEPS[job["op"]]
        job["polls"] += 1
        ids = job["args"].get("ids", [])
        if job.get("stopped"):
            event = {"event": "cancelled"}
        elif job["polls"] <= len(steps):
            event = {"event": "progress", "item": 1, "items": len(ids) or 1, **steps[job["polls"] - 1]}
            if ids:
                event["current"] = TITLES[ids[0]][0]
        else:
            event = {"event": "done", "result": self.end(job["op"], ids)}
        return {"id": number, "op": job["op"], "event": event}

    def end(self, op, ids):
        if op == "audible_download":
            self.owned.update(ids)
            self.audible["notDownloaded"] = len(TITLES) - len(self.owned)
            return {"done": len(ids), "failed": [], "cancelled": False, "throttled": False}
        if op == "audible_sync":
            self.audible["lastSync"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
            return {"accounts": 1, "titles": 14, "added": 2, "removed": 0, "failed": []}
        for root in self.audio["roots"]:
            root["lastScan"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        return answer("scan")["event"]["result"]

    def rpc(self, name, asked):
        if name == "job_cancel":
            self.jobs[asked["id"]]["stopped"] = True
        if name == "audio_status":
            return self.audio
        if name == "browse_dirs":
            if not asked.get("path"):
                return {"path": "", "parent": None, "dirs": [{"name": "/srv/media", "path": "/srv/media"}]}
            if asked["path"] == "/srv/media":
                return answer("directory")
            return {"path": asked["path"], "parent": "/srv/media", "dirs": []}
        if name == "audible_login_start":
            return {"id": "sample", "url": PAGE, "landing": LANDING}
        if name in ("audible_login_finish", "audible_disconnect", "audible_remove_account"):
            self.connect()
        if name in ("audible_disconnect", "audible_remove_account"):
            self.audible = {**self.audible, "source": None, "accounts": []}
        if name in ("audible_download_target", "audible_set_download_target"):
            return self.target
        if name.startswith("audible_"):
            return self.audible
        return self.folders(name, asked)

    def folders(self, name, asked):
        roots = self.audio["roots"]
        if name == "audio_add_root":
            path = asked.get("path") or "/srv/library/Audiobooks"
            new = {"id": len(roots) + 1, "path": path, "inLibrary": asked["inLibrary"], "managed": asked["inLibrary"]}
            roots.append({**roots[0], **new, "audiobooks": 0, "lastScan": None})
            return roots[-1]
        found = next((root for root in roots if root["id"] == asked.get("id")), None)
        if name == "audio_update_root":
            found.update(asked["patch"])
        if name == "audio_locate_root":
            found.update(path=asked["path"], available=True)
        if name == "audio_forget_missing":
            found["missing"] = 0
        if name == "audio_remove_root":
            roots.remove(found)
        return None
