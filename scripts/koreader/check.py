#!/usr/bin/env python3
import argparse
import concurrent.futures
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PLUGIN = ROOT / "crates/server/kindle/shelfmark.koplugin"
PREVIOUS = {"update": None, "update_from_4": 5}
MARKER = ".koreader-check"
SEED_SECONDS = 180
SCENARIO_SECONDS = 600
LOG_TAIL = 40
LOG_ERROR = re.compile(
    r"\.lua:\d+: "
    r"|stack traceback"
    r"|attempt to (index|call|compare|concatenate|perform|yield)"
    r"|Error when loading"
    r"|Failed to initialize"
    r"|^\d\d/\d\d/\d\d-\d\d:\d\d:\d\d ERROR "
    r"|^\./luajit:"
    r"|Shelfmark: .* answered 5\d\d"
)


class Setup(Exception):
    pass


def scenario_names():
    return sorted(p.stem for p in (HERE / "scenarios").glob("*.lua") if p.stem != "lib")


def host_ubuntu():
    release = {}
    for line in Path("/etc/os-release").read_text().splitlines():
        key, _, value = line.partition("=")
        release[key] = value.strip('"')
    if release.get("ID") != "ubuntu" or "VERSION_ID" not in release:
        raise Setup("the host is not Ubuntu; name the image's version with --ubuntu")
    return release["VERSION_ID"]


def koreader_root(path):
    for candidate in (path, path / "lib/koreader"):
        if (candidate / "reader.lua").is_file():
            return candidate.resolve()
    raise Setup(f"no KOReader in {path}")


def prepare_output(out):
    if out.exists() and any(out.iterdir()) and not (out / MARKER).exists():
        raise Setup(f"{out} is not empty and was not made by this check")
    out.mkdir(parents=True, exist_ok=True)
    (out / MARKER).touch()


def build_image(ubuntu):
    tag = f"shelfmark-koreader-check:{ubuntu}"
    command = ["docker", "build", "--quiet", "--build-arg", f"UBUNTU={ubuntu}", "--tag", tag, "-"]
    built = subprocess.run(command, input=(HERE / "Dockerfile").read_bytes(), capture_output=True)
    if built.returncode:
        raise Setup("could not build the image:\n" + built.stderr.decode(errors="replace"))
    return tag


def git(*args):
    found = subprocess.run(["git", "-C", str(ROOT), *args], capture_output=True)
    if found.returncode:
        raise Setup(f"git {args[0]} failed: {found.stderr.decode(errors='replace').strip()}")
    return found.stdout


def plugin_version(meta):
    found = re.search(rb"version\s*=\s*(\d+)", meta)
    if not found:
        raise Setup("_meta.lua names no version")
    return int(found.group(1))


def previous_plugin(plugin, target, below):
    folder = PLUGIN.relative_to(ROOT).as_posix()
    current = below or plugin_version((plugin / "_meta.lua").read_bytes())
    introduced = None
    for commit in git("log", "--first-parent", "--format=%H", "--", f"{folder}/_meta.lua").decode().split():
        if plugin_version(git("show", f"{commit}:{folder}/_meta.lua")) < current:
            break
        introduced = commit
    revision = f"{introduced}~1" if introduced else "HEAD"
    try:
        names = git("ls-tree", "--name-only", revision, f"{folder}/").decode().split()
        version = plugin_version(git("show", f"{revision}:{folder}/_meta.lua"))
    except Setup as err:
        raise Setup(f"no earlier plugin in the git history; a full clone is needed (fetch-depth: 0). {err}")
    if version >= current:
        raise Setup(f"the plugin at {revision} is not older than version {current}")
    target.mkdir(parents=True)
    for name in names:
        (target / Path(name).name).write_bytes(git("show", f"{revision}:{name}"))
    return version


class Containers:
    def __init__(self, image, server, koreader, plugin, previous):
        self.image = image
        self.mounts = [
            (HERE, "/check"),
            (koreader, "/koreader"),
            (server, "/server-bin"),
            (plugin, "/plugin"),
        ]
        self.previous = previous
        self.running = set()

    def run(self, label, directory, args, limit):
        name = f"koreader-check-{os.getpid()}-{label}"
        command = [
            "docker", "run", "--rm", "--init", "--name", name,
            "--network", "none",
            "--user", f"{os.getuid()}:{os.getgid()}",
            "--cap-drop", "ALL",
            "--security-opt", "no-new-privileges",
            "--memory", "2g",
            "--pids-limit", "512",
            "--volume", f"{directory}:/run-dir",
        ]
        mounts = self.mounts
        if label in self.previous:
            mounts = mounts + [(self.previous[label], "/previous")]
        for source, target in mounts:
            command += ["--volume", f"{source}:{target}:ro"]
        command += [self.image, "python3", "-I", "/check/inside.py", *args]
        self.running.add(name)
        try:
            return subprocess.run(command, capture_output=True, text=True, errors="replace", timeout=limit)
        except subprocess.TimeoutExpired:
            self.kill(name)
            return None
        finally:
            self.running.discard(name)

    def kill(self, name):
        subprocess.run(["docker", "kill", name], capture_output=True)

    def kill_all(self):
        for name in list(self.running):
            self.kill(name)


def read_lines(path):
    return path.read_text(errors="replace").splitlines() if path.exists() else []


def log_entries(lines):
    entry = []
    for line in lines:
        if entry and line.startswith(("\t", "stack traceback:")):
            entry.append(line)
            continue
        if entry:
            yield entry
        entry = [line]
    if entry:
        yield entry


def judge(directory, outcome):
    problems = []
    if outcome is None:
        problems.append(f"still running after {SCENARIO_SECONDS} s, stopped")
    elif outcome.returncode:
        tail = (outcome.stderr + outcome.stdout).strip().splitlines()[-LOG_TAIL:]
        problems.append(f"the container exited with {outcome.returncode}:")
        problems += tail
    try:
        result = json.loads((directory / "result.json").read_text())
    except (OSError, ValueError):
        return problems + ["the scenario did not finish"], 0
    phases = 0
    for line in read_lines(directory / "out-1.txt"):
        if line.startswith("PHASES "):
            phases = int(line.split()[1])
    if not phases:
        problems.append("the scenario never started")
    passed = 0
    for number in range(1, max(phases, len(result.get("codes", [])), 1) + 1):
        lines = read_lines(directory / f"out-{number}.txt")
        problems += [line for line in lines if line.startswith(("FAIL", "ERROR"))]
        count = sum(line.startswith("PASS") for line in lines)
        passed += count
        codes = result.get("codes", [])
        if number > len(codes):
            problems.append(f"phase {number} did not run")
            continue
        if codes[number - 1] == 124:
            problems.append(f"phase {number}: KOReader did not finish in time and was stopped")
        elif codes[number - 1] != 0:
            problems.append(f"phase {number}: KOReader exited with {codes[number - 1]}")
        if f"DONE {number}" not in lines:
            problems.append(f"phase {number} did not reach its end")
        elif not count:
            problems.append(f"phase {number} checked nothing")
        expected = [line[7:] for line in lines if line.startswith("EXPECT ")]
        for entry in log_entries(read_lines(directory / f"ko-{number}.log")):
            if not any(text in entry[0] for text in expected):
                problems += [f"KOReader log {number}: {line}" for line in entry if LOG_ERROR.search(line)]
    if not result.get("server_alive"):
        problems.append("the server stopped during the scenario")
    for name in ("server.err", "server.log"):
        problems += [f"{name}: {line}" for line in read_lines(directory / name) if "panicked" in line]
    return problems, passed


def details(directory, problems):
    outs = sorted(directory.glob("out-*.txt"))
    shown = read_lines(outs[-1])[-60:] if outs else []
    others = [problem for problem in problems if problem not in shown]
    lines = ["  " + problem for problem in others[:30]]
    if len(others) > 30:
        lines.append(f"  … and {len(others) - 30} more")
    if outs:
        lines.append(f"  --- output of {outs[-1].name}")
        lines += ["  " + line for line in shown]
    logs = sorted(directory.glob("ko-*.log"))
    if logs:
        lines.append(f"  --- end of {logs[-1].name}")
        lines += ["  " + line[:400] for line in read_lines(logs[-1])[-LOG_TAIL:]]
    lines.append(f"  --- logs and screenshots: {directory}")
    return "\n".join(lines)


def run_scenario(containers, out, name):
    directory = out / name
    shutil.rmtree(directory, ignore_errors=True)
    shutil.copytree(out / "seed", directory)
    args = ["run", name]
    if name in PREVIOUS:
        args += ["--plugin", "/previous"]
    started = time.monotonic()
    outcome = containers.run(name, directory, args, SCENARIO_SECONDS)
    problems, passed = judge(directory, outcome)
    return name, problems, passed, time.monotonic() - started


def check(args):
    known = scenario_names()
    names = args.scenarios or known
    unknown = [name for name in names if name not in known]
    if unknown:
        raise Setup(f"no such scenario: {', '.join(unknown)}; there are {', '.join(known)}")
    server = args.server.resolve()
    if not server.is_file() or not os.access(server, os.X_OK):
        raise Setup(f"no server binary at {server}")
    koreader = koreader_root(args.koreader)
    plugin = args.plugin.resolve()
    if not (plugin / "main.lua").is_file():
        raise Setup(f"no plugin in {plugin}")
    out = args.out.resolve()
    prepare_output(out)
    for stale in ("seed", "previous"):
        shutil.rmtree(out / stale, ignore_errors=True)
    previous = {}
    for name, below in PREVIOUS.items():
        if name in names:
            previous[name] = out / "previous" / name
            print(f"previous plugin for {name}: version {previous_plugin(plugin, previous[name], below)}", flush=True)
    revision = koreader / "git-rev"
    version = revision.read_text().strip() if revision.is_file() else "unknown"
    image = build_image(args.ubuntu or host_ubuntu())
    containers = Containers(image, server, koreader, plugin, previous)
    print(f"KOReader {version}, {len(names)} scenario(s), {args.jobs} at a time", flush=True)
    started = time.monotonic()
    failures = {}
    rows = []
    try:
        (out / "seed").mkdir()
        outcome = containers.run("seed", out / "seed", ["seed"], SEED_SECONDS)
        if outcome is None or outcome.returncode:
            raise Setup("could not seed the library:\n" + ("timed out" if outcome is None else outcome.stderr + outcome.stdout))
        with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
            tasks = [pool.submit(run_scenario, containers, out, name) for name in names]
            try:
                for task in concurrent.futures.as_completed(tasks):
                    name, problems, passed, seconds = task.result()
                    word = "FAIL" if problems else "ok"
                    print(f"{word:4} {name} ({passed} checks, {seconds:.0f} s)", flush=True)
                    rows.append((name, word, passed, seconds))
                    if problems:
                        failures[name] = details(out / name, problems)
                        print(failures[name], flush=True)
            except BaseException:
                for task in tasks:
                    task.cancel()
                containers.kill_all()
                raise
    finally:
        containers.kill_all()
    total = time.monotonic() - started
    print(f"{len(rows) - len(failures)} of {len(names)} passed in {total:.0f} s", flush=True)
    if args.report:
        write_report(args.report, version, rows, failures)
    return 1 if failures or len(rows) != len(names) else 0


def write_report(path, version, rows, failures):
    lines = [f"KOReader {version}", "", "| scenario | result | checks | seconds |", "| --- | --- | --- | --- |"]
    lines += [f"| {name} | {word} | {passed} | {seconds:.0f} |" for name, word, passed, seconds in sorted(rows)]
    for name, text in sorted(failures.items()):
        lines += ["", f"### {name}", "", "````", "\n".join(text.splitlines()[:40]), "````"]
    path.write_text("\n".join(lines) + "\n")


def main():
    parser = argparse.ArgumentParser(description="Runs the KOReader plugin in real KOReader inside Docker.")
    parser.add_argument("scenarios", nargs="*", help="scenarios to run; all of them if none is named")
    parser.add_argument("--server", type=Path, help="shelfmark-server binary")
    parser.add_argument("--koreader", type=Path, help="unpacked KOReader for Linux x86_64")
    parser.add_argument("--plugin", type=Path, default=PLUGIN, help="plugin folder to check")
    parser.add_argument("--out", type=Path, default=ROOT / "target/koreader-check", help="logs and screenshots")
    parser.add_argument("--jobs", type=int, default=max(1, min(4, os.cpu_count() or 1)))
    parser.add_argument("--ubuntu", help="version of the image's base, the host's if not given")
    parser.add_argument("--report", type=Path, help="write a summary in Markdown")
    parser.add_argument("--list", action="store_true", help="name the scenarios and stop")
    args = parser.parse_args()
    if args.list:
        print("\n".join(scenario_names()))
        return 0
    if not args.server or not args.koreader:
        parser.error("--server and --koreader are needed")
    try:
        return check(args)
    except Setup as err:
        print(f"koreader check: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
