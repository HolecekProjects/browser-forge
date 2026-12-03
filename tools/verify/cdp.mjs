// A minimal Chrome DevTools Protocol client (Node 22+, global WebSocket and fetch), for the
// verification campaign (docs/VERIFICATION). It starts a Chromium browser on a throwaway
// profile (--user-data-dir), so no real profile is ever opened, runs a list of steps and saves
// screenshots and JSON. It never writes browser settings itself: Browser Forge does that.
//
//   node tools/verify/cdp.mjs <exe> <user-data-dir> <out-dir> <steps.json>
//
// steps.json: [{ "name": "policy", "url": "chrome://policy", "wait": 3000,
//                "eval": "<JS expression>" or "evalFile": "<file with one>", "shot": true }, ...]

import { spawn, spawnSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [exe, dataDir, outDir, stepsFile] = process.argv.slice(2);
if (!stepsFile) {
  console.error("usage: node cdp.mjs <exe> <user-data-dir> <out-dir> <steps.json>");
  process.exit(2);
}
const steps = JSON.parse(readFileSync(stepsFile, "utf8"));
const port = 9300 + Math.floor(Math.random() * 500);
mkdirSync(outDir, { recursive: true });

// HEADLESS=1: no window at all (nothing takes the focus from what the person is doing); the
// pages, policies and preferences are the same, only window screenshots are not possible.
const extraArgs = (process.env.CDP_ARGS || "").split(" ").filter(Boolean);
if (process.env.HEADLESS === "1") extraArgs.push("--headless=new");
const child = spawn(
  exe,
  [
    `--user-data-dir=${dataDir}`,
    `--remote-debugging-port=${port}`,
    "--window-size=1280,900",
    ...extraArgs,
    "about:blank",
  ],
  { stdio: "ignore", detached: false },
);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function pageTarget() {
  for (let i = 0; i < 60; i++) {
    try {
      // A fresh tab of our own answers in every browser (Vivaldi's first tab does not).
      if (i >= 4) {
        const fresh = await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" });
        if (fresh.ok) {
          const t = await fresh.json();
          if (t.webSocketDebuggerUrl) return t;
        }
      }
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      // The tab, not a browser UI drawn as a page (Vivaldi's UI is a chrome-extension:// page).
      const pages = list.filter((t) => t.type === "page" && t.webSocketDebuggerUrl);
      const page =
        pages.find((t) => t.url === "about:blank") ||
        pages.find((t) => !t.url.startsWith("chrome-extension://"));
      if (page) return page;
    } catch {}
    await sleep(500);
  }
  throw new Error("no page target: the browser did not open its debugging port");
}

function connect(url) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    let id = 0;
    const pending = new Map();
    ws.onmessage = (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && pending.has(msg.id)) {
        const { res, rej } = pending.get(msg.id);
        pending.delete(msg.id);
        msg.error ? rej(new Error(JSON.stringify(msg.error))) : res(msg.result);
      }
    };
    ws.onerror = reject;
    // A closed socket (the browser closed the page) fails what is still waiting, so the run
    // goes on to the report instead of hanging.
    ws.onclose = () => {
      for (const { rej } of pending.values()) rej(new Error("the page closed the connection"));
      pending.clear();
    };
    ws.onopen = () =>
      resolve({
        send: (method, params = {}) =>
          new Promise((res, rej) => {
            const n = ++id;
            // No answer in 30 s fails the call (a hidden page never sends a screenshot).
            const timer = setTimeout(() => {
              pending.delete(n);
              rej(new Error(`${method} timed out`));
            }, 30000);
            pending.set(n, {
              res: (v) => (clearTimeout(timer), res(v)),
              rej: (e) => (clearTimeout(timer), rej(e)),
            });
            ws.send(JSON.stringify({ id: n, method, params }));
          }),
        close: () => ws.close(),
      });
  });
}

const report = { exe, steps: [] };
// Whatever happens (a target that closes, a socket error), the report is written.
function writeReport() {
  try {
    writeFileSync(join(outDir, "cdp-report.json"), JSON.stringify(report, null, 2));
  } catch {}
}
process.on("uncaughtException", (e) => {
  report.error = `uncaught: ${e}`;
  writeReport();
  try { child.kill(); } catch {}
  process.exit(0);
});
process.on("unhandledRejection", (e) => {
  report.error = `unhandled: ${e}`;
  writeReport();
  try { child.kill(); } catch {}
  process.exit(0);
});
let cdp;
try {
  const target = await pageTarget();
  cdp = await connect(target.webSocketDebuggerUrl);
  // Not needed for navigate/evaluate/screenshot; some browsers (Vivaldi headless) never answer it.
  await cdp.send("Page.enable").catch(() => {});
  // Downloads (the policy page's "Export to JSON") go to the output folder.
  await cdp
    .send("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: outDir.replace(/\//g, "\\") })
    .catch(() => cdp.send("Page.setDownloadBehavior", { behavior: "allow", downloadPath: outDir }));
  await cdp.send("Runtime.enable").catch(() => {});
  const version = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
  report.browser = version.Browser;
  report.userAgent = version["User-Agent"];
  for (const s of steps) {
    const r = { name: s.name, url: s.url };
    try {
      if (s.url) {
        await cdp.send("Page.navigate", { url: s.url });
      }
      await sleep(s.wait ?? 2500);
      const expression = s.evalFile ? readFileSync(s.evalFile, "utf8") : s.eval;
      if (expression) {
        const out = await Promise.race([
          cdp.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }),
          sleep(20000).then(() => ({ exceptionDetails: { exception: { description: "timed out" } } })),
        ]);
        r.value = out.result?.value;
        if (out.exceptionDetails) r.error = out.exceptionDetails.exception?.description;
        writeFileSync(join(outDir, `${s.name}.json`), JSON.stringify(r.value ?? null, null, 2));
      }
      if (s.winshot && process.env.HEADLESS !== "1") {
        // The whole window with the browser UI (tabs, toolbars, side panel).
        const here = dirname(fileURLToPath(import.meta.url));
        const out = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
          resolve(here, "winshot.ps1"), "-ProcessId", String(child.pid), "-Out",
          join(outDir, `${s.name}-window.png`)], { encoding: "utf8" });
        r.window = out.status === 0 ? `${s.name}-window.png` : undefined;
        if (out.status !== 0) r.windowError = (out.stderr || out.stdout || "").trim().slice(0, 300);
      }
      if (s.shot) {
        const shot = await cdp.send("Page.captureScreenshot", {
          format: "png",
          captureBeyondViewport: !!s.full,
        });
        writeFileSync(join(outDir, `${s.name}.png`), Buffer.from(shot.data, "base64"));
        r.screenshot = `${s.name}.png`;
      }
    } catch (e) {
      r.error = String(e);
    }
    report.steps.push(r);
  }
} catch (e) {
  report.error = String(e);
} finally {
  try {
    await cdp?.send("Browser.close");
  } catch {}
  cdp?.close();
  await sleep(1500);
  try {
    child.kill();
  } catch {}
  writeReport();
  console.log(JSON.stringify({ browser: report.browser, error: report.error, steps: report.steps.map((s) => [s.name, s.error ?? "ok"]) }));
  process.exit(0);
}
