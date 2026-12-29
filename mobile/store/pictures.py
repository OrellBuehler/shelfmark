import json
import os
import shutil
import subprocess
import sys
import tempfile
from html import escape
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
FONTS = REPO / "node_modules"
WIDTH, HEIGHT = 1320, 2868
PANELS = [
    ("library", "Your own library,<br>in your pocket"),
    ("page", "Nothing between<br>you and the page"),
    ("player", "Listen on where<br>you stopped"),
    ("home", "Go on reading<br>on any device"),
    ("highlights", "Keep the lines<br>you love"),
    ("page-dark", "Easy on the eyes<br>at night"),
    ("insights-week", "See your reading<br>add up"),
]
NIGHT = {"page-dark"}
SPINES = [
    ("Pride and Prejudice", "#22325c", "#e9d9a6", 1.0),
    ("Dracula", "#e8c93a", "#b3261b", 0.9),
    ("Peter Pan", "#3f6b35", "#ecd79a", 0.78),
    ("The Hound of the Baskervilles", "#a8201f", "#f3dfa8", 0.97),
    ("Emma", "#d9b9b0", "#5b2436", 0.72),
    ("Little Women", "#5d3a22", "#e6c98a", 0.86),
    ("A Study in Scarlet", "#efe5cf", "#b3382c", 0.92),
    ("Frankenstein", "#2b3b36", "#c9d8a8", 0.83),
    ("The Time Machine", "#b7a184", "#4a3b2a", 0.75),
    ("The Secret Garden", "#14522a", "#e4c86e", 0.95),
    ("Jane Eyre", "#6d2a49", "#f0d6b0", 0.8),
    ("Around the World in Eighty Days", "#1f7a55", "#f1e2b0", 1.0),
    ("The Adventures of Sherlock Holmes", "#2c6a9c", "#efe3bd", 1.04),
    ("The Odyssey", "#e6dcc2", "#1f3a5f", 0.88),
    ("The Wonderful Wizard of Oz", "#c9c3a4", "#8e2323", 0.9),
    ("Walden", "#4d5232", "#e8d8a0", 0.7),
    ("Treasure Island", "#e0a63c", "#2b221a", 0.85),
    ("Great Expectations", "#33302c", "#d9c79a", 0.98),
    ("The Wind in the Willows", "#16393a", "#d9b866", 0.93),
    ("Moby Dick", "#7fa3b5", "#152a38", 0.8),
    ("The Call of the Wild", "#b2552c", "#f6e3b4", 0.89),
    ("The Jungle Book", "#5f6340", "#eadcae", 0.76),
    ("Anne of Green Gables", "#93573f", "#f3dcb2", 0.96),
    ("Wuthering Heights", "#44506b", "#dfe3ea", 1.02),
]
STYLE = """
@font-face { font-family: Onest; font-weight: 100 900; src: url(FONTS/@fontsource-variable/onest/files/onest-latin-wght-normal.woff2) }
@font-face { font-family: Spine; font-weight: 600; src: url(FONTS/@fontsource/noto-serif/files/noto-serif-latin-600-normal.woff2) }
* { margin: 0; box-sizing: border-box }
html, body { width: 100%; height: 100%; overflow: hidden }
body { position: relative; font-family: Onest; background: #0d5e42 }
body.night { background: #0a1712 }
h1 { position: absolute; left: 0; right: 0; text-align: center; color: #f4faf6; font-weight: 700; letter-spacing: -0.025em; line-height: 1.08 }
.board { position: absolute; left: 0; right: 0; bottom: 0; background: linear-gradient(#e9dcc3, #d8c8a9) }
.board::after { content: ''; position: absolute; left: 0; right: 0; top: 100%; height: 40px }
.spine { position: absolute; border-radius: 10px 10px 3px 3px; display: flex; align-items: center; justify-content: center; box-shadow: inset 14px 0 18px -10px rgb(255 255 255 / 0.28), inset -16px 0 20px -10px rgb(0 0 0 / 0.38) }
.spine::before, .spine::after { content: ''; position: absolute; left: 0; right: 0; height: 14px; border-top: 4px solid; border-bottom: 4px solid; opacity: 0.8 }
.spine::before { top: 7% }
.spine::after { bottom: 7% }
.spine span { writing-mode: vertical-rl; font-family: Spine; font-weight: 600; white-space: nowrap }
.night .spine, .night .board { filter: brightness(0.38) saturate(0.8) }
.phone { position: absolute; background: #0b0f0d; box-shadow: 0 0 0 3px #3b4540, 0 0 70px rgb(0 0 0 / 0.35) }
.phone img { display: block; width: 100% }
"""


def spine(number, left, bottom, tallest):
    title, color, ink, share = SPINES[number % len(SPINES)]
    tall = int(tallest * share)
    wide = int(tallest * (0.07 + number * 7 % 5 * 0.008))
    size = int(min(wide * 0.44, tall * 0.76 / (len(title) * 0.53)))
    style = f"left:{left}px;bottom:{bottom}px;width:{wide}px;height:{tall}px;background:{color};color:{ink};font-size:{size}px"
    return wide, f'<div class="spine" style="{style}"><span>{escape(title)}</span></div>'


def row(start, first, last, bottom, tallest, number=0):
    found, left = [], start
    while left < last:
        wide, html = spine(number, left - first, bottom, tallest)
        if left + wide > first:
            found.append(html)
        left += wide + 4
        number += 1
    return "".join(found)


def phone(screen, left, bottom, width):
    frame, corner = width * 0.026, width * 0.155
    outer = f"left:{left}px;bottom:{bottom}px;width:{width}px;padding:{frame}px;border-radius:{corner}px"
    return f'<div class="phone" style="{outer}"><img src="{screen.as_uri()}" style="border-radius:{corner - frame}px"></div>'


def page(body, night=False):
    style = STYLE.replace("FONTS", FONTS.as_uri())
    return f'<!doctype html><meta charset="utf-8"><style>{style}</style><body class="{"night" if night else ""}">{body}'


def panel(count, name, words, screens):
    board = 74
    head = f'<h1 style="top:132px;font-size:136px">{words}</h1>'
    shelf = f'<div class="board" style="height:{board}px"></div>'
    books = row(-40, count * WIDTH, (count + 1) * WIDTH, board, 1420)
    return page(head + books + shelf + phone(screens[name], 130, board, WIDTH - 260), name in NIGHT)


def header(screens):
    board = 130
    shelf = f'<div class="board" style="height:{board}px"></div>'
    wide = 600
    left = (3840 - wide) // 2
    before = row(-50, 0, left - 60, board, 1180)
    after = row(left + wide + 4, 0, 3840, board, 1180, 16)
    return page(before + after + shelf + phone(screens["library"], left, board, wide))


def search(screens):
    board = 120
    shelf = f'<div class="board" style="height:{board}px"></div>'
    head = '<h1 style="left:836px;right:auto;top:690px;text-align:left;font-size:212px">Your own<br>library, in<br>your pocket</h1>'
    return page(head + row(-50, 0, 3840, board, 880) + shelf + phone(screens["library"], 2080, board, 940))


def render(chrome, html, width, height, file, folder):
    source = folder / f"{file.stem}.html"
    source.write_text(html)
    flags = ["--headless", "--no-sandbox", "--hide-scrollbars", "--allow-file-access-from-files", "--force-device-scale-factor=1", "--virtual-time-budget=5000"]
    subprocess.run([chrome, *flags, f"--window-size={width},{height}", f"--screenshot={file}", source.as_uri()], check=True, capture_output=True)
    subprocess.run([shutil.which("magick") or "convert", file, "-background", "#0d5e42", "-alpha", "remove", "-alpha", "off", "-define", "png:color-type=2", file], check=True)
    print(file.name)


def main(taken, out):
    chrome = os.environ.get("CHROME") or shutil.which("google-chrome") or shutil.which("chromium")
    screens = {}
    for test in json.loads((taken / "manifest.json").read_text()):
        for shot in test["attachments"]:
            name = shot["suggestedHumanReadableName"].split("_")[0]
            if name.startswith("store-"):
                screens[name.removeprefix("store-")] = (taken / shot["exportedFileName"]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        for count, (name, words) in enumerate(PANELS):
            render(chrome, panel(count, name, words, screens), WIDTH, HEIGHT, out / f"{count + 1}-{name}.png", folder)
        render(chrome, header(screens), 3840, 1646, out / "header.png", folder)
        render(chrome, search(screens), 3840, 2560, out / "search.png", folder)


main(Path(sys.argv[1]), Path(sys.argv[2]).resolve())
