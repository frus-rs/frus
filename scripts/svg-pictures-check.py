#!/usr/bin/env python3
"""SVG pictures drawn by frus, against the reference renderer, in a browser (milestone 974).

The desktop test `crates/frus-test/tests/svg.rs` draws each picture with frus and with resvg
and compares them. This does the same with frus running where the desktop test cannot: in a
browser (and, from a screenshot, anywhere else). The app in `scripts/svg-pictures/` lays the
pictures in a grid; this cuts a screenshot of it into cells and compares each with resvg's
picture, with the desktop test's tolerance: fewer than 2 % of the pixels may differ by more than
40 levels on a channel.

    pip install websocket-client pillow
    cd scripts/svg-pictures
    cargo run --release --features references --bin references -- <refs> [cell pixels]
    frus build web                      # the site, in <target>/frus-web/frus-svg-pictures/

    # in a browser (headless, scale 1, 160-pixel cells): Edge or Chrome, or Firefox
    python3 scripts/svg-pictures-check.py web <site dir> <refs>
    python3 scripts/svg-pictures-check.py firefox <site dir> <refs>
    # a screenshot taken elsewhere (a phone: see scripts/svg-pictures/README.md), its cells
    # <cell> pixels a side from (<x>, <y>):
    python3 scripts/svg-pictures-check.py png <screenshot.png> <refs> <cell> <x> <y>

Needs a browser with WebGPU or WebGL 2 for `web`; WEBGL=1 turns WebGPU off, to check WebGL 2. Set
BROWSER to its executable if it is not found. KEEP=<dir> keeps the screenshot and frus's cells.
"""
import functools, http.server, importlib.util, io, base64, os, subprocess, sys, tempfile, threading, time, urllib.request

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
COLUMNS = 6
NAMES = [
    "shapes", "strokes", "gradients", "groups", "masks", "blurs", "shadow-graph", "clip-shapes",
    "clip-transforms", "clip-bbox", "mask-groups", "pattern_user_space", "pattern_bounding_box",
    "pattern_overflow_stroke", "group_blend_modes", "blend_transfer", "morphology",
]
CELL = 160
SERVE_PORT = 8974

sys.stdout.reconfigure(encoding="utf-8")


def off_pixels(ours, theirs):
    """Pixels where a channel differs by more than 40 levels."""
    a, b = ours.convert("RGB").tobytes(), theirs.convert("RGB").tobytes()
    return sum(
        1 for k in range(0, len(a), 3)
        if abs(a[k] - b[k]) > 40 or abs(a[k + 1] - b[k + 1]) > 40 or abs(a[k + 2] - b[k + 2]) > 40
    )


def compare(shot, refs, cell, x0, y0, keep):
    """Cuts `shot` into cells and compares each with its reference. Returns the failures."""
    failures = []
    for i, name in enumerate(NAMES):
        x, y = x0 + (i % COLUMNS) * cell, y0 + (i // COLUMNS) * cell
        ours = shot.crop((x, y, x + cell, y + cell))
        theirs = Image.open(os.path.join(refs, f"{name}.png"))
        if theirs.size != (cell, cell):
            sys.exit(f"{name}.png is {theirs.size[0]} pixels a side, the cells {cell}: make the references at {cell}")
        off = off_pixels(ours, theirs)
        limit = cell * cell // 50
        ok = off <= limit
        print(f"  {'ok  ' if ok else 'FAIL'} {name}: {off} pixels differ (at most {limit})")
        if not ok or keep:
            ours.save(os.path.join(keep or tempfile.gettempdir(), f"{name}.frus.png"))
        if not ok:
            failures.append(name)
    return failures


def capture_web(site):
    spec = importlib.util.spec_from_file_location("a11y", os.path.join(HERE, "web-accessibility-check.py"))
    a11y = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(a11y)

    server = serve(site)
    profile = tempfile.mkdtemp(prefix="frus-svg-check-")
    width, height = COLUMNS * CELL + 40, 3 * CELL + 40
    subprocess.Popen([
        a11y.find_browser(), "--headless=new", f"--remote-debugging-port={a11y.PORT}",
        f"--user-data-dir={profile}", "--no-first-run", "--enable-unsafe-webgpu",
        "--enable-features=Vulkan,WebGPU", "--ignore-gpu-blocklist",
        f"--window-size={width},{height}", *a11y.FOREGROUND, "about:blank",
    ], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(50):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{a11y.PORT}/json", timeout=2)
                break
            except Exception:
                time.sleep(0.2)
        p = a11y.open_at("about:blank")
        p.call("Emulation.setDeviceMetricsOverride", width=width, height=height, deviceScaleFactor=1, mobile=False)
        if os.environ.get("WEBGL"):
            # A browser without WebGPU, as far as the page can tell: the application draws
            # through WebGL 2. (Turning WebGPU off by a switch is not honoured by every build.)
            p.call("Page.addScriptToEvaluateOnNewDocument",
                   source="Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });")
        p.call("Page.navigate", url=f"http://127.0.0.1:{SERVE_PORT}/index.html")
        # The pictures are drawn once the status over the canvas is hidden; then a few frames.
        end = time.time() + 60
        while time.time() < end and not p.js("!!document.getElementById('status')?.hidden"):
            p.wait(0.5)
        p.wait(3)
        status = p.js("document.getElementById('status')?.hidden ? '' : document.getElementById('message')?.textContent")
        if status:
            sys.exit(f"the page did not start: {status}")
        # A canvas drawn through WebGPU gives no WebGL 2 context; one drawn through WebGL 2 gives
        # the one it has.
        backend = p.js("document.querySelector('canvas').getContext('webgl2') ? 'drawn through WebGL 2' : 'drawn through WebGPU'")
        agent = p.js("navigator.userAgent")
        print(f"{agent}\n{backend}")
        shot = p.call("Page.captureScreenshot", format="png")["data"]
        return Image.open(io.BytesIO(base64.b64decode(shot)))
    finally:
        a11y.close_browser()
        server.shutdown()


def serve(site):
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=site)
    handler.log_message = lambda *args: None
    server = http.server.ThreadingHTTPServer(("127.0.0.1", SERVE_PORT), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def capture_firefox(site):
    """The page in headless Firefox, read over WebDriver BiDi, at scale 1."""
    spec = importlib.util.spec_from_file_location("findbar", os.path.join(HERE, "web-find-bar-check.py"))
    findbar = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(findbar)
    exe = next((p for p in findbar.BROWSERS["firefox"] if os.path.exists(p)), None) or os.environ.get("FIREFOX")
    if not exe:
        sys.exit("Firefox is not installed: set FIREFOX")
    server = serve(site)
    profile = tempfile.mkdtemp(prefix="frus-svg-check-firefox-")
    with open(os.path.join(profile, "user.js"), "w") as f:
        for pref in ['"browser.shell.checkDefaultBrowser", false', '"datareporting.policy.dataSubmissionEnabled", false',
                     '"toolkit.telemetry.reportingpolicy.firstRun", false', '"dom.webgpu.enabled", true']:
            f.write(f"user_pref({pref});\n")
    width, height = COLUMNS * CELL + 40, 3 * CELL + 40
    browser = subprocess.Popen([exe, "-headless", "-profile", profile, "-no-remote", "-new-instance",
                                "--remote-debugging-port", str(findbar.PORT)],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        page = findbar.Bidi()
        # A tab of its own: the first context a headless Firefox lists may be its hidden window.
        page.context = page.call("browsingContext.create", type="tab")["context"]
        page.call("browsingContext.setViewport", context=page.context,
                  viewport={"width": width, "height": height}, devicePixelRatio=1)
        page.call("browsingContext.navigate", context=page.context,
                  url=f"http://127.0.0.1:{SERVE_PORT}/index.html", wait="complete")
        hidden = findbar.until(page, "!!document.getElementById('status')?.hidden", 60)
        time.sleep(3)
        if not hidden:
            message = page.js("document.getElementById('message')?.textContent")
            sys.exit(f"the page did not start: {message}")
        print(page.js("navigator.userAgent"))
        print(page.js("document.querySelector('canvas').getContext('webgl2') ? 'drawn through WebGL 2' : 'drawn through WebGPU'"))
        shot = page.call("browsingContext.captureScreenshot", context=page.context)["data"]
        try:
            page.call("browser.close")
        except Exception:
            pass
        return Image.open(io.BytesIO(base64.b64decode(shot)))
    finally:
        server.shutdown()
        try:
            browser.wait(10)
        except subprocess.TimeoutExpired:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(browser.pid)], capture_output=True)


def main():
    if len(sys.argv) < 4 or sys.argv[1] not in ("web", "firefox", "png"):
        sys.exit(__doc__)
    keep = os.environ.get("KEEP")
    if keep:
        os.makedirs(keep, exist_ok=True)
    if sys.argv[1] in ("web", "firefox"):
        shot = (capture_web if sys.argv[1] == "web" else capture_firefox)(sys.argv[2])
        if keep:
            shot.save(os.path.join(keep, "page.png"))
        failures = compare(shot, sys.argv[3], CELL, 0, 0, keep)
    else:
        cell, x, y = (int(v) for v in sys.argv[4:7])
        failures = compare(Image.open(sys.argv[2]), sys.argv[3], cell, x, y, keep)
    print("all agree" if not failures else f"{len(failures)} differ: {', '.join(failures)}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
