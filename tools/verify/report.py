"""Builds docs/VERIFICATION/<browser>.html (and .json) from a verification run of verify.py, and
docs/VERIFICATION/index.html from every browser done so far.

Result per feature and browser:
  ok       every setting Browser Forge writes is loaded by the browser without error or warning
           (level 1: its policy page / Preferences), plus level-2 evidence where listed
  warn     loaded, but something is not fully right (deprecated policy, part of the feature
           does not exist in this browser)
  fail     the browser shows an error, ignores the value, does not know it, or does not keep it
  na       the feature does nothing in this browser (catalog: not meaningful / no such setting /
           not implemented yet), with the reason
  none     the catalog has nothing for this browser
  todo     not verified yet (with why)

  python tools/verify/report.py edge [--work C:\\dev\\verify-work]
  python tools/verify/report.py --index
"""

from __future__ import annotations

import argparse
import glob
import html
import json
import shutil
import time
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
OUT = ROOT / "docs" / "VERIFICATION"

ICON = {"ok": "✅", "warn": "⚠️", "fail": "❌", "na": "⚪", "none": "—", "todo": "⏳"}
LABEL = {"ok": "verified", "warn": "works with a caveat", "fail": "does not work", "na": "not supported",
         "none": "not offered", "todo": "not verified yet"}


def features() -> list[dict]:
    out = []
    for f in sorted(glob.glob(str(ROOT / "catalog" / "features" / "*.yaml"))):
        d = yaml.safe_load(open(f, encoding="utf-8"))
        for x in d["features"]:
            out.append({"id": x["id"], "title": x.get("title") or x["id"], "category": d["title"]})
    return out


def short(v) -> str:
    s = json.dumps(v, ensure_ascii=False) if not isinstance(v, str) else v
    return s if len(s) <= 90 else s[:87] + "..."


def classify(browser: str, work: Path) -> dict:
    """feature id -> {result, why, settings: [...], evidence: [...]}"""
    base = work / browser
    evidence = (yaml.safe_load((HERE / "evidence.yaml").read_text(encoding="utf-8")) or {}).get(browser) or {}
    res: dict[str, dict] = {}

    def entry(fid):
        return res.setdefault(fid, {"settings": [], "skips": [], "evidence": [], "batch": set()})

    for batch in sorted(base.glob("batch-*")):
        plan = json.loads((batch / "plan.json").read_text(encoding="utf-8"))
        cmp = json.loads((batch / "compare.json").read_text(encoding="utf-8"))
        b = plan["plan"]["browsers"][0]
        for f in plan["plan"]["features"]:
            entry(f)["batch"].add(batch.name)
        for r in cmp["rows"]:
            for f in r["features"]:
                entry(f)["settings"].append(dict(r, kind="policy", batch=batch.name))
        for r in cmp.get("prefs", []):
            for f in r["features"]:
                entry(f)["settings"].append(dict(r, kind="Preferences", batch=batch.name))
        for s in b["skipped"]:
            entry(s["feature"])["skips"].append(s)

    sc_file = base / "shortcuts" / "compare.json"
    if sc_file.exists():
        sc = json.loads(sc_file.read_text(encoding="utf-8"))
        for fid in ("app.custom-icon", "app.custom-name", "app.profile-launchers"):
            e = entry(fid)
            rows = [r for r in sc["rows"] if fid in r["features"]]
            if fid == "app.profile-launchers":
                rows = [r for r in rows if r["kind"] == "create"]
            elif fid == "app.custom-name":
                rows = rows  # both: the edit sets the description, the launcher gets the name
            for r in rows:
                e["settings"].append({"name": Path(r["path"]).name, "kind": "shortcut", "batch": "shortcuts",
                                      "want": r["want"].get("description") if fid == "app.custom-name" else
                                      (r["want"].get("arguments") if fid == "app.profile-launchers" else r["want"].get("icon")),
                                      "status": r["status"] if r.get("reverted") in ("removed", "byte for byte") else "differs",
                                      "got": r.get("got")})
            if not rows:
                e["skips"].append({"kind": "no-capability", "detail": "no shortcut of this browser was found outside synced folders"})
            e["evidence"] = [{"shot": "shortcuts/icons-before-icon-1", "note": "icon before"},
                             {"shot": "shortcuts/icons-after-icon-1", "note": "icon after"}] if fid == "app.custom-icon" and rows else []
            if fid == "app.custom-name" and any(r["kind"] == "edit" for r in rows):
                e.setdefault("extra_why", []).append(
                    "an existing shortcut keeps its file name, which is the name Windows shows; only its description "
                    "(tooltip) changes. New per-profile launchers get the name.")
                e["force_warn"] = True

    for fid, e in res.items():
        statuses = [s["status"] for s in e["settings"]]
        why = []
        if not e["settings"]:
            kinds = {s["kind"] for s in e["skips"]}
            if not e["skips"]:
                e["result"] = "none"
            elif kinds & {"not-implemented", "unresolved"}:
                e["result"] = "na"
                why = ["not implemented: " + "; ".join(sorted({s["detail"] for s in e["skips"]}))]
            else:
                e["result"] = "na"
                why = sorted({s["detail"] for s in e["skips"]})
        elif any(s in ("missing", "differs", "error") for s in statuses):
            e["result"] = "fail"
            for s in e["settings"]:
                if s["status"] == "missing":
                    why.append(f"{s['name']}: {s.get('why', 'not there after the browser ran')}")
                elif s["status"] == "differs":
                    why.append(f"{s['name']}: wrote {short(s['want'])}, the browser has {short(s.get('got'))}")
                elif s["status"] == "error":
                    msgs = [str(v) for v in (s.get("flags") or {}).values() if v is not True]
                    why.append(f"{s['name']}: {'; '.join(msgs) or 'ignored'}")
        else:
            e["result"] = "ok"
            for s in e["settings"]:
                if s["status"] == "warning":
                    e["result"] = "warn"
                    why.append(f"{s['name']}: " + ", ".join(k for k in (s.get("flags") or {})))
            # A shared setting this browser lacks (`null` in the catalog) is by design when the
            # browser has its own settings for the feature; only a missing implementation is a caveat.
            partial = [s for s in e["skips"] if s["kind"] in ("not-implemented", "no-capability")]
            if partial:
                e["result"] = "warn"
                why += ["partly: " + s["detail"] for s in partial]
        if e.get("force_warn") and e["result"] == "ok":
            e["result"] = "warn"
        why += e.get("extra_why", [])
        ev = evidence.get(fid)
        if ev:
            e["evidence"] = e.get("evidence", []) + (ev if isinstance(ev, list) else [ev])
            for x in e["evidence"]:
                if x.get("result"):
                    e["result"] = x["result"]
                if x.get("why"):
                    why.append(x["why"])
        e["why"] = why
        e["batch"] = sorted(e["batch"])
    return res


def publishable(browser: str, stem: str) -> bool:
    """Screenshots that may show the person's accounts or installed software are not published:
    extension and add-on pages (they list extensions installed for the whole machine) and Edge's
    settings start page (it offers the Windows accounts, with e-mail and photo)."""
    if "extensions" in stem or "addons" in stem:
        return False
    if browser == "edge" and stem.startswith("settings"):
        return False
    return True


def copy_shots(browser: str, work: Path) -> dict[str, str]:
    """The screenshots of a run, as JPEG under docs/VERIFICATION/<browser>/."""
    from PIL import Image

    dest = OUT / browser
    if dest.exists():
        shutil.rmtree(dest)
    dest.mkdir(parents=True)
    names = {}
    for png in sorted((work / browser).glob("shortcuts/icons-*/*.png")):
        name = f"shortcuts-{png.parent.name}-{png.stem}.png"
        shutil.copy2(png, dest / name)
        names[f"shortcuts/{png.parent.name}-{png.stem}"] = f"{browser}/{name}"
    for png in sorted((work / browser).glob("batch-*/*/*.png")):
        if not publishable(browser, png.stem):
            continue
        batch = png.parent.parent.name
        name = f"{batch}-{png.stem}.jpg"
        Image.open(png).convert("RGB").save(dest / name, "JPEG", quality=78, optimize=True)
        names[f"{batch}/{png.stem}"] = f"{browser}/{name}"
    return names


PAGE = """<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
:root{{--bg:#fff;--fg:#1a1a1a;--dim:#5a5a5a;--line:#ddd;--card:#f6f7f9}}
@media (prefers-color-scheme: dark){{:root{{--bg:#1c1c1c;--fg:#f3f3f3;--dim:#adadad;--line:#3d3d3d;--card:#262626}}}}
body{{background:var(--bg);color:var(--fg);font:14px/1.45 system-ui,Segoe UI,sans-serif;margin:0 auto;max-width:1200px;padding:16px}}
h1{{font-size:22px}} h2{{font-size:17px;margin-top:28px}} a{{color:#2b7cd3}}
table{{border-collapse:collapse;width:100%}} th,td{{border-bottom:1px solid var(--line);padding:6px 8px;text-align:left;vertical-align:top}}
th{{position:sticky;top:0;background:var(--bg)}} td.r{{white-space:nowrap}} .dim{{color:var(--dim)}} code{{font-size:12px}}
.sum{{display:flex;gap:12px;flex-wrap:wrap}} .sum div{{background:var(--card);border:1px solid var(--line);border-radius:8px;padding:8px 12px}}
.shots{{display:grid;grid-template-columns:repeat(auto-fill,minmax(260px,1fr));gap:12px}} .shots img{{width:100%;border:1px solid var(--line);border-radius:6px}}
.wrap{{overflow-x:auto}}
</style></head><body>
{body}
</body></html>
"""


def browser_page(browser: str, work: Path) -> dict:
    res = classify(browser, work)
    shots = copy_shots(browser, work)
    after = work / browser / "batch-a" / "after"
    rep = after / "cdp-report.json" if (after / "cdp-report.json").exists() else after / "marionette-report.json"
    meta = json.loads(rep.read_text(encoding="utf-8"))
    when = time.strftime("%Y-%m-%d", time.localtime((work / browser / "backup").stat().st_mtime))
    rows, counts = [], {}
    for f in features():
        e = res.get(f["id"]) or {"result": "todo", "why": ["not run yet"], "settings": [], "evidence": []}
        counts[e["result"]] = counts.get(e["result"], 0) + 1
        vals = "<br>".join(
            f"<code>{html.escape(s['name'])}</code> = <code>{html.escape(short(s['want']))}</code>"
            + (f" <span class='dim'>({s['kind']}, {s['status']})</span>" if s["status"] != "ok" else "")
            for s in e["settings"][:6]
        ) + ("<br><span class='dim'>…</span>" if len(e["settings"]) > 6 else "")
        ev = "<br>".join(
            (f"<a href='{shots.get(x['shot'], '#')}'>{html.escape(x.get('note', x['shot']))}</a>"
             if x.get("shot") else html.escape(x.get("note", "")))
            for x in e["evidence"]
        )
        pol = [s for s in e["settings"] if s["kind"] == "policy"]
        if pol:
            ev = (ev + "<br>" if ev else "") + f"<a href='{shots.get(pol[0]['batch'] + '/policies', '#')}'>policy page</a>"
        rows.append(
            f"<tr><td><code>{f['id']}</code><br><span class='dim'>{html.escape(f['title'])}</span></td>"
            f"<td>{vals}</td><td class='r'>{ICON[e['result']]} {LABEL[e['result']]}</td>"
            f"<td>{html.escape('; '.join(e['why']))}</td><td>{ev}</td></tr>"
        )
    summary = "".join(f"<div>{ICON[k]} {LABEL[k]}: <b>{counts.get(k, 0)}</b></div>" for k in ICON)
    gallery = "".join(
        f"<figure><a href='{v}'><img src='{v}' alt='{k}' loading='lazy'></a><figcaption class='dim'>{k}</figcaption></figure>"
        for k, v in shots.items()
    )
    body = (
        f"<p><a href='index.html'>← all browsers</a></p><h1>{html.escape(browser)}: verification</h1>"
        f"<p class='dim'>{html.escape(meta.get('browser') or '')} · Windows 11 · {when} · throwaway profile, headless, "
        "every write by Browser Forge and reverted afterwards (registry compared byte for byte with the backup).</p>"
        "<p class='dim'>Level 1: the browser's own policy page (value, source, errors) and the profile's Preferences after "
        "the browser ran. Level 2: screenshots of what changed, listed per feature. Method: <a href='index.html#method'>index</a>.</p>"
        f"<div class='sum'>{summary}</div><h2>Features</h2><div class='wrap'><table><tr><th>Feature</th><th>Written</th>"
        "<th>Result</th><th>Why</th><th>Evidence</th></tr>"
        + "".join(rows) + f"</table></div><h2>Screenshots</h2><div class='shots'>{gallery}</div>"
    )
    (OUT / f"{browser}.html").write_text(PAGE.format(title=f"{browser} verification", body=body), encoding="utf-8")
    data = {f: {"result": e["result"], "why": e["why"]} for f, e in res.items()}
    (OUT / f"{browser}.json").write_text(
        json.dumps({"browser": meta.get("browser"), "date": when, "features": data, "counts": counts}, indent=1, ensure_ascii=False),
        encoding="utf-8",
    )
    return counts


def index_page() -> None:
    done = {p.stem: json.loads(p.read_text(encoding="utf-8")) for p in sorted(OUT.glob("*.json"))}
    order = [b for b in ["edge", "chrome", "brave", "chromium", "vivaldi", "firefox", "firefox-dev",
                         "librewolf", "waterfox", "zen", "floorp"] if b in done]
    head = "".join(f"<th><a href='{b}.html'>{b}</a></th>" for b in order)
    rows = []
    for f in features():
        cells = ""
        for b in order:
            e = done[b]["features"].get(f["id"], {"result": "todo", "why": []})
            cells += f"<td title='{html.escape('; '.join(e.get('why', [])), quote=True)}'>{ICON[e['result']]}</td>"
        rows.append(f"<tr><td><code>{f['id']}</code></td>{cells}</tr>")
    sums = "".join(
        f"<tr><td><a href='{b}.html'>{b}</a></td><td class='dim'>{html.escape(done[b].get('browser') or '')}</td>"
        + "".join(f"<td>{done[b]['counts'].get(k, 0)}</td>" for k in ICON) + "</tr>"
        for b in order
    )
    body = (
        "<h1>Browser Forge: verification on a real machine</h1>"
        "<p>Every feature on every browser where the catalog offers it, checked in the browser itself. "
        f"Legend: {' · '.join(ICON[k] + ' ' + LABEL[k] for k in ICON)}. Hover a cell for the reason.</p>"
        "<h2>Summary</h2><table><tr><th>Browser</th><th>Version</th>"
        + "".join(f"<th>{ICON[k]}</th>" for k in ICON) + f"</tr>{sums}</table>"
        f"<h2>All features</h2><div class='wrap'><table><tr><th>Feature</th>{head}</tr>{''.join(rows)}</table></div>"
        "<h2 id='method'>Method</h2><ol>"
        "<li>The browser is closed. The vendor's policy keys, Browser Forge's state and the features already applied are backed up.</li>"
        "<li>A throwaway profile is created by starting the browser once on it; no real profile is ever opened.</li>"
        "<li>Every feature is applied with <code>browser-forge apply --profile-dir &lt;throwaway&gt;</code>, in two batches "
        "(features that conflict, or that would hide the others' effect, go in the second).</li>"
        "<li>The browser runs headless (no window takes the focus) on the throwaway profile and is driven through its "
        "debugging protocol: the policy page's own data (value, source, error, deprecated), the profile's Preferences after "
        "the run, the new tab page, settings and extensions pages are saved.</li>"
        "<li>Everything is reverted and the features applied before are re-applied; the registry must equal the backup byte "
        "for byte and the applied records must be the same, or the run stops.</li></ol>"
        "<p>Tools: <code>tools/verify/</code>.</p>"
    )
    (OUT / "index.html").write_text(PAGE.format(title="Verification", body=body), encoding="utf-8")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("browser", nargs="?")
    ap.add_argument("--work", default=r"C:\dev\verify-work")
    ap.add_argument("--index", action="store_true")
    a = ap.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    if a.browser:
        print(a.browser, browser_page(a.browser, Path(a.work)))
    index_page()


if __name__ == "__main__":
    main()
