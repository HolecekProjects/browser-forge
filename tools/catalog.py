#!/usr/bin/env python3
"""Validate the feature catalog and generate the docs/ reference pages.

Usage:
    python3 tools/catalog.py validate
    python3 tools/catalog.py docs        # validate + regenerate docs/FEATURES.md, BROWSERS.md, VERIFY.md

This is dev tooling only. The real app loads the same YAML files (embedded at build time).
"""
from __future__ import annotations

import fnmatch
import re
import sys
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent
CATALOG = ROOT / "catalog"
DOCS = ROOT / "docs"

RISKS = {"safe", "changes-behavior", "may-break"}
MECHANISMS = {"policies", "prefs", "prefs_file", "defaults", "overrides_cfg", "shortcut", "flags", "userchrome"}
RESERVED = {"verify"}
# Blocks shared by several browsers. A literal `null` policy ("this browser does not get it") is
# only allowed in a browser-specific block (edge, brave, chrome, ...), never in these.
SHARED_BLOCKS = {"chromium", "gecko"}
# `prefs` blocks are written to librewolf.overrides.cfg on browsers that have that capability.
PREFS_TARGETS = {"prefs", "overrides_cfg"}

# Columns of the support matrix in FEATURES.md (label -> browser ids).
MATRIX = {
    "Chrome": ["chrome"],
    "Edge": ["edge"],
    "Brave": ["brave"],
    "Chromium": ["chromium", "ungoogled-chromium"],
    "Firefox": ["firefox"],
    "FF forks": ["librewolf", "waterfox", "floorp", "zen"],
    "Safari": ["safari"],
}

RISK_LABEL = {"safe": "safe", "changes-behavior": "changes behaviour", "may-break": "may break"}


class StrictLoader(yaml.SafeLoader):
    """SafeLoader that rejects duplicate keys (YAML would silently keep the last one)."""


def _strict_mapping(loader, node, deep=False):
    keys = [loader.construct_object(k, deep=deep) for k, _ in node.value]
    dups = sorted({str(k) for k in keys if keys.count(k) > 1})
    if dups:
        raise yaml.constructor.ConstructorError(None, None, f"duplicate key(s) {dups}", node.start_mark)
    return yaml.SafeLoader.construct_mapping(loader, node, deep)


StrictLoader.add_constructor(yaml.resolver.BaseResolver.DEFAULT_MAPPING_TAG, _strict_mapping)


def load(path: Path):
    with path.open(encoding="utf-8") as f:
        return yaml.load(f, Loader=StrictLoader)


def load_catalog():
    browsers = load(CATALOG / "browsers.yaml")
    categories = []
    for p in sorted((CATALOG / "features").glob("*.yaml")):
        data = load(p)
        data["_file"] = p.name
        categories.append(data)
    presets = load(CATALOG / "presets.yaml")
    extensions = load(CATALOG / "extensions.yaml")
    safety = load(CATALOG / "safety.yaml")
    return browsers, categories, presets, extensions, safety


def all_features(categories):
    for cat in categories:
        for feat in cat["features"]:
            yield cat, feat


def has_writes(block) -> bool:
    """True if a mechanism block contains real settings (not only `verify`)."""
    return isinstance(block, dict) and any(k not in RESERVED for k in block)


def collect_verify(obj, path, out):
    if isinstance(obj, dict):
        for k, v in obj.items():
            if k == "verify":
                out.append((path, v))
            else:
                collect_verify(v, f"{path}.{k}" if path else k, out)


def effective_policies(feat, browser) -> dict:
    """Policies the browser really gets: blocks merged in `inherits` order; a `null` removes one."""
    eff = {}
    for key in browser["inherits"]:
        pol = ((feat.get("apply") or {}).get(key) or {}).get("policies")
        if isinstance(pol, dict):
            for name, value in pol.items():
                if name in RESERVED:
                    continue
                if value is None:
                    eff.pop(name, None)
                else:
                    eff[name] = value
    return eff


def support(feat, browser, extensions) -> str:
    """'yes' (writes something), 'todo' (only verify notes), 'no'."""
    if "extensions" in feat:
        if browser["id"] in feat.get("skip_for", []):
            return "no"
        store_map = extensions["browser_store"]
        store = store_map.get(browser["id"]) or (store_map["gecko"] if browser["engine"] == "gecko" else None)
        if not store or "policies" not in browser["capabilities"]:
            return "no"
        ok = all(has_writes(extensions["extensions"][e].get(store, {})) for e in feat["extensions"])
        return "yes" if ok else "todo"
    if "params" in feat and not feat.get("apply"):
        return "yes" if "policies" in browser["capabilities"] else "no"
    state = "no"
    caps = set(browser["capabilities"])
    if "overrides_cfg" in caps:
        caps.add("prefs")
    if "policies" in caps and effective_policies(feat, browser):
        return "yes"
    for key in browser["inherits"]:
        block = (feat.get("apply") or {}).get(key)
        if not block:
            continue
        for mech, content in block.items():
            if mech in RESERVED:
                state = "todo" if state == "no" else state
                continue
            if mech not in caps:
                continue
            if mech == "policies" and has_writes(content):
                continue  # real policies were counted above; if none are left they were all cancelled
            if has_writes(content):
                return "yes"
            state = "todo"
    return state


def flatten_forbidden(safety):
    names, value_rules = set(), {}
    for item in safety["forbidden_policies"]:
        if isinstance(item, dict):
            for k, v in item.items():
                value_rules[k] = set(v)
        else:
            names.add(item)
    return names, value_rules


def validate(browsers, categories, presets, extensions, safety) -> list[str]:
    errors: list[str] = []
    bdefs = browsers["browsers"]
    inherit_keys = {k for b in bdefs for k in b["inherits"]}
    browser_ids = {b["id"] for b in bdefs}
    for b in bdefs:
        vendors = b.get("registry_vendors", [])
        if not isinstance(vendors, list) or not all(isinstance(v, str) and v for v in vendors):
            errors.append(f"{b['id']}: registry_vendors must be a list of vendor names")

    ids = {}
    for cat, feat in all_features(categories):
        fid = feat.get("id")
        if not fid:
            errors.append(f"{cat['_file']}: feature without id")
            continue
        if fid in ids:
            errors.append(f"duplicate feature id {fid}")
        ids[fid] = feat
        if feat.get("risk") not in RISKS:
            errors.append(f"{fid}: invalid risk {feat.get('risk')!r}")
        if not feat.get("title"):
            errors.append(f"{fid}: missing title")
        for key, block in (feat.get("apply") or {}).items():
            if key not in inherit_keys:
                errors.append(f"{fid}: apply key {key!r} is not inherited by any browser")
            if not isinstance(block, dict):
                errors.append(f"{fid}.{key}: block must be a mapping")
                continue
            for mech in block:
                if mech not in MECHANISMS | RESERVED:
                    errors.append(f"{fid}.{key}: unknown mechanism {mech!r}")
            pols = block.get("policies")
            if key in SHARED_BLOCKS and isinstance(pols, dict):
                for name, value in pols.items():
                    if value is None and name not in RESERVED:
                        errors.append(f"{fid}.{key}: null policy {name} is only allowed in a browser-specific block "
                                      f"(it means 'this browser does not get it'), not in the shared '{key}' block")
        for ext in feat.get("extensions", []):
            if ext not in extensions["extensions"]:
                errors.append(f"{fid}: unknown extension {ext!r}")
        for sup in feat.get("supersedes", []):
            if sup not in [f.get("id") for _, f in all_features(categories)]:
                errors.append(f"{fid}: supersedes unknown feature {sup!r}")
        for sid in feat.get("skip_for", []):
            if sid not in browser_ids:
                errors.append(f"{fid}: skip_for unknown browser {sid!r}")

    for fid, feat in ids.items():
        for other in feat.get("conflicts_with", []):
            if other not in ids:
                errors.append(f"{fid}: conflicts_with unknown feature {other!r}")
            elif fid not in ids[other].get("conflicts_with", []):
                errors.append(f"{fid}: conflict with {other} is not symmetric")

    # Safety rules.
    names, value_rules = flatten_forbidden(safety)
    patterns = [re.compile(p) for p in safety["forbidden_patterns"]]
    pref_globs = safety["forbidden_prefs"]
    for fid, feat in ids.items():
        for key, block in (feat.get("apply") or {}).items():
            for mech, content in block.items():
                if mech in RESERVED or not isinstance(content, dict):
                    continue
                for name, value in content.items():
                    if name in RESERVED:
                        continue
                    if mech == "policies":
                        if name in names or any(p.fullmatch(name) for p in patterns):
                            errors.append(f"SAFETY {fid}: forbidden policy {name}")
                        if name in value_rules and value in value_rules[name]:
                            errors.append(f"SAFETY {fid}: forbidden value {name}={value}")
                    if mech in PREFS_TARGETS and any(fnmatch.fnmatch(name, g) for g in pref_globs):
                        errors.append(f"SAFETY {fid}: forbidden pref {name}")
                    switches = value if (mech == "shortcut" and name == "args") else ([name] if mech == "flags" else [])
                    for sw in switches if isinstance(switches, list) else []:
                        sw = sw if sw.startswith("-") else "--" + sw
                        if any(fnmatch.fnmatch(sw, g) for g in safety.get("forbidden_switches", [])):
                            errors.append(f"SAFETY {fid}: forbidden switch {sw}")

    # Presets.
    all_sets = {**presets["presets"], **presets.get("addons", {})}
    for pid, pdef in all_sets.items():
        if pdef.get("extends") and pdef["extends"] not in presets["presets"]:
            errors.append(f"preset {pid}: extends unknown preset {pdef['extends']!r}")
        for pattern in pdef.get("include", []):
            matched = [f for f in ids if fnmatch.fnmatch(f, pattern)]
            if not matched:
                errors.append(f"preset {pid}: {pattern!r} matches no feature")
    for pid, pdef in presets["presets"].items():
        if pdef.get("allow_may_break"):
            continue
        for fid in expand_preset(pid, presets, ids):
            if ids[fid]["risk"] == "may-break":
                errors.append(f"preset {pid}: includes may-break feature {fid}")
    # Two features in one preset must not write different values to the same setting,
    # unless one of them `supersedes` the other.
    combos = [[p] for p in presets["presets"]] + [[top, a] for a in presets.get("addons", {})
                                                    for top in ("fortress",) if top in presets["presets"]]
    for combo in combos:
        fids = []
        for p in combo:
            fids += [f for f in expand_preset(p, presets, ids) if f not in fids]
        seen = {}
        for fid in fids:
            for key, block in (ids[fid].get("apply") or {}).items():
                for mech, content in block.items():
                    if mech in RESERVED or not isinstance(content, dict):
                        continue
                    for name, value in content.items():
                        if name in RESERVED or (isinstance(value, str) and "{" in value):
                            continue
                        slot = (key, mech, name)
                        if slot in seen and not mergeable(seen[slot][1], value):
                            other = seen[slot][0]
                            if other not in ids[fid].get("supersedes", []) and fid not in ids[other].get("supersedes", []):
                                errors.append(f"preset {'+'.join(combo)}: {other} and {fid} both set {key}.{name} "
                                              f"({seen[slot][1]!r} vs {value!r})")
                        seen[slot] = (fid, value)
    for pid in presets["presets"]:
        conflicts = [(a, b) for a in expand_preset(pid, presets, ids)
                     for b in ids[a].get("conflicts_with", []) if b in expand_preset(pid, presets, ids)]
        for a, b in conflicts:
            errors.append(f"preset {pid}: contains conflicting {a} and {b}")
    return errors


def mergeable(a, b) -> bool:
    """Object policies are deep-merged by the planner and lists are unioned; scalars must match."""
    if isinstance(a, dict) and isinstance(b, dict):
        return all(mergeable(a[k], b[k]) for k in a.keys() & b.keys())
    if isinstance(a, list) and isinstance(b, list):
        return True
    return a == b


def expand_preset(pid, presets, ids) -> list[str]:
    pdef = presets["presets"].get(pid) or presets["addons"][pid]
    out = expand_preset(pdef["extends"], presets, ids) if pdef.get("extends") else []
    for pattern in pdef.get("include", []):
        for f in ids:
            if fnmatch.fnmatch(f, pattern) and f not in out:
                out.append(f)
    return out


def preset_of(fid, presets, ids):
    for pid in presets["presets"]:
        if fid in expand_preset(pid, presets, ids):
            return pid
    for aid in presets.get("addons", {}):
        if fid in expand_preset(aid, presets, ids):
            return f"+{aid}"
    return "opt-in"


def fmt_value(v):
    if isinstance(v, (dict, list)):
        return "`" + yaml.safe_dump(v, default_flow_style=True, width=1000).strip() + "`"
    if isinstance(v, bool):
        return "`" + str(v).lower() + "`"
    if v == "":
        return '`""`'
    return f"`{v}`"


def gen_features(browsers, categories, presets, extensions) -> str:
    bmap = {b["id"]: b for b in browsers["browsers"]}
    ids = {f["id"]: f for _, f in all_features(categories)}
    icon = {"yes": "✅", "todo": "🔍", "no": "—"}

    lines = [
        "# Feature catalog",
        "",
        "> Generated by `python3 tools/catalog.py docs` from `catalog/`. Do not edit by hand.",
        "",
        "✅ implemented in the catalog · 🔍 planned, setting still needs to be found or verified · — not applicable",
        "",
        "Preset column shows the lowest preset that includes the feature (`minimal` ⊂ `balanced` ⊂ `privacy` ⊂ `paranoid` ⊂ `hardened` ⊂ `fortress`; `+performance` / `+customization` are add-ons; `opt-in` = only selectable manually, usually because it needs your choice).",
        "",
    ]
    total = sum(len(c["features"]) for c in categories)
    lines.append(f"**{total} features in {len(categories)} categories.**")
    lines.append("")
    order = ["telemetry", "ai", "promotions", "privacy", "security", "hardening", "accounts", "interface", "appearance", "behavior", "performance", "search", "extensions"]
    cats = sorted(categories, key=lambda c: order.index(c["category"]) if c["category"] in order else 99)

    lines.append("## Contents")
    for c in cats:
        anchor = re.sub(r"[^a-z0-9 -]", "", c["title"].lower()).replace(" ", "-")
        lines.append(f"- [{c['title']}](#{anchor}) ({len(c['features'])})")
    lines.append("")

    for c in cats:
        lines += [f"## {c['title']}", ""]
        header = "| Feature | Risk | Preset | " + " | ".join(MATRIX) + " |"
        lines += [header, "|" + "---|" * (3 + len(MATRIX))]
        for f in c["features"]:
            cells = []
            for label, bids in MATRIX.items():
                states = [support(f, bmap[b], extensions) for b in bids]
                st = "yes" if "yes" in states else ("todo" if "todo" in states else "no")
                cells.append(icon[st])
            lines.append(f"| **{f['title']}**<br>`{f['id']}` | {RISK_LABEL[f['risk']]} | {preset_of(f['id'], presets, ids)} | " + " | ".join(cells) + " |")
        lines.append("")
        lines.append("<details><summary>Exact settings</summary>")
        lines.append("")
        for f in c["features"]:
            lines.append(f"#### `{f['id']}` – {f['title']}")
            if f.get("description"):
                lines.append(f["description"])
            lines.append("")
            for n in f.get("notes", []):
                lines.append(f"- ⚠️ {n}")
            if f.get("conflicts_with"):
                lines.append(f"- Conflicts with: {', '.join('`'+x+'`' for x in f['conflicts_with'])}")
            if f.get("params"):
                for p in f["params"]:
                    choices = ", ".join(p.get("choices", {}).keys()) if p.get("choices") else p["type"]
                    lines.append(f"- Parameter `{p['id']}`: {choices} (default `{p.get('default')}`)")
            if f.get("extensions"):
                lines.append(f"- Installs: {', '.join(extensions['extensions'][e]['name'] for e in f['extensions'])}")
                if f.get("skip_for"):
                    lines.append(f"- Skipped for: {', '.join(f['skip_for'])}")
            for key, block in (f.get("apply") or {}).items():
                for mech, content in block.items():
                    if mech in RESERVED:
                        lines.append(f"- **{key}** 🔍 {content}")
                        continue
                    if not has_writes(content):
                        lines.append(f"- **{key}** `{mech}` 🔍 {content.get('verify', '')}")
                        continue
                    items = ", ".join(f"`{k}` = {fmt_value(v)}" for k, v in content.items() if k not in RESERVED)
                    lines.append(f"- **{key}** `{mech}`: {items}")
                    if "verify" in content:
                        lines.append(f"  - 🔍 {content['verify']}")
            lines.append("")
        lines.append("</details>")
        lines.append("")
    return "\n".join(lines)


def gen_browsers(browsers) -> str:
    lines = [
        "# Supported browsers",
        "",
        "> Generated from `catalog/browsers.yaml`. Do not edit by hand.",
        "",
        "| Browser | Engine | Adapter | Writes | Phase | Verified |",
        "|---|---|---|---|---|---|",
    ]
    for b in browsers["browsers"]:
        lines.append(f"| {b['name']} | {b['engine']} | `{b['adapter']}` | {', '.join(b['capabilities'])} | {b['phase']} | {'yes' if b['verified'] else 'no'} |")
    lines += ["", "## Paths", ""]
    for b in browsers["browsers"]:
        lines.append(f"### {b['name']}")
        for field in ("policy_store", "overrides_cfg", "install_dir", "user_data", "profiles"):
            if field in b:
                lines.append(f"- **{field}**")
                for os_, path in b[field].items():
                    lines.append(f"  - {os_}: `{path}`")
        for n in b.get("notes", []):
            lines.append(f"- ⚠️ {n}")
        lines.append("")
    lines += ["## Not supported", "", "| Browser | Reason |", "|---|---|"]
    for e in browsers["excluded"]:
        lines.append(f"| {e['id']} | {e['reason']} |")
    lines.append("")
    return "\n".join(lines)


def gen_verify(browsers, categories, extensions) -> str:
    lines = [
        "# Open research items",
        "",
        "> Generated from every `verify:` note in `catalog/`. Each item must be tested on a real install before the feature is marked done.",
        "",
        "## Unverified browsers",
        "",
    ]
    for b in browsers["browsers"]:
        if not b["verified"]:
            lines.append(f"- [ ] **{b['name']}** – paths and policy support")
    lines += [
        "",
        "## Notes from the test install",
        "",
        "- [ ] **Firefox ESR** – shares its install folder, layout and `policies.json` location with Firefox. Not verified on a real install.",
        "- [ ] **ungoogled-chromium** – shares the policy paths with Chromium; only the flags differ. Not verified on a real install.",
        "- [ ] **Waterfox – `distribution` after an update** – Browser Forge creates `distribution/policies.json` (and the `distribution` folder) in the install directory. Whether an update of Waterfox keeps them is not verified: after the next update check that the file is still there and `about:policies` lists the policies. Also open: that `about:policies` shows the written policies as active, and that the `user.js` block survives Waterfox restarts (Betterfox reports Waterfox sometimes resetting prefs).",
        "- [ ] **Shortcuts: icon refresh** – a changed `IconLocation` is read by Windows when the shortcut is shown; whether Explorer shows it at once for a taskbar pin or needs an Explorer restart / sign-out (icon cache) is not verified.",
        "- [ ] **Shortcuts: Windows 11 Start pins** – pins on the Start menu are not `.lnk` files; whether they follow a changed Start menu shortcut is not verified.",
        "- [ ] **Shortcuts: launchers and the taskbar** – launchers keep the AppUserModelID of the shortcut they were copied from. Whether a profile launcher is grouped with the main window on the taskbar (Firefox family) or gets its own button is not verified.",
        "- [ ] **Shortcuts: updates** – whether a browser update or reinstall recreates its shortcuts (and so loses the custom icon) is not verified; `apply` is safe to run again.",
        "- Both are left out of `tools/collect/install-test-browsers.ps1`: their winget packages install into the same folder as Firefox and Chromium and conflict with them (ESR overwrites Firefox; the ungoogled installer exits with code 4 because a newer Chromium is already there).",
    ]
    lines += ["", "## Features", ""]
    for cat, f in all_features(categories):
        notes = []
        collect_verify(f.get("apply") or {}, "", notes)
        for path, note in notes:
            lines.append(f"- [ ] `{f['id']}` ({path}) – {note}")
    lines += ["", "## Extensions", ""]
    for eid, e in extensions["extensions"].items():
        notes = []
        collect_verify(e, eid, notes)
        for path, note in notes:
            lines.append(f"- [ ] `{path}` – {note}")
    lines.append("")
    return "\n".join(lines)


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "validate"
    data = load_catalog()
    errors = validate(*data)
    if errors:
        print("Catalog errors:")
        for e in errors:
            print("  -", e)
        sys.exit(1)
    browsers, categories, presets, extensions, _ = data
    n = sum(len(c["features"]) for c in categories)
    print(f"OK: {n} features, {len(browsers['browsers'])} browsers, {len(presets['presets'])} presets")
    if cmd == "docs":
        DOCS.mkdir(exist_ok=True)
        (DOCS / "FEATURES.md").write_text(gen_features(browsers, categories, presets, extensions), encoding="utf-8")
        (DOCS / "BROWSERS.md").write_text(gen_browsers(browsers), encoding="utf-8")
        (DOCS / "VERIFY.md").write_text(gen_verify(browsers, categories, extensions), encoding="utf-8")
        print("docs regenerated")


if __name__ == "__main__":
    main()
