"""Privacy guard for the verification: a throwaway profile must hold nothing but what the run and
the browser's own defaults put there. A browser that copies the person's data into it (Edge 158 did
on a windowed first start: bookmarks, an open tab and autofill from the default browser) makes
every screenshot of it a leak.

So right after the first start of a throwaway profile (headless, before anything is applied) its
contents are recorded as the baseline, and after every later run the profile is compared with it.
Anything new that the run cannot have made (a bookmark, a web page in the history or the saved
session, an autofill entry, an address, a card, a password) is foreign: the run's screenshots and
the profile are deleted at once and the run stops. The run itself only opens the browser's own
pages (chrome://, edge://, about:, ...), so any new web page is foreign.
"""

from __future__ import annotations

import json
import shutil
import sqlite3
import tempfile
from pathlib import Path

INTERNAL = ("chrome:", "edge:", "brave:", "vivaldi:", "about:", "chrome-extension:", "devtools:",
            "chrome-untrusted:", "moz-extension:", "resource:", "data:", "blob:")
WEB_DATA_TABLES = {"autofill", "autofill_profiles", "addresses", "local_addresses", "contact_info",
                   "credit_cards", "local_stored_cvc", "ibans"}


def _query(db: Path, sql: str) -> list[tuple]:
    """Reads a copy of an SQLite file (the browser may hold a lock); a missing table gives []."""
    if not db.exists():
        return []
    with tempfile.TemporaryDirectory() as tmp:
        copy = Path(tmp) / "db"
        shutil.copy2(db, copy)
        con = sqlite3.connect(copy)
        try:
            return con.execute(sql).fetchall()
        except sqlite3.Error:
            return []
        finally:
            con.close()


def _bookmark_urls(node, out: set) -> None:
    if isinstance(node, dict):
        if node.get("type") == "url" and node.get("url"):
            out.add(node["url"])
        for c in node.get("children", []):
            _bookmark_urls(c, out)


def _count(db: Path, table: str) -> int:
    n = _query(db, f"select count(*) from {table}")
    return n[0][0] if n else 0


def snapshot(profile: Path, engine: str) -> dict:
    """What a profile holds that could be the person's: sets of URLs and counts of records."""
    s: dict = {"bookmarks": set(), "history": set(), "counts": {}, "session_web": False}
    if engine == "chromium":
        bm = profile / "Bookmarks"
        if bm.exists():
            try:
                for r in json.loads(bm.read_text(encoding="utf-8")).get("roots", {}).values():
                    _bookmark_urls(r, s["bookmarks"])
            except (OSError, json.JSONDecodeError):
                s["bookmarks"].add("(unreadable Bookmarks file)")
        s["history"] = {u for (u,) in _query(profile / "History", "select url from urls") if not u.startswith(INTERNAL)}
        wd = profile / "Web Data"
        tables = {r[0] for r in _query(wd, "select name from sqlite_master where type='table'")}
        for t in sorted(tables & WEB_DATA_TABLES):
            s["counts"][f"Web Data/{t}"] = _count(wd, t)
        s["counts"]["saved passwords"] = _count(profile / "Login Data", "logins")
        sessions = profile / "Sessions"
        if sessions.is_dir():
            for f in sessions.iterdir():
                try:
                    data = f.read_bytes()
                except OSError:
                    continue
                if b"http://" in data or b"https://" in data:
                    s["session_web"] = True
    else:
        places = profile / "places.sqlite"
        s["bookmarks"] = {u for (u,) in _query(
            places, "select p.url from moz_bookmarks b join moz_places p on b.fk = p.id where p.url is not null")}
        s["history"] = {u for (u,) in _query(places, "select url from moz_places") if not u.startswith(INTERNAL)}
        s["counts"]["form history"] = _count(profile / "formhistory.sqlite", "moz_formhistory")
        logins = profile / "logins.json"
        n = 0
        if logins.exists():
            try:
                n = len(json.loads(logins.read_text(encoding="utf-8")).get("logins") or [])
            except (OSError, json.JSONDecodeError):
                n = 1
        s["counts"]["saved passwords"] = n
    return s


def findings(baseline: dict, now: dict) -> list[str]:
    """What the profile holds now that it did not hold after its first, empty start."""
    out = []
    new_bm = now["bookmarks"] - baseline["bookmarks"]
    if new_bm:
        out.append(f"{len(new_bm)} new bookmark(s)")
    new_web = now["history"] - baseline["history"]
    if new_web:
        out.append(f"{len(new_web)} new web page(s) in the history")
    for k, v in now["counts"].items():
        if v > baseline["counts"].get(k, 0):
            out.append(f"{v - baseline['counts'].get(k, 0)} new record(s) in {k}")
    if now["session_web"] and not baseline["session_web"]:
        out.append("a web page in the saved session")
    return out


def enforce(found: list[str], shots_dir: Path, profile: Path, what: str) -> None:
    """Foreign data: delete the run's screenshots and the profile, then stop."""
    if not found:
        return
    for png in shots_dir.rglob("*.png"):
        png.unlink(missing_ok=True)
    shutil.rmtree(profile, ignore_errors=True)
    raise SystemExit(
        f"PRIVACY STOP ({what}): the throwaway profile held data the run did not put there "
        f"({'; '.join(found)}). Its screenshots and the profile were deleted."
    )
