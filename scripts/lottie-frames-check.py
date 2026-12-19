#!/usr/bin/env python3
"""Lottie animations drawn by frus, against the reference player (milestones 975 and 980).

The app in `scripts/lottie-frames/` draws each animation of a folder at four frames (its first,
a third of the way, two thirds, its last), a row of 160-pixel cells for each. Its page
`reference.html` lays out the same frames with the reference player, lottie-web, in its SVG
renderer. This opens both in the same headless browser at scale 1 and compares them cell by
cell: fewer than 2 % of a cell's pixels may differ by more than 40 levels on a channel, the
tolerance of the SVG checks.

The animations are other people's files and lottie-web is not kept here: give a folder of
`.json` animations (lottie-android's snapshot assets, Apache-2.0, are a good source) and the
player's `lottie.min.js` (the `lottie-web` package on npm, MIT).

    pip install websocket-client pillow
    cd scripts/lottie-frames
    LOTTIE_SAMPLES=<folder> frus build web    # the site, in <target>/frus-web/frus-lottie-frames/
    cd ../..
    python3 scripts/lottie-frames-check.py <site dir> <folder> <lottie.min.js>

WEBGL=1 hides WebGPU from the frus page, so it draws through WebGL 2. KEEP=<dir> keeps both
screenshots and the cells that differ. Set BROWSER to Edge's or Chrome's executable if it is not
found.

On a phone, the app prints where its cells are ("cells 153 pixels a side from (0, 102)"). Take
a screenshot of the grid and compare it with the reference player laid out at that cell size:

    python3 scripts/lottie-frames-check.py phone <screenshot.png> <cell> <top> <folder> <lottie.min.js>
"""
import base64, functools, http.server, importlib.util, io, json, os, shutil, subprocess, sys, tempfile, threading, time, urllib.request

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
CELL = 160
MOMENTS = 4
SERVE_PORT = 8975

sys.stdout.reconfigure(encoding="utf-8")


def off_pixels(ours, theirs):
    """Pixels where a channel differs by more than 40 levels."""
    a, b = ours.convert("RGB").tobytes(), theirs.convert("RGB").tobytes()
    return sum(
        1 for k in range(0, len(a), 3)
        if abs(a[k] - b[k]) > 40 or abs(a[k + 1] - b[k + 1]) > 40 or abs(a[k + 2] - b[k + 2]) > 40
    )


def site_with_samples(site, samples, player):
    """A copy of the site with the animations, their names in order, and the player."""
    root = tempfile.mkdtemp(prefix="frus-lottie-frames-")
    shutil.copytree(site, root, dirs_exist_ok=True)
    names = sorted(n for n in os.listdir(samples) if n.endswith(".json"))
    os.makedirs(os.path.join(root, "samples"))
    for name in names:
        shutil.copy(os.path.join(samples, name), os.path.join(root, "samples", name))
    with open(os.path.join(root, "samples.json"), "w", encoding="utf-8") as f:
        json.dump(names, f)
    shutil.copy(player, os.path.join(root, "lottie.min.js"))
    return root, names


def capture(root, rows, pages, cell=CELL):
    """Screenshots of `pages` (names in `root`), the grid's cells `cell` pixels a side."""
    spec = importlib.util.spec_from_file_location("a11y", os.path.join(HERE, "web-accessibility-check.py"))
    a11y = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(a11y)

    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=root)
    handler.log_message = lambda *args: None
    server = http.server.ThreadingHTTPServer(("127.0.0.1", SERVE_PORT), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()

    width, height = MOMENTS * cell + 40, rows * cell + 40
    profile = tempfile.mkdtemp(prefix="frus-lottie-check-")
    subprocess.Popen([
        a11y.find_browser(), "--headless=new", f"--remote-debugging-port={a11y.PORT}",
        f"--user-data-dir={profile}", "--no-first-run", "--enable-unsafe-webgpu",
        "--enable-features=Vulkan,WebGPU", "--ignore-gpu-blocklist", f"--window-size={width},{height}",
        *a11y.FOREGROUND, "about:blank",
    ], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    shots = {}
    try:
        for _ in range(50):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{a11y.PORT}/json", timeout=2)
                break
            except Exception:
                time.sleep(0.2)
        readiness = {"index.html": "!!document.getElementById('status')?.hidden",
                     "reference.html": "window.framesReady || window.framesError"}
        for page_name in pages:
            ready = readiness[page_name]
            p = a11y.open_at("about:blank")
            p.call("Emulation.setDeviceMetricsOverride", width=width, height=height, deviceScaleFactor=1, mobile=False)
            if page_name == "index.html" and os.environ.get("WEBGL"):
                p.call("Page.addScriptToEvaluateOnNewDocument",
                       source="Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });")
            query = f"?cell={cell}" if page_name == "reference.html" else ""
            p.call("Page.navigate", url=f"http://127.0.0.1:{SERVE_PORT}/{page_name}{query}")
            end = time.time() + 60
            while time.time() < end and not p.js(ready):
                p.wait(0.5)
            p.wait(3)
            if page_name == "index.html":
                status = p.js("document.getElementById('status')?.hidden ? '' : document.getElementById('message')?.textContent")
                if status:
                    sys.exit(f"the frus page did not start: {status}")
                print(p.js("navigator.userAgent"))
                print("frus:", p.js("document.querySelector('canvas').getContext('webgl2') ? 'drawn through WebGL 2' : 'drawn through WebGPU'"))
            else:
                error = p.js("window.framesError")
                if error or not p.js("window.framesReady"):
                    sys.exit(f"the reference page did not draw: {error}")
                print("reference: lottie-web", p.js("lottie.version"), "(SVG renderer)")
            data = p.call("Page.captureScreenshot", format="png")["data"]
            shots[page_name] = Image.open(io.BytesIO(base64.b64decode(data))).convert("RGB")
        return shots
    finally:
        a11y.close_browser()
        server.shutdown()


def main():
    if len(sys.argv) == 7 and sys.argv[1] == "phone":
        shot, cell, top, samples, player = sys.argv[2:7]
        cell, top = int(cell), int(top)
        root, names = site_with_samples(os.path.join(HERE, "lottie-frames", "web"), samples, player)
        theirs = capture(root, len(names), ["reference.html"], cell)["reference.html"]
        ours = Image.open(shot).convert("RGB")
        ours = ours.crop((0, top, ours.width, ours.height))
    elif len(sys.argv) == 4:
        site, samples, player = sys.argv[1:4]
        cell = CELL
        root, names = site_with_samples(site, samples, player)
        shots = capture(root, len(names), ["index.html", "reference.html"])
        ours, theirs = shots["index.html"], shots["reference.html"]
    else:
        sys.exit(__doc__)
    keep = os.environ.get("KEEP")
    if keep:
        os.makedirs(keep, exist_ok=True)
        ours.save(os.path.join(keep, "frus.png"))
        theirs.save(os.path.join(keep, "reference.png"))
    limit = cell * cell // 50
    failures = []
    for row, name in enumerate(names):
        counts = []
        for k in range(MOMENTS):
            box = (k * cell, row * cell, (k + 1) * cell, (row + 1) * cell)
            off = off_pixels(ours.crop(box), theirs.crop(box))
            counts.append(off)
            if off > limit:
                failures.append(f"{name} @{k}")
                if keep:
                    stem = os.path.join(keep, f"{os.path.splitext(name)[0]}.{k}")
                    ours.crop(box).save(stem + ".frus.png")
                    theirs.crop(box).save(stem + ".reference.png")
        ok = all(c <= limit for c in counts)
        print(f"  {'ok  ' if ok else 'FAIL'} {name}: {', '.join(map(str, counts))} pixels differ (at most {limit} each)")
    shutil.rmtree(root, ignore_errors=True)
    print("all agree" if not failures else f"{len(failures)} cells differ: {', '.join(failures)}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
