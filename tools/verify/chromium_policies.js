// Runs inside chrome://policy (any Chromium browser): the policies the browser knows and the
// values it loaded, with source, level, scope and any error or warning, exactly as the page
// shows them (the page's own WebUI interface, read only).
(async () => {
  const cr = await import("chrome://resources/js/cr.js");
  const events = [];
  cr.addWebUiListener("policies-updated", (names, values) => events.push({ names, values }));
  chrome.send("listenPoliciesUpdates");
  for (let i = 0; i < 40 && events.length === 0; i++) await new Promise((r) => setTimeout(r, 250));
  await new Promise((r) => setTimeout(r, 1000));
  const last = events[events.length - 1] || {};
  return { names: last.names || null, values: last.values || null };
})()
