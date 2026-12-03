"""Verification campaign (task 0017): every feature on every browser, on the real machine.

For one Chromium browser:
  1. the browser must not run from its own executable (non-daily browsers are closed here; for a
     daily browser the run stops);
  2. backup: the vendor's policy keys (reg export), state.json and the features already applied
     (`browser-forge export`), so the person's own state can be put back exactly;
  3. a throwaway profile (--user-data-dir) is started once, so it has a Preferences file;
  4. batch A (every feature that does not conflict with another: the Fortress preset and the
     rest) is applied with `browser-forge apply --profile-dir <throwaway>`;
  5. the browser runs headless on the throwaway profile: chrome://policy (what the browser loaded,
     with errors), prefs-internals, the new tab page and the extensions page are saved;
  6. everything is reverted, the person's own features are re-applied from the export, and the
     registry is compared with the backup byte for byte;
  7. batch B (the features that conflict with batch A) the same way.
No real profile is ever opened. Browser Forge does every write; this script only reads, starts
browsers and compares.

  python tools/verify/verify.py chromium edge [--work C:\\dev\\verify-work]
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guard  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
BU = ROOT / "target" / "debug" / "browser-forge.exe"
STATE = Path(os.environ["LOCALAPPDATA"]) / "browser-forge" / "state.json"
HOME = os.environ["USERPROFILE"]

CHROMIUM = {
    "edge": {
        "exe": r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        "scheme": "edge",
        "keys": [r"HKLM\SOFTWARE\Policies\Microsoft\Edge", r"HKCU\SOFTWARE\Policies\Microsoft\Edge"],
        "daily": False,
    },
    "chrome": {
        "exe": r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        "scheme": "chrome",
        "keys": [r"HKLM\SOFTWARE\Policies\Google\Chrome", r"HKCU\SOFTWARE\Policies\Google\Chrome"],
        "daily": True,
    },
    "brave": {
        "exe": HOME + r"\AppData\Local\BraveSoftware\Brave-Browser\Application\brave.exe",
        "scheme": "brave",
        "keys": [r"HKLM\SOFTWARE\Policies\BraveSoftware\Brave", r"HKCU\SOFTWARE\Policies\BraveSoftware\Brave"],
        "daily": False,
    },
    "chromium": {
        "exe": HOME + r"\AppData\Local\Chromium\Application\chrome.exe",
        "scheme": "chrome",
        "keys": [r"HKLM\SOFTWARE\Policies\Chromium", r"HKCU\SOFTWARE\Policies\Chromium"],
        "daily": False,
    },
    "vivaldi": {
        "exe": HOME + r"\AppData\Local\Vivaldi\Application\vivaldi.exe",
        "scheme": "vivaldi",
        "keys": [r"HKLM\SOFTWARE\Policies\Vivaldi", r"HKCU\SOFTWARE\Policies\Vivaldi"],
        "daily": False,
    },
}

GECKO = {
    "waterfox": {"exe": r"C:\Program Files\Waterfox\waterfox.exe", "daily": False},
    "zen": {"exe": r"C:\Program Files\Zen Browser\zen.exe", "daily": False},
    "floorp": {"exe": r"C:\Program Files\Ablaze Floorp\floorp.exe", "daily": False},
    "librewolf": {"exe": r"C:\Program Files\LibreWolf\librewolf.exe", "daily": False},
    "firefox": {"exe": r"C:\Program Files\Mozilla Firefox\firefox.exe", "daily": True},
    "firefox-dev": {"exe": r"C:\Program Files\Firefox Developer Edition\firefox.exe", "daily": True},
}
for _cfg in GECKO.values():
    _cfg["policies_json"] = str(Path(_cfg["exe"]).parent / "distribution" / "policies.json")

# Features that cannot go in one batch with the rest: they conflict with a batch-A feature, or
# (always-private) they would hide what the others do to the new tab page.
BATCH_B = ["hard.fpp", "security.system-dns", "perf.edge-asset-delivery", "hard.always-private",
           # never copy another browser's data into the throwaway profile (see guard.py)
           "ui.no-browser-import"]
# Shortcut features change the person's real shortcuts: a run of their own (not in A or B).
SHORTCUTS = ["app.custom-icon", "app.custom-name", "app.profile-launchers"]


def private(text: str) -> str:
    """No user name in saved files: the home folder becomes %USERPROFILE%."""
    for h in (HOME, HOME.replace("\\", "/"), HOME.replace("\\", "\\\\")):
        text = text.replace(h, "%USERPROFILE%")
    return text


def log(msg: str) -> None:
    print(time.strftime("%H:%M:%S"), msg, flush=True)


def run(args: list[str], **kw) -> subprocess.CompletedProcess:
    return subprocess.run(args, capture_output=True, text=True, encoding="utf-8", errors="replace", **kw)


def ps(script: str) -> str:
    return run(["powershell", "-NoProfile", "-Command", script]).stdout.strip()


def processes(exe: str) -> int:
    return int(ps(f"@(Get-Process | Where-Object {{ $_.Path -eq '{exe}' }}).Count") or 0)


def stop(exe: str) -> None:
    ps(f"Get-Process | Where-Object {{ $_.Path -eq '{exe}' }} | Stop-Process -Force")
    for _ in range(20):
        if processes(exe) == 0:
            return
        time.sleep(0.5)
    raise SystemExit(f"{exe} still runs")


def ensure_closed(cfg: dict, browser: str) -> None:
    # The headless instance this script started may still be shutting down.
    for _ in range(40):
        if not processes(cfg["exe"]):
            return
        time.sleep(0.5)
    if cfg["daily"]:
        raise SystemExit(f"{browser} runs: it is a daily browser, only its owner closes it")
    log(f"closing {browser}")
    stop(cfg["exe"])


def reg_export(keys: list[str], out: Path) -> bytes:
    """All keys in one blob; a missing key is recorded as missing."""
    blob = b""
    for k in keys:
        tmp = out.with_suffix(".tmp.reg")
        r = run(["reg", "export", k, str(tmp), "/y"])
        blob += f"== {k}\n".encode()
        blob += tmp.read_bytes() if r.returncode == 0 and tmp.exists() else b"(missing)\n"
        if tmp.exists():
            tmp.unlink()
    out.write_bytes(blob)
    return blob


def all_features() -> list[str]:
    ids = []
    for f in sorted(glob.glob(str(ROOT / "catalog" / "features" / "*.yaml"))):
        ids += [x["id"] for x in yaml.safe_load(open(f, encoding="utf-8"))["features"]]
    return ids


def daily_flags(browser: str) -> list[str]:
    """The confirmation flags for a daily browser (its owner closed it and said go)."""
    if browser == "chrome":
        return ["--i-know-chrome-is-my-daily-browser"]
    if browser in ("firefox", "firefox-dev"):
        return ["--i-know-firefox-is-my-daily-browser"]
    return []


def bu(args: list[str]) -> subprocess.CompletedProcess:
    return run([str(BU), *args], cwd=ROOT)


# VERIFY_UI=1: the browser shows its window (the person agreed, nothing else on screen is captured)
# and the new tab and settings steps add a screenshot of the window with the browser UI.
UI = os.environ.get("VERIFY_UI") == "1"


def cdp(exe: str, udd: Path, out: Path, steps: list[dict], headless: bool = not UI) -> dict:
    if UI:
        steps = [dict(s, winshot=True) if s["name"] in ("newtab", "newtab-before", "settings") else s for s in steps]
    out.mkdir(parents=True, exist_ok=True)
    steps_file = out / "steps.json"
    steps_file.write_text(json.dumps(steps), encoding="utf-8")
    env = dict(os.environ, HEADLESS="1" if headless else "0")
    if not headless:
        env["CDP_ARGS"] = (env.get("CDP_ARGS", "") + " --no-first-run --no-default-browser-check --disable-sync").strip()
    r = run(["node", str(HERE / "cdp.mjs"), exe, str(udd), str(out), str(steps_file)], env=env, timeout=600)
    rep = out / "cdp-report.json"
    report = json.loads(rep.read_text(encoding="utf-8")) if rep.exists() else {"error": "no report: " + r.stderr[:300]}
    if r.returncode != 0 or report.get("error"):
        log(f"cdp: {r.stderr.strip()[:300]} {report.get('error')}")
    return report


def steps_after(scheme: str) -> list[dict]:
    pol = str(HERE / "chromium_policies.js")
    return [
        {"name": "policies", "url": f"{scheme}://policy", "wait": 2500, "evalFile": pol, "shot": True, "full": True},
        {"name": "prefs", "url": f"{scheme}://prefs-internals", "wait": 2500, "eval": "document.body.innerText"},
        {"name": "newtab", "url": f"{scheme}://newtab", "wait": 5000, "shot": True},
        {"name": "extensions", "url": f"{scheme}://extensions", "wait": 8000,
         "eval": "new Promise(r => chrome.developerPrivate ? chrome.developerPrivate.getExtensionsInfo({includeDisabled:true}, x => r(x.map(e => ({id:e.id,name:e.name,state:e.state,location:e.location})))) : r(null))"},
        # The privacy page, not the start page: that one shows accounts Windows knows about.
        {"name": "settings", "url": f"{scheme}://settings/privacy", "wait": 3000, "shot": True},
    ]


def steps_before(scheme: str) -> list[dict]:
    return [
        {"name": "prefs-before", "url": f"{scheme}://prefs-internals", "wait": 2500, "eval": "document.body.innerText"},
        {"name": "newtab-before", "url": f"{scheme}://newtab", "wait": 5000, "shot": True},
    ]


def batch_a() -> list[str]:
    return [i for i in all_features() if i not in BATCH_B and i not in SHORTCUTS]


def apply(browser: str, features: list[str], profile_dir: Path, out: Path) -> dict:
    base = ["--browser", browser, "--preset", "none", "--enable", ",".join(features), "--profile-dir", str(profile_dir)]
    daily = daily_flags(browser)
    plan = bu(["plan", "--dry-run", "--json", *base])
    (out / "plan.json").write_text(private(plan.stdout), encoding="utf-8")
    r = bu(["apply", *base, "--yes", *daily])
    (out / "apply.txt").write_text(private(r.stdout + "\n" + r.stderr), encoding="utf-8")
    log(f"apply {browser}: exit {r.returncode}")
    if r.returncode != 0:
        raise SystemExit(f"apply failed: {r.stderr[:500]}")
    return json.loads(plan.stdout)


def restore(browser: str, cfg: dict, backup: Path, out: Path) -> None:
    """Undo the test and put the person's own features back."""
    ensure_closed(cfg, browser)
    r = bu(["revert", "--browser", browser, "--yes", "--i-know-this-reverts-everything"])
    (out / "revert.txt").write_text(private(r.stdout + "\n" + r.stderr), encoding="utf-8")
    log(f"revert {browser}: exit {r.returncode}")
    own = backup / "own.yaml"
    entries = (yaml.safe_load(own.read_text(encoding="utf-8")) or {}).get("browsers") or {}
    if browser in entries:
        daily = daily_flags(browser)
        r = bu(["import", str(own), "--apply", "--yes", *daily])
        (out / "reimport.txt").write_text(private(r.stdout + "\n" + r.stderr), encoding="utf-8")
        log(f"re-apply own features {browser}: exit {r.returncode}")


def applied_records(state_file: Path, browser: str) -> set:
    """What is applied for a browser: (place, name, value) of every applied record."""
    st = json.loads(state_file.read_text(encoding="utf-8"))
    out = set()
    for r in st.get("records", []):
        if r.get("browser") == browser and r.get("status") == "applied":
            out.add((r.get("hive"), r.get("key"), r.get("name"), json.dumps(r.get("after"), sort_keys=True)))
    return out


def loosely_equal(a, b) -> bool:
    if isinstance(a, bool) or isinstance(b, bool):
        return bool(a) == bool(b) and not (isinstance(a, str) or isinstance(b, str))
    if isinstance(a, str) and not isinstance(b, str):
        try:
            return json.loads(a) == b
        except Exception:
            return False
    return a == b


def compare_policies(plan: dict, page: dict) -> dict:
    """Per planned policy: what the browser shows on its policy page."""
    b = plan["plan"]["browsers"][0]
    known = set(((page.get("names") or {}).get("chrome") or {}).get("policyNames") or [])
    shown = (((page.get("values") or {}).get("policyGroups") or {}).get("chrome") or {}).get("policies") or {}
    rows = []
    for p in b["policies"]:
        want = p["result"]
        got = shown.get(p["name"])
        row = {"name": p["name"], "features": p["features"], "want": want, "action": p["action"]}
        if got is None:
            row["status"] = "missing"
            row["why"] = "not on the policy page" + ("" if p["name"] in known else " (unknown to this browser version)")
        else:
            row["got"] = got.get("value")
            flags = [k for k in ("error", "warning", "ignored", "deprecated", "future", "conflicts", "superseded") if got.get(k)]
            row["source"] = got.get("source")
            row["level"] = got.get("level")
            row["flags"] = {k: got.get(k) for k in flags}
            if not loosely_equal(want, got.get("value")):
                row["status"] = "differs"
            elif "error" in flags or "ignored" in flags:
                row["status"] = "error"
            elif flags:
                row["status"] = "warning"
            else:
                row["status"] = "ok"
        rows.append(row)
    return {"rows": rows, "known_count": len(known)}


def compare_prefs(plan: dict, prefs_text: str) -> list[dict]:
    """Per planned Preferences value: what the file holds after the browser ran."""
    try:
        prefs = json.loads(prefs_text) if prefs_text else {}
    except json.JSONDecodeError:
        prefs = {}
    rows = []
    for prof in plan["plan"]["browsers"][0].get("profiles") or []:
        for op in prof.get("ops") or []:
            node, found = prefs, True
            for part in op["name"].split("."):
                if isinstance(node, dict) and part in node:
                    node = node[part]
                else:
                    found = False
                    break
            got = node if found else None
            status = "ok" if found and loosely_equal(op["desired"], got) else ("missing" if not found else "differs")
            rows.append({"name": op["name"], "features": op["features"], "want": op["desired"], "got": got, "status": status})
    return rows


def verify_chromium(browser: str, work: Path, only: list[str] | None = None) -> None:
    cfg = CHROMIUM[browser]
    if UI and browser == "edge":
        # A windowed first start makes Edge import the default browser's data (bookmarks, open
        # tabs, autofill) into the throwaway profile, even with --no-first-run: its windows
        # would show the person's data (seen 2026-12-01). Edge is checked headless only.
        raise SystemExit("VERIFY_UI is not used for Edge: it imports the default browser's data")
    base = work / browser
    if base.exists():
        shutil.rmtree(base)
    backup = base / "backup"
    backup.mkdir(parents=True)
    ensure_closed(cfg, browser)

    log("backup")
    before = reg_export(cfg["keys"], backup / "policies-before.reg")
    shutil.copy2(STATE, backup / "state-before.json")
    own = bu(["export", "--browser", browser])
    (backup / "own.yaml").write_text(own.stdout, encoding="utf-8")

    batches = (("A", batch_a()), ("B", BATCH_B)) if not only else (("A", only),)
    for name, features in batches:
        out = base / f"batch-{name.lower()}"
        out.mkdir()
        udd = base / f"udd-{name}"
        log(f"batch {name}: first start of the throwaway profile")
        # Headless even in UI mode: a windowed first start is killed before it writes its
        # Preferences, and the profile's settings could not be planned.
        cdp(cfg["exe"], udd, out / "before", steps_before(cfg["scheme"]), headless=True)
        if processes(cfg["exe"]):
            stop(cfg["exe"])
        baseline = guard.snapshot(udd / "Default", "chromium")
        prefs = udd / "Default" / "Preferences"
        applied_prefs = None
        try:
            plan = apply(browser, features, udd / "Default", out)
            # What Browser Forge wrote to the throwaway profile, before the browser touches it.
            applied_prefs = prefs.read_bytes() if prefs.exists() else None
            log(f"batch {name}: browser on the throwaway profile")
            cdp(cfg["exe"], udd, out / "after", steps_after(cfg["scheme"]))
            if processes(cfg["exe"]):
                stop(cfg["exe"])
            # Before anything is kept: the profile holds only what this run made.
            guard.enforce(guard.findings(baseline, guard.snapshot(udd / "Default", "chromium")), out, udd, browser)
            page = json.loads((out / "after" / "policies.json").read_text(encoding="utf-8") or "null") or {}
            cmp = compare_policies(plan, page)
            text = prefs.read_text(encoding="utf-8", errors="replace") if prefs.exists() else ""
            (out / "preferences-after.json").write_text(private(text), encoding="utf-8")
            cmp["prefs"] = compare_prefs(plan, text)
            bad = [r for r in cmp["rows"] if r["status"] != "ok"]
            badp = [r for r in cmp["prefs"] if r["status"] != "ok"]
            log(f"batch {name}: {len(cmp['rows'])} policies, {len(bad)} not ok; "
                f"{len(cmp['prefs'])} profile prefs, {len(badp)} not kept")
            (out / "compare.json").write_text(private(json.dumps(cmp, indent=1, ensure_ascii=False)), encoding="utf-8")
        finally:
            # The browser rewrites its Preferences; the throwaway file goes back to what
            # Browser Forge wrote, so the revert matches it (what the browser kept is saved above).
            if applied_prefs is not None:
                ensure_closed(cfg, browser)
                prefs.write_bytes(applied_prefs)
            restore(browser, cfg, backup, out)
            after = reg_export(cfg["keys"], out / "policies-after-restore.reg")
            same = after == before
            own_same = applied_records(STATE, browser) == applied_records(backup / "state-before.json", browser)
            log(f"batch {name}: registry back to the backup: {same}; own applied records the same: {own_same}")
            if not same or not own_same:
                raise SystemExit("the machine differs from the backup: stop and look")
        # The throwaway profile goes; it held nothing of the person's.
        shutil.rmtree(udd, ignore_errors=True)

    chk = bu(["check"])
    (base / "check-after.txt").write_text(private(chk.stdout), encoding="utf-8")
    lines = chk.stdout.strip().splitlines()
    log("done: " + (lines[-1] if lines else ""))


def subset(want, got) -> bool:
    """Everything browser-forge planned is in what the browser loaded (it may add defaults)."""
    if isinstance(want, dict):
        return isinstance(got, dict) and all(k in got and subset(v, got[k]) for k, v in want.items())
    if isinstance(want, list):
        return isinstance(got, list) and all(any(subset(w, g) for g in got) for w in want)
    return loosely_equal(want, got)


def compare_gecko(plan: dict, state: dict) -> dict:
    b = plan["plan"]["browsers"][0]
    active = state.get("active") or {}
    errors = state.get("errors") or []
    rows = []
    for p in b["policies"]:
        got = active.get(p["name"])
        row = {"name": p["name"], "features": p["features"], "want": p["result"], "action": p["action"], "got": got}
        errs = [e for e in errors if p["name"] in e]
        if errs:
            row["status"], row["flags"] = "error", {"error": " | ".join(errs)[:300]}
        elif got is None:
            row["status"] = "missing"
            row["why"] = f"not active in the policy engine (status {state.get('status')})"
        elif not subset(p["result"], got):
            row["status"] = "differs"
        else:
            row["status"] = "ok"
        rows.append(row)
    prefs = []
    for prof in b.get("profiles") or []:
        for op in prof.get("ops") or []:
            s = (state.get("prefs") or {}).get(op["name"]) or {}
            ok = s.get("exists") and loosely_equal(op["desired"], s.get("value"))
            status = "ok" if ok else ("missing" if not s.get("exists") else "differs")
            prefs.append({"name": op["name"], "features": op["features"], "want": op["desired"],
                          "got": s.get("value"), "locked": s.get("locked"), "status": status})
    return {"rows": rows, "prefs": prefs, "status": state.get("status"), "errors": errors}


def gecko_steps(after: bool) -> list[dict]:
    if not after:
        return [{"name": "newtab-before", "url": "about:home", "wait": 3, "shot": True, "chrome_shot": True}]
    return [
        {"name": "policies", "url": "about:policies", "wait": 2, "shot": True, "full": True, "text": True},
        {"name": "policy-errors", "url": "about:policies#errors", "wait": 1.5, "text": True, "shot": True},
        {"name": "newtab", "url": "about:home", "wait": 3, "shot": True, "chrome_shot": True},
        {"name": "privacy", "url": "about:preferences#privacy", "wait": 2.5, "shot": True},
    ]


def file_state(path: str) -> bytes | None:
    p = Path(path)
    return p.read_bytes() if p.exists() else None


def verify_gecko(browser: str, work: Path, only: list[str] | None = None) -> None:
    sys.path.insert(0, str(HERE))
    import marionette

    cfg = GECKO[browser]
    base = work / browser
    if base.exists():
        shutil.rmtree(base)
    backup = base / "backup"
    backup.mkdir(parents=True)
    ensure_closed(cfg, browser)
    log("backup")
    before = file_state(cfg["policies_json"])
    if before is not None:
        (backup / "policies.json").write_bytes(before)
    shutil.copy2(STATE, backup / "state-before.json")
    (backup / "own.yaml").write_text(bu(["export", "--browser", browser]).stdout, encoding="utf-8")

    batches = (("A", batch_a()), ("B", BATCH_B)) if not only else (("A", only),)
    for name, features in batches:
        out = base / f"batch-{name.lower()}"
        out.mkdir()
        prof = base / f"profile-{name}"
        log(f"batch {name}: first start of the throwaway profile")
        marionette.run(cfg["exe"], prof, out / "before", gecko_steps(False))
        ensure_closed(cfg, browser)
        baseline = guard.snapshot(prof, "gecko")
        try:
            plan = apply(browser, features, prof, out)
            names = [op["name"] for p in plan["plan"]["browsers"][0].get("profiles") or [] for op in p.get("ops") or []]
            # More prefs to read as evidence (what the browser derived from ours).
            names += [x for x in os.environ.get("VERIFY_EXTRA_PREFS", "").split(",") if x]
            log(f"batch {name}: browser on the throwaway profile")
            rep = marionette.run(cfg["exe"], prof, out / "after", gecko_steps(True), names)
            if rep.get("error"):
                log(f"marionette: {rep['error']}")
            ensure_closed(cfg, browser)
            guard.enforce(guard.findings(baseline, guard.snapshot(prof, "gecko")), out, prof, browser)
            sf = out / "after" / "state.json"
            state = json.loads(sf.read_text(encoding="utf-8")) if sf.exists() else {}
            cmp = compare_gecko(plan, state)
            (out / "compare.json").write_text(private(json.dumps(cmp, indent=1, ensure_ascii=False)), encoding="utf-8")
            bad = [r for r in cmp["rows"] if r["status"] != "ok"]
            badp = [r for r in cmp["prefs"] if r["status"] != "ok"]
            log(f"batch {name}: policy engine status {cmp['status']}; {len(cmp['rows'])} policies, {len(bad)} not ok; "
                f"{len(cmp['prefs'])} prefs, {len(badp)} not effective; {len(cmp['errors'])} policy errors")
        finally:
            restore(browser, cfg, backup, out)
            same = file_state(cfg["policies_json"]) == before
            own_same = applied_records(STATE, browser) == applied_records(backup / "state-before.json", browser)
            log(f"batch {name}: policies.json back to the backup: {same}; own applied records the same: {own_same}")
            if not same or not own_same:
                raise SystemExit("the machine differs from the backup: stop and look")
        shutil.rmtree(prof, ignore_errors=True)
    chk = bu(["check"])
    (base / "check-after.txt").write_text(private(chk.stdout), encoding="utf-8")
    lines = chk.stdout.strip().splitlines()
    log("done: " + (lines[-1] if lines else ""))


SHORTCUT_ICON = Path(r"C:\dev\verify-work\shortcuts\test.ico")


def ps_quote(s: str) -> str:
    return "'" + s.replace("'", "''") + "'"


def read_lnks(paths: list[str], icon_dir: Path | None = None) -> list[dict]:
    if not paths:
        return []
    cmd = f"& {ps_quote(str(HERE / 'lnk.ps1'))} -Paths @({','.join(ps_quote(x) for x in paths)})"
    if icon_dir:
        icon_dir.mkdir(parents=True, exist_ok=True)
        cmd += f" -IconDir {ps_quote(str(icon_dir))}"
    r = run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", cmd])
    data = json.loads(r.stdout or "[]")
    return data if isinstance(data, list) else [data]


def verify_shortcuts(browser: str, work: Path) -> None:
    """The shortcut features (icon, name, per-profile launchers) on the person's real shortcuts:
    apply, read every .lnk, revert those features only, and check every file is back byte for
    byte (SHA-256) and every launcher is gone. Synced (OneDrive) folders are never touched."""
    out = work / browser / "shortcuts"
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    feats = ",".join(SHORTCUTS)
    params = ["--param", f"app.custom-icon.icon={SHORTCUT_ICON}", "--param", "app.custom-name.name=BU Test"]
    daily = (["--i-know-chrome-is-my-daily-browser"] if browser == "chrome" else
             ["--i-know-firefox-is-my-daily-browser"] if browser in ("firefox", "firefox-dev") else [])
    plan = json.loads(bu(["plan", "--dry-run", "--json", "--preset", "none", "--browser", browser,
                          "--enable", feats, *params]).stdout)
    (out / "plan.json").write_text(private(json.dumps(plan, indent=1, ensure_ascii=False)), encoding="utf-8")
    sc = (plan.get("shortcuts") or [{}])[0]
    ops = [o for o in sc.get("ops", []) if not o.get("skipped")]
    skipped = [o for o in sc.get("ops", []) if o.get("skipped")]
    paths = [o["path"] for o in ops]
    read_lnks(paths, out / "icons-before")
    r = bu(["apply", "--browser", browser, "--preset", "none", "--enable", feats, "--shortcuts-only",
            *params, "--yes", *daily])
    (out / "apply.txt").write_text(private(r.stdout + "\n" + r.stderr), encoding="utf-8")
    log(f"shortcuts {browser}: apply exit {r.returncode}")
    rows = []
    restored = False
    try:
        after = read_lnks(paths, out / "icons-after")
        for o, a in zip(ops, after):
            want = o["after"]
            got_icon = Path((a.get("icon") or "").split(",")[0]).name.lower()
            ok = (a.get("exists")
                  and (a.get("description") or "") == (want.get("description") or "")
                  and (a.get("arguments") or "") == (want.get("arguments") or "")
                  and got_icon == Path(want.get("icon") or "").name.lower())
            rows.append({"path": o["path"], "place": o["place"],
                         "kind": "create" if isinstance(o["kind"], dict) else o["kind"],
                         "features": o["features"], "want": want,
                         "got": {k: a.get(k) for k in ("description", "arguments", "icon")},
                         "status": "ok" if ok else "differs"})
    finally:
        r = bu(["revert", "--feature", feats, "--yes"])
        (out / "revert.txt").write_text(private(r.stdout + "\n" + r.stderr), encoding="utf-8")
        back = read_lnks(paths)
        restored = True
        for i, (o, b) in enumerate(zip(ops, back)):
            if isinstance(o["kind"], dict):
                state = "removed" if not b.get("exists") else "STILL THERE"
            else:
                state = "byte for byte" if b.get("sha256") == o["sha256"] else "DIFFERS"
            restored &= state in ("removed", "byte for byte")
            if i < len(rows):
                rows[i]["reverted"] = state
        log(f"shortcuts {browser}: {len(rows)} shortcut(s), {sum(x['status'] != 'ok' for x in rows)} not as planned; "
            f"restored: {restored}")
        (out / "compare.json").write_text(private(json.dumps(
            {"rows": rows, "skipped": [{"path": o["path"], "why": o["skipped"]} for o in skipped],
             "messages": sc.get("messages", []), "restored": restored}, indent=1, ensure_ascii=False)),
            encoding="utf-8")
    if not restored:
        raise SystemExit("a shortcut was not restored: stop and look")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("engine", choices=["chromium", "gecko", "shortcuts"])
    ap.add_argument("browser")
    ap.add_argument("--work", default=r"C:\dev\verify-work")
    ap.add_argument("--only", help="re-verify these features only (comma-separated), one batch")
    a = ap.parse_args()
    if a.engine == "shortcuts":
        verify_shortcuts(a.browser, Path(a.work))
        return
    run_one = verify_chromium if a.engine == "chromium" else verify_gecko
    run_one(a.browser, Path(a.work), a.only.split(",") if a.only else None)


if __name__ == "__main__":
    main()
