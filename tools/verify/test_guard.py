"""Tests of the privacy guard on synthetic profiles (made-up data only).

    python -m unittest tools/verify/test_guard.py
"""

import json
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import guard  # noqa: E402


def db(path: Path, sql: list[str]) -> None:
    con = sqlite3.connect(path)
    for s in sql:
        con.execute(s)
    con.commit()
    con.close()


def chromium_profile(root: Path, foreign: bool) -> Path:
    p = root / "Default"
    p.mkdir(parents=True)
    children = [{"type": "url", "name": "x", "url": "https://example.test/"}] if foreign else []
    (p / "Bookmarks").write_text(json.dumps({"roots": {"bookmark_bar": {"type": "folder", "children": children}}}))
    db(p / "History", ["create table urls (id integer primary key, url text)",
                       "insert into urls (url) values ('chrome://policy/')"]
       + (["insert into urls (url) values ('https://shop.example.test/login')"] if foreign else []))
    db(p / "Web Data", ["create table autofill (name text, value text)"]
       + (["insert into autofill values ('email', 'someone@example.test')"] if foreign else []))
    db(p / "Login Data", ["create table logins (origin_url text)"]
       + (["insert into logins values ('https://example.test')"] if foreign else []))
    (p / "Sessions").mkdir()
    (p / "Sessions" / "Session_1").write_bytes(b"\x00chrome://newtab/\x00" + (b"https://example.test/" if foreign else b""))
    return p


def gecko_profile(root: Path, foreign: bool) -> Path:
    root.mkdir(parents=True)
    db(root / "places.sqlite", [
        "create table moz_places (id integer primary key, url text)",
        "create table moz_bookmarks (id integer primary key, fk integer)",
        "insert into moz_places (id, url) values (1, 'https://www.mozilla.org/about/')",
        "insert into moz_bookmarks (fk) values (1)",  # a default bookmark of the browser
    ] + (["insert into moz_places (id, url) values (2, 'https://bank.example.test/')",
          "insert into moz_bookmarks (fk) values (2)"] if foreign else []))
    db(root / "formhistory.sqlite", ["create table moz_formhistory (fieldname text, value text)"]
       + (["insert into moz_formhistory values ('email', 'someone@example.test')"] if foreign else []))
    (root / "logins.json").write_text(json.dumps({"logins": [{"hostname": "x"}] if foreign else []}))
    return root


class GuardTest(unittest.TestCase):
    def test_a_clean_chromium_profile_has_no_findings(self):
        with tempfile.TemporaryDirectory() as t:
            p = chromium_profile(Path(t) / "a", foreign=False)
            base = guard.snapshot(p, "chromium")
            self.assertEqual(guard.findings(base, guard.snapshot(p, "chromium")), [])

    def test_copied_chromium_data_is_found(self):
        with tempfile.TemporaryDirectory() as t:
            base = guard.snapshot(chromium_profile(Path(t) / "a", foreign=False), "chromium")
            now = guard.snapshot(chromium_profile(Path(t) / "b", foreign=True), "chromium")
            f = " | ".join(guard.findings(base, now))
            for what in ("bookmark", "history", "Web Data/autofill", "saved passwords", "session"):
                self.assertIn(what, f)

    def test_gecko_default_bookmarks_are_not_foreign_but_new_data_is(self):
        with tempfile.TemporaryDirectory() as t:
            clean = gecko_profile(Path(t) / "a", foreign=False)
            base = guard.snapshot(clean, "gecko")
            self.assertEqual(guard.findings(base, guard.snapshot(clean, "gecko")), [])
            now = guard.snapshot(gecko_profile(Path(t) / "b", foreign=True), "gecko")
            f = " | ".join(guard.findings(base, now))
            for what in ("bookmark", "history", "form history", "saved passwords"):
                self.assertIn(what, f)

    def test_enforce_deletes_the_screenshots_and_the_profile(self):
        with tempfile.TemporaryDirectory() as t:
            shots = Path(t) / "out" / "after"
            shots.mkdir(parents=True)
            (shots / "newtab-window.png").write_bytes(b"png")
            (shots / "policies.json").write_text("{}")
            prof = chromium_profile(Path(t) / "udd", foreign=True).parent
            with self.assertRaises(SystemExit) as stop:
                guard.enforce(["1 new bookmark(s)"], Path(t) / "out", prof, "test")
            self.assertIn("PRIVACY STOP", str(stop.exception))
            self.assertFalse((shots / "newtab-window.png").exists())
            self.assertTrue((shots / "policies.json").exists())
            self.assertFalse(prof.exists())

    def test_nothing_found_does_nothing(self):
        with tempfile.TemporaryDirectory() as t:
            shot = Path(t) / "a.png"
            shot.write_bytes(b"png")
            guard.enforce([], Path(t), Path(t) / "none", "test")
            self.assertTrue(shot.exists())


if __name__ == "__main__":
    unittest.main()
