#!/usr/bin/env python3
"""Build raw inventories of everything a browser lets you configure.

Reads upstream sources (cloned separately, see research/README.md) and writes
CSV files into research/. These are the *raw* lists; the curated catalog in
catalog/ is built from them by hand.

Usage:
    python3 tools/inventory.py <sources-dir>   # rebuild research/*.csv
    python3 tools/inventory.py chromium-policies <sources-dir>   # rebuild only chromium-/brave-policies.csv
    python3 tools/inventory.py edge-admx       # rebuild research/edge-policies.csv from research/msedge.admx
    python3 tools/inventory.py check           # check catalog names against research/*.csv
    python3 tools/inventory.py check-extensions  # check extension IDs against the live stores
"""
import csv
import html
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "research"
# The only OS browser-forge plans for today (Windows registry policies); a policy that does not exist
# there must not be planned. Firefox/Gecko policies are not platform-tagged in the inventory.
TARGET_OS = "win"

# (feature, policy) pairs that plan a deprecated Chromium policy although the feature has none of its
# replacements. Listed so the check can be an error for everything new; each entry is a TODO.
DEPRECATED_WITHOUT_REPLACEMENT = {
    ("privacy.ad-topics", "PrivacySandboxPromptEnabled"),
    ("privacy.ad-topics", "PrivacySandboxAdTopicsEnabled"),
    ("privacy.ad-topics", "PrivacySandboxSiteEnabledAdsEnabled"),
    ("privacy.ad-topics", "PrivacySandboxAdMeasurementEnabled"),
}
DESKTOP = ("chrome.", "chrome.*", "chrome.win", "chrome.linux", "chrome.mac")


def write(name, header, rows):
    OUT.mkdir(exist_ok=True)
    rows = sorted(rows, key=lambda r: [str(x).lower() for x in r])
    with (OUT / name).open("w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(header)
        w.writerows(rows)
    print(f"{name}: {len(rows)}")
    return rows


def clean(s):
    s = re.sub(r"<ph name=\"[^\"]*\">([^<]*)(<ex>[^<]*</ex>)?</ph>", r"\1", s or "")
    return " ".join(s.split())


def platforms(supported):
    out = set()
    for s in supported or []:
        p = s.split(":")[0]
        if p in ("chrome.*",):
            out |= {"win", "mac", "linux"}
        elif p.startswith("chrome."):
            # `chrome.win7` is how the templates say "Windows 7 and later", i.e. Windows.
            out.add(p.split(".")[1].replace("win7", "win"))
    return "/".join(sorted(out))


CHROMIUM_COLUMNS = ["policy", "group", "caption", "type", "platforms", "status", "tags", "cloud_only", "replaced_by"]
PH_POLICY = re.compile(r'<ph name="[^"]*">(\w+)</ph>')


def chromium_yaml(defs_dir):
    """One row per Chromium-style policy definition (desktop only).

    `cloud_only` is `yes` when the definition says `features: cloud_only: true`: the browser only
    accepts the policy from cloud management, a registry value is ignored. `replaced_by` lists the
    policies a deprecated policy's text points to (`<ph name=...>OtherPolicy</ph>`), if they exist.
    """
    parsed = []
    for f in sorted(Path(defs_dir).rglob("*.yaml")):
        if f.name.startswith(".") or f.name in ("policy_atomic_groups.yaml",):
            continue
        try:
            d = yaml.safe_load(f.read_text(encoding="utf-8"))
        except yaml.YAMLError:
            continue
        if not isinstance(d, dict) or "caption" not in d or d.get("type") == "group":
            continue
        parsed.append((f, d))
    known = {f.stem for f, _ in parsed}
    rows = []
    for f, d in parsed:
        plat = platforms(d.get("supported_on"))
        if not plat:
            continue  # ChromeOS / mobile only
        desk = [s for s in d.get("supported_on", []) if s.startswith("chrome.")]
        removed = desk and all(not s.endswith("-") for s in desk)
        status = "removed" if removed else "deprecated" if d.get("deprecated") else ""
        cloud_only = "yes" if (d.get("features") or {}).get("cloud_only") else ""
        replaced = []
        if status == "deprecated":
            replaced = sorted({n for n in PH_POLICY.findall(str(d.get("desc", ""))) if n in known and n != f.stem})
        rows.append([f.stem, f.parent.name, clean(d["caption"]), d.get("type", ""), plat, status,
                     ",".join(d.get("tags") or []), cloud_only, ",".join(replaced)])
    return rows


EDGE_ADMX = OUT / "msedge.admx"
EDGE_COLUMNS = ["policy", "group", "class", "type", "range", "levels", "supported", "key", "status"]


def _local(tag):
    return tag.rsplit("}", 1)[-1]


def _value(node):
    """The literal inside an ADMX <value>/<enabledValue>/... node (decimal or string)."""
    for child in node:
        return child.get("value") if child.get("value") is not None else (child.text or "")
    return ""


def _element(el):
    """(type, range) of one ADMX <elements> child."""
    kind = _local(el.tag)
    if kind == "decimal":
        lo, hi = el.get("minValue"), el.get("maxValue")
        return "integer", f"{lo if lo is not None else ''}..{hi if hi is not None else ''}" if (lo or hi) else ""
    if kind == "text":
        return "string", ""
    if kind == "multiText":
        return "multitext", ""
    if kind == "list":
        return "list", ""
    if kind == "boolean":
        t = el.find("{*}trueValue")
        f = el.find("{*}falseValue")
        return "boolean", f"{_value(t) if t is not None else '1'}/{_value(f) if f is not None else '0'}"
    if kind == "enum":
        return "enum", "|".join(_value(i.find("{*}value")) for i in el.findall("{*}item"))
    return kind, ""


def edge(admx_file, previous_status=None):
    """One row per policy that msedge.admx defines, which means one that exists on Windows.

    The ADMX gives name, category, class (Both/Machine/User), registry key, and the type and range
    of the value. A policy that can also be set as Recommended appears twice (`X` under the Edge key
    and `X_recommended` under its Recommended subkey); the two are folded into one row
    whose `levels` says which exist, so `recommended` means the policy has no Mandatory form.
    `supported` is the ADMX `supportedOn` reference (`SUPPORTED_WIN7_V147`, `OBSOLETE_WIN7_V99_V130`).
    The ADMX has no captions (those are in the ADML) and no deprecation marker, so `deprecated` is
    carried over from the previous CSV; `obsolete` comes from the ADMX itself.
    """
    text = Path(admx_file).read_bytes().decode("utf-16")
    root = ET.fromstring(text.split("?>", 1)[1])
    by_name = {}
    for pol in root.findall(".//{*}policy"):
        name = pol.get("name")
        level = "recommended" if name.endswith("_recommended") else "mandatory"
        base = name[: -len("_recommended")] if level == "recommended" else name
        entry = by_name.setdefault(base, {})
        entry[level] = pol
    rows = []
    for name, forms in by_name.items():
        pol = forms["mandatory"] if "mandatory" in forms else forms["recommended"]
        group = pol.find("{*}parentCategory")
        support = pol.find("{*}supportedOn")
        supported = support.get("ref", "") if support is not None else ""
        elements = pol.find("{*}elements")
        if elements is None or not len(elements):
            on, off = pol.find("{*}enabledValue"), pol.find("{*}disabledValue")
            kind, rng = "boolean", f"{_value(on) if on is not None else '1'}/{_value(off) if off is not None else '0'}"
        else:
            parts = [_element(e) for e in elements]
            kind = "+".join(p[0] for p in parts)
            rng = ";".join(p[1] for p in parts) if len(parts) > 1 else parts[0][1]
        status = "obsolete" if supported.startswith("OBSOLETE") else (previous_status or {}).get(name, "")
        if status == "obsolete" and not supported.startswith("OBSOLETE"):
            status = ""
        rows.append([name, (group.get("ref") if group is not None else "").removesuffix("_recommended"),
                     pol.get("class", ""), kind, rng, "+".join(l for l in ("mandatory", "recommended") if l in forms), supported,
                     pol.get("key", ""), status])
    return rows


def previous_edge_status():
    path = OUT / "edge-policies.csv"
    if not path.exists():
        return {}
    with path.open(encoding="utf-8") as f:
        return {r["policy"]: r["status"] for r in csv.DictReader(f) if r.get("status") == "deprecated"}


def firefox_policies(docs_dir):
    rows = []
    for f in sorted(Path(docs_dir).glob("*.mdx")):
        fm = f.read_text(encoding="utf-8").split("---")[1]
        d = yaml.safe_load(fm)
        rows.append([d["title"], d.get("category", ""), d.get("description", "")])
    return rows


PREF_RE = re.compile(r'^\s*(//\s*)?(user_pref|pref|lockPref|defaultPref)\(\s*"([^"]+)"\s*,\s*(.+?)\s*\)\s*;')


def js_prefs(path, source):
    rows, section = [], ""
    for line in Path(path).read_text(encoding="utf-8", errors="replace").splitlines():
        s = line.strip()
        h = re.match(r"^/\*\*?\s*\[?SECTION:?\s*(\d+)\]?:?\s*(.*?)\s*(\*\*/|\*/)?$", s) or re.match(r"^/\*\*\*\s*(\d+)?:?\s*(.*?)\s*\*\*\*/$", s) or re.match(r"^/\*\*\*+\s*(\S.*?)\s*\*+$", s)
        if h:
            section = " ".join(g for g in h.groups() if g and not g.startswith("*")).strip()
        m = PREF_RE.match(line)
        if m:
            rows.append([m.group(3), m.group(4).strip(), "commented" if m.group(1) else m.group(2), section[:80], source])
    return rows


def zen_prefs(prefs_dir):
    rows = []
    for f in sorted(Path(prefs_dir).rglob("*.yaml")):
        for p in yaml.safe_load(f.read_text(encoding="utf-8")) or []:
            if isinstance(p, dict) and "name" in p:
                rows.append([p["name"], str(p.get("value")), "", str(f.relative_to(prefs_dir)), "zen"])
    return rows


def firefox_defaults(ff_dir):
    """Every pref Firefox itself defines: StaticPrefList.yaml + all.js + firefox.js."""
    rows = []
    static = Path(ff_dir) / "modules/libpref/init/StaticPrefList.yaml"
    name = None
    for line in static.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^- name: (\S+)", line)
        if m:
            name = m.group(1)
            continue
        m = re.match(r"^\s+value: (.*)", line)
        if m and name:
            rows.append([name, m.group(1).strip()[:80], "StaticPrefList.yaml"])
            name = None
    for rel in ("modules/libpref/init/all.js", "browser/app/profile/firefox.js"):
        for line in (Path(ff_dir) / rel).read_text(encoding="utf-8", errors="replace").splitlines():
            m = PREF_RE.match(line)
            if m and not m.group(1):
                rows.append([m.group(3), m.group(4)[:80], rel.split("/")[-1]])
    # keep the first definition of each pref
    seen, out = set(), []
    for r in rows:
        if r[0] not in seen:
            seen.add(r[0])
            out.append(r)
    return out


FLAG_RE = re.compile(
    r'\{"([a-z0-9-]+)",\s*\+?\s*[^{}]*?'
    r'(MULTI_VALUE_TYPE\((\w+)\)|SINGLE_VALUE_TYPE(?:_AND_VALUE)?\(|SINGLE_DISABLE_VALUE_TYPE\(|'
    r'ENABLE_DISABLE_VALUE_TYPE(?:_AND_VALUE)?\(|ORIGIN_LIST_VALUE_TYPE\(|STRING_VALUE_TYPE\(|'
    r'FEATURE_WITH_PARAMS_VALUE_TYPE\(|FEATURE_VALUE_TYPE\(|PLATFORM_FEATURE_[A-Z_]*\()', re.S)
CHOICE_RE = re.compile(r'const FeatureEntry::Choice (\w+)\[\] = \{(.*?)\n\+?\};', re.S)


def flags(text):
    """chrome://flags entries: name, value type and (for multi-value flags) the choice values in order.

    Local State stores `name` (single value), `name@1` / `name@2` (feature enabled / disabled)
    or `name@<index>` into the choice list for multi-value flags.
    """
    choices = {}
    for m in CHOICE_RE.finditer(text):
        body = m.group(2).replace("\n+", " ")
        choices[m.group(1)] = ["default"] + [v for _, v in re.findall(
            r'\{\s*"([^"]*)",\s*"[^"]*",\s*"([^"]*)"\}', body)]
    rows = []
    for m in FLAG_RE.finditer(text):
        kind = m.group(2).split("(")[0]
        rows.append([m.group(1), kind, "|".join(choices.get(m.group(3), [])) if m.group(3) else ""])
    seen, out = set(), []
    for r in rows:
        if r[0] not in seen:
            seen.add(r[0])
            out.append(r)
    return out


def chromium_policies(src):
    src = Path(src)
    write("chromium-policies.csv", CHROMIUM_COLUMNS,
          chromium_yaml(src / "chromium/components/policy/resources/templates/policy_definitions"))
    write("brave-policies.csv", CHROMIUM_COLUMNS,
          chromium_yaml(src / "brave-core/components/policy/resources/templates/policy_definitions/BraveSoftware"))


def main(src):
    src = Path(src)
    chromium_policies(src)
    write("edge-policies.csv", EDGE_COLUMNS, edge(EDGE_ADMX, previous_edge_status()))
    write("firefox-policies.csv", ["policy", "category", "description"],
          firefox_policies(src / "ff-admin/src/content/docs/reference/policies"))
    prefs = []
    prefs += js_prefs(src / "user.js/user.js", "arkenfox")
    for f in ("Securefox.js", "Fastfox.js", "Peskyfox.js", "Smoothfox.js"):
        prefs += js_prefs(src / "Betterfox" / f, "betterfox/" + f[:-3].lower())
    prefs += js_prefs(src / "librewolf-settings/librewolf.cfg", "librewolf")
    prefs += zen_prefs(src / "desktop-zen-browser/prefs")
    write("gecko-prefs.csv", ["pref", "value", "kind", "section", "source"], prefs)
    write("firefox-default-prefs.csv", ["pref", "default", "file"], firefox_defaults(src / "firefox"))
    write("chromium-flags.csv", ["flag", "type", "choices"],
          flags((src / "chromium/chrome/browser/about_flags.cc").read_text(encoding="utf-8")))
    patches = "".join(f.read_text(encoding="utf-8", errors="replace")
                      for f in sorted((src / "ungoogled-chromium/patches").rglob("*.patch")))
    write("ungoogled-flags.csv", ["flag", "type", "choices"], flags(patches))


def load_csv(name, key="policy"):
    with (OUT / name).open(encoding="utf-8") as f:
        return {r[key]: r for r in csv.DictReader(f)}


def cancelled_for_edge(feat, name) -> bool:
    """True if the feature does not plan `name` for Edge: it skips Edge or sets the policy to null."""
    if "edge" in (feat.get("skip_for") or []):
        return True
    edge_policies = (((feat.get("apply") or {}).get("edge") or {}).get("policies")) or {}
    return name in edge_policies and edge_policies[name] is None


def edge_value_problem(row, value):
    """Why `value` does not fit the type/range the Edge ADMX gives for the policy, or None.

    Values that are templates (`{param}`) are not checked; structured values (mapping / list) are
    serialised to a JSON string by the planner, so they fit `string` and `list` policies.
    """
    if isinstance(value, str) and "{" in value:
        return None
    kind, rng = row["type"], row["range"]
    is_int = isinstance(value, int) and not isinstance(value, bool)
    if kind == "boolean":
        return None if isinstance(value, bool) else f"must be true/false (boolean), got {value!r}"
    if kind == "enum":
        return None if (is_int or isinstance(value, str)) and str(value) in rng.split("|") else f"must be one of {rng}, got {value!r}"
    if kind == "integer":
        if not is_int:
            return f"must be an integer, got {value!r}"
        lo, _, hi = rng.partition("..")
        if (lo and value < int(lo)) or (hi and value > int(hi)):
            return f"must be in {rng}, got {value!r}"
        return None
    if kind == "string":
        return None if isinstance(value, (str, dict, list)) else f"must be a string, got {value!r}"
    if kind == "list":
        return None if isinstance(value, list) else f"must be a list, got {value!r}"
    return None  # multitext, mixed element types: not checked


def check():
    """Cross-check every policy / pref name in catalog/ against the inventories.

    Errors: name unknown or removed/obsolete upstream; a policy in the shared `chromium` block that
            Edge does not have and that the feature neither cancels for Edge (`null` in its `edge`
            block) nor skips (`skip_for: [edge]`); a `null` that cancels a policy the browser has;
            a value planned for Edge that does not fit the type/range in the Edge ADMX; a Chromium /
            Brave policy whose `platforms` column lacks Windows (Edge's ADMX is Windows-only already); a
            `cloud_only` Chromium policy; a deprecated Chromium policy planned by a feature that plans
            none of its replacements (`replaced_by`), except the pairs in DEPRECATED_WITHOUT_REPLACEMENT.
    Warnings: deprecated upstream; pref not found in any reference config.
    """
    chromium = load_csv("chromium-policies.csv")
    brave = load_csv("brave-policies.csv")
    edge = load_csv("edge-policies.csv")
    ff = load_csv("firefox-policies.csv")
    prefs = load_csv("gecko-prefs.csv", "pref")
    ffdefaults = load_csv("firefox-default-prefs.csv", "pref")
    chflags = load_csv("chromium-flags.csv", "flag")
    ugflags = load_csv("ungoogled-flags.csv", "flag")
    # A policy is usable if it is not removed/obsolete and has a Mandatory form (what apply writes);
    # Edge's ADMX lists a few that exist only as Recommended.
    live = lambda row: (row is not None and row.get("status", "") not in ("removed", "obsolete")
                        and "mandatory" in row.get("levels", "mandatory"))
    errors, warnings = [], []
    for f in sorted((ROOT / "catalog/features").glob("*.yaml")):
        for feat in yaml.safe_load(f.read_text(encoding="utf-8"))["features"]:
            fid = feat["id"]
            for key, block in (feat.get("apply") or {}).items():
                for mech, content in block.items():
                    if not isinstance(content, dict):
                        continue
                    for name in content:
                        if name == "verify":
                            continue
                        if mech == "policies" and key in ("chromium", "chrome", "edge", "brave"):
                            if key == "edge":
                                rows = [edge.get(name)]
                            elif key == "brave":
                                rows = [brave.get(name), chromium.get(name)]
                            else:
                                rows = [chromium.get(name), brave.get(name)]
                            row = next((r for r in rows if r is not None), None)
                            if content[name] is None:
                                # `null` = "this browser does not get the shared policy"; it must be true.
                                if live(row):
                                    errors.append(f"{fid}: {key} policy {name} is marked null (not available) but exists upstream")
                                continue
                            if row is not None and "platforms" in row and TARGET_OS not in row["platforms"].split("/"):
                                errors.append(f"{fid}: {key} policy {name} does not exist on Windows (platforms: {row['platforms']}); "
                                              f"drop it from the catalog (note the OS in `notes`) or cancel it with `null`/`skip_for`")
                            if row is not None and row.get("cloud_only"):
                                errors.append(f"{fid}: {key} policy {name} is cloud-only: the browser ignores it in the registry "
                                              f"(only cloud management can set it), so it cannot be planned")
                            if not live(row):
                                why = "unknown" if row is None else row["status"] or "Recommended-only in Edge"
                                errors.append(f"{fid}: {key} policy {name} is {why}")
                            elif row.get("status") == "deprecated":
                                if key == "edge":
                                    warnings.append(f"{fid}: {key} policy {name} is deprecated")
                                else:
                                    feature_names = {n for blk in (feat.get("apply") or {}).values()
                                                     for n, v in ((blk or {}).get("policies") or {}).items() if v is not None}
                                    rows_by_name = {**chromium, **brave}
                                    replacements = [r for r in row.get("replaced_by", "").split(",") if r]
                                    ok = any(r in feature_names and rows_by_name.get(r, {}).get("status") != "deprecated"
                                             for r in replacements)
                                    if ok:
                                        warnings.append(f"{fid}: {key} policy {name} is deprecated (replacement is also planned)")
                                    elif (fid, name) in DEPRECATED_WITHOUT_REPLACEMENT:
                                        warnings.append(f"{fid}: {key} policy {name} is deprecated and the feature has no replacement"
                                                        f" ({', '.join(replacements) or 'none named upstream'}) [known]")
                                    else:
                                        errors.append(f"{fid}: {key} policy {name} is deprecated and the feature plans none of its "
                                                      f"replacements ({', '.join(replacements) or 'none named upstream'})")
                            planned_for_edge = key == "edge" or (key == "chromium" and not cancelled_for_edge(feat, name))
                            if planned_for_edge and live(edge.get(name)):
                                problem = edge_value_problem(edge[name], content[name])
                                if problem:
                                    errors.append(f"{fid}: Edge policy {name} {problem} (ADMX: {edge[name]['type']} {edge[name]['range']})")
                            if key == "chromium" and not live(edge.get(name)) and not cancelled_for_edge(feat, name):
                                errors.append(f"{fid}: {name} is in the shared chromium block but Edge does not have it; "
                                              f"add `{name}: ~` to the feature's edge policies or `skip_for: [edge]`")
                        elif mech == "policies" and key == "gecko":
                            if name not in ff and name + " (deprecated)" not in ff:
                                errors.append(f"{fid}: unknown Firefox policy {name}")
                        elif mech == "flags":
                            table = ugflags if key == "ungoogled" else chflags
                            if name not in table and name not in ugflags:
                                errors.append(f"{fid}: unknown chrome://flags entry {name} ({key})")
                            else:
                                row = table.get(name) or ugflags[name]
                                val = content[name]
                                if row["type"] == "MULTI_VALUE_TYPE" and val is not None and not (
                                        isinstance(val, str) and ("{" in val or val in row["choices"].split("|"))):
                                    errors.append(f"{fid}: flag {name} has no choice {val!r} ({row['choices']})")
                        elif mech in ("prefs", "overrides_cfg") and key == "gecko":
                            if name not in prefs and name not in ffdefaults and not name.startswith(("zen.", "floorp.", "librewolf.")):
                                warnings.append(f"{fid}: pref {name} not defined by Firefox nor used by arkenfox/Betterfox/LibreWolf/Zen")
    for w in warnings:
        print("WARN ", w)
    for e in errors:
        print("ERROR", e)
    print(f"{len(errors)} errors, {len(warnings)} warnings")
    return not errors


def check_extensions():
    """Query the live stores for every extension ID in catalog/extensions.yaml (needs network)."""
    import json
    import urllib.request

    def get(url):
        with urllib.request.urlopen(url, timeout=20) as r:
            return r.read().decode("utf-8", "replace")

    data = yaml.safe_load((ROOT / "catalog/extensions.yaml").read_text(encoding="utf-8"))
    bad = 0
    for key, ext in data["extensions"].items():
        for store, entry in ext.items():
            if not isinstance(entry, dict) or "id" not in entry:
                continue
            try:
                if store == "chrome_store":
                    body = get("https://clients2.google.com/service/update2/crx?response=updatecheck"
                               f"&acceptformat=crx3&prodversion=999.0&x=id%3D{entry['id']}%26uc")
                    ok = 'status="ok"' in body.split("<app ", 1)[-1] and "version=" in body
                elif store == "edge_store":
                    d = json.loads(get(f"https://microsoftedge.microsoft.com/addons/getproductdetailsbycrxid/{entry['id']}"))
                    ok = bool(d.get("name"))
                elif store == "amo":
                    d = json.loads(get(f"https://addons.mozilla.org/api/v5/addons/addon/{entry['slug']}/"))
                    ok = d.get("guid") == entry["id"]
                else:
                    continue
            except Exception as e:  # network / 404
                ok = False
            print(("ok   " if ok else "FAIL ") + f"{key} {store} {entry['id']}")
            bad += not ok
    return bad == 0


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "check-extensions":
        sys.exit(0 if check_extensions() else 1)
    if len(sys.argv) > 1 and sys.argv[1] == "check":
        sys.exit(0 if check() else 1)
    if len(sys.argv) > 2 and sys.argv[1] == "chromium-policies":
        chromium_policies(sys.argv[2])
        sys.exit(0)
    if len(sys.argv) > 1 and sys.argv[1] == "edge-admx":
        write("edge-policies.csv", EDGE_COLUMNS, edge(EDGE_ADMX, previous_edge_status()))
        sys.exit(0)
    main(sys.argv[1] if len(sys.argv) > 1 else ".")
