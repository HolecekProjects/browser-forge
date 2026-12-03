"""A minimal Marionette client (the protocol Firefox and its forks speak with -marionette), for the
verification campaign. It starts a Gecko browser headless on a throwaway profile (-profile), so no
real profile is opened and no window takes the focus, runs steps and saves screenshots and JSON.
It never changes browser settings itself: Browser Forge does that.

Protocol: length-prefixed JSON. Commands are [0, id, name, params]; answers [1, id, error, result].
"""

from __future__ import annotations

import base64
import json
import os
import socket
import subprocess
import time
from pathlib import Path


class Marionette:
    def __init__(self, port: int = 2828):
        self.port = port
        self.sock: socket.socket | None = None
        self.next_id = 0

    def connect(self, timeout: float = 60) -> dict:
        end = time.time() + timeout
        while True:
            try:
                self.sock = socket.create_connection(("127.0.0.1", self.port), timeout=5)
                self.sock.settimeout(60)
                return self._read()
            except OSError:
                if time.time() > end:
                    raise
                time.sleep(0.5)

    def _read(self):
        buf = b""
        while not buf.endswith(b":"):
            chunk = self.sock.recv(1)
            if not chunk:
                raise ConnectionError("closed")
            buf += chunk
        length = int(buf[:-1])
        data = b""
        while len(data) < length:
            chunk = self.sock.recv(length - len(data))
            if not chunk:
                raise ConnectionError("closed")
            data += chunk
        return json.loads(data)

    def send(self, name: str, params: dict | None = None):
        self.next_id += 1
        msg = json.dumps([0, self.next_id, name, params or {}]).encode()
        self.sock.sendall(str(len(msg)).encode() + b":" + msg)
        while True:
            reply = self._read()
            if isinstance(reply, list) and reply[0] == 1 and reply[1] == self.next_id:
                if reply[2]:
                    raise RuntimeError(f"{name}: {reply[2].get('error')}: {reply[2].get('message')}")
                return reply[3]

    def script(self, js: str, args: list | None = None):
        r = self.send("WebDriver:ExecuteScript", {"script": js, "args": args or []})
        return r.get("value") if isinstance(r, dict) else r

    def context(self, ctx: str) -> None:
        self.send("Marionette:SetContext", {"value": ctx})

    def screenshot(self, out: Path, full: bool = False) -> None:
        r = self.send("WebDriver:TakeScreenshot", {"full": full, "hash": False})
        out.write_bytes(base64.b64decode(r["value"] if isinstance(r, dict) else r))

    def close(self) -> None:
        try:
            self.send("Marionette:Quit", {"flags": ["eForceQuit"]})
        except Exception:
            pass
        try:
            self.sock.close()
        except Exception:
            pass


# Read in the chrome context: what the policy engine loaded, and the effective value of prefs.
STATE_JS = """
const names = arguments[0];
const out = {status: null, active: null, prefs: {}};
try { out.status = Services.policies.status; } catch (e) { out.status = String(e); }
try { out.active = Services.policies.getActivePolicies(); } catch (e) { out.active = null; }
const T = Services.prefs;
const read = (b, n) => { const t = b.getPrefType(n);
  return t === T.PREF_BOOL ? b.getBoolPref(n) : t === T.PREF_INT ? b.getIntPref(n) : t === T.PREF_STRING ? b.getStringPref(n) : null; };
for (const n of names) {
  let v = null, d = null;
  try { v = read(T, n); } catch (e) {}
  try { d = read(T.getDefaultBranch(""), n); } catch (e) {}
  out.prefs[n] = {exists: T.getPrefType(n) !== T.PREF_INVALID, value: v, user: T.prefHasUserValue(n),
                  locked: T.prefIsLocked(n), default: d};
}
// What about:policies lists under Errors: the policy engine's console messages.
try {
  out.errors = Services.console.getMessageArray()
    .map(m => m.message || m.errorMessage || "")
    .filter(s => /polic/i.test(s) && /(error|invalid|unknown|fail|not )/i.test(s));
} catch (e) { out.errors = [String(e)]; }
return JSON.parse(JSON.stringify(out));
"""


def run(exe: str, profile: Path, out: Path, steps: list[dict], pref_names: list[str] | None = None) -> dict:
    """Starts the browser, runs the steps, quits. Steps: {name, url?, wait?, shot?, chrome_shot?, text?}.
    With pref_names, the policy and pref state is saved as state.json first."""
    out.mkdir(parents=True, exist_ok=True)
    profile.mkdir(parents=True, exist_ok=True)
    proc = subprocess.Popen(
        [exe, "-marionette", "-remote-allow-system-access", "-headless", "-no-remote", "-new-instance", "-profile", str(profile)],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        # Newer Gecko wants the environment variable instead of the flag (both are given).
        env=dict(os.environ, MOZ_REMOTE_ALLOW_SYSTEM_ACCESS="1"),
    )
    report: dict = {"exe": exe, "steps": []}
    m = Marionette()
    try:
        report["hello"] = m.connect()
        caps = m.send("WebDriver:NewSession", {"capabilities": {"alwaysMatch": {"acceptInsecureCerts": True}}})
        c = caps.get("capabilities", {}) if isinstance(caps, dict) else {}
        report["browser"] = f"{c.get('browserName')} {c.get('browserVersion')}"
        if pref_names is not None:
            m.context("chrome")
            state = m.script(STATE_JS, [pref_names])
            (out / "state.json").write_text(json.dumps(state, indent=1, ensure_ascii=False), encoding="utf-8")
            m.context("content")
        for s in steps:
            r = {"name": s["name"]}
            try:
                if s.get("url"):
                    m.send("WebDriver:Navigate", {"url": s["url"]})
                time.sleep(s.get("wait", 2.0))
                if s.get("text"):
                    r["text"] = m.script("return document.body ? document.body.innerText : ''")
                    (out / f"{s['name']}.txt").write_text(r["text"] or "", encoding="utf-8")
                if s.get("shot"):
                    m.screenshot(out / f"{s['name']}.png", full=s.get("full", False))
                if s.get("chrome_shot"):
                    m.context("chrome")
                    m.screenshot(out / f"{s['name']}-window.png")
                    m.context("content")
            except Exception as e:  # one step failing does not stop the others
                r["error"] = str(e)[:300]
            report["steps"].append(r)
    except Exception as e:
        report["error"] = str(e)[:300]
    finally:
        m.close()
        try:
            proc.wait(timeout=20)
        except subprocess.TimeoutExpired:
            proc.kill()
        (out / "marionette-report.json").write_text(json.dumps(report, indent=1, ensure_ascii=False), encoding="utf-8")
    return report
