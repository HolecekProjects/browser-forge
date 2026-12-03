//! Czech texts from the catalog (`cs:` fields) and Czech wording of the messages a plan or the
//! feature list shows. Everything falls back to the English original, so a missing translation
//! never hides a text.

use crate::i18n::Lang;
use crate::vm::{Availability, CategoryRows};
use catalog::{Catalog, Translation};

fn pick(
    lang: Lang,
    cs: Option<&Translation>,
    field: fn(&Translation) -> Option<&String>,
) -> Option<String> {
    if lang != Lang::Cs {
        return None;
    }
    cs.and_then(field).filter(|s| !s.is_empty()).cloned()
}

/// The title of a feature in `lang`.
pub fn feature_title(cat: &Catalog, lang: Lang, id: &str) -> Option<String> {
    let f = cat.feature(id)?;
    pick(lang, f.cs.as_ref(), |t| t.title.as_ref()).or_else(|| f.title.clone())
}

/// Category titles, feature titles and descriptions and the reasons a feature is unavailable,
/// in `lang`.
pub fn categories(cat: &Catalog, lang: Lang, rows: &mut [CategoryRows]) {
    if lang != Lang::Cs {
        return;
    }
    for c in rows.iter_mut() {
        if let Some(src) = cat.categories.iter().find(|x| x.category == c.category) {
            if let Some(t) = pick(lang, src.cs.as_ref(), |t| t.title.as_ref()) {
                c.title = t;
            }
        }
        for f in c.features.iter_mut() {
            if let Some(src) = cat.feature(&f.id) {
                if let Some(t) = pick(lang, src.cs.as_ref(), |t| t.title.as_ref()) {
                    f.title = t;
                }
                if let Some(d) = pick(lang, src.cs.as_ref(), |t| t.description.as_ref()) {
                    f.description = d;
                }
            }
            if let Availability::Unavailable(why) = &f.availability {
                f.availability = Availability::Unavailable(message(lang, why));
            }
        }
    }
}

/// The title of a preset in `lang` (`fallback` is the English title).
pub fn preset_title(cat: &Catalog, lang: Lang, id: &str, fallback: &str) -> String {
    cat.presets
        .presets
        .get(id)
        .and_then(|p| pick(lang, p.cs.as_ref(), |t| t.title.as_ref()))
        .unwrap_or_else(|| fallback.to_owned())
}

/// The description of a preset in `lang`.
pub fn preset_description(cat: &Catalog, lang: Lang, id: &str) -> Option<String> {
    let p = cat.presets.presets.get(id)?;
    pick(lang, p.cs.as_ref(), |t| t.description.as_ref()).or_else(|| p.description.clone())
}

/// A value as the window shows it: `(absent)` (nothing set yet) in `lang`.
pub fn value(lang: Lang, v: &str) -> String {
    match (lang, v) {
        (Lang::Cs, "(absent)") => "(nenastaveno)".to_owned(),
        _ => v.to_owned(),
    }
}

/// English message templates (`{}` is a value) and their Czech wording (`{0}`, `{1}`, ...). More
/// specific templates come first.
const MESSAGES: &[(&str, &str)] = &[
    (
        "{}: an extension installed by policy cannot be uninstalled until the feature is reverted",
        "{0}: rozšíření nainstalované politikou nejde odinstalovat, dokud se funkce nevrátí",
    ),
    (
        "{} {}: another value is already set ({}); it is kept, Browser Forge's {} is not written",
        "{0} {1}: už je nastavena jiná hodnota ({2}); zůstane, hodnota {3} od Browser Forge se nezapíše",
    ),
    (
        "{} is running ({}): close it before applying, its profile files are refused while it runs",
        "{0} běží ({1}): před zápisem ho zavřete, dokud běží, soubory jeho profilu se nezapisují",
    ),
    (
        "{}: Chromium browsers on Windows apply this policy only on a computer joined to a domain or enrolled in device management (MDM); elsewhere the policy page shows it as blocked and it has no effect",
        "{0}: prohlížeče Chromium ve Windows tuto politiku použijí jen na počítači v doméně nebo ve správě zařízení (MDM); jinde ji stránka politik ukáže jako blokovanou a nemá žádný účinek",
    ),
    ("not for this browser (catalog)", "není pro tento prohlížeč (katalog)"),
    ("the browser cannot do this: {}", "prohlížeč tohle neumí: {0}"),
    ("not implemented yet: {}", "zatím neimplementováno: {0}"),
    ("needs a parameter: {}", "potřebuje parametr: {0}"),
    ("blocked by the safety rules: {}", "blokováno bezpečnostními pravidly: {0}"),
    ("the browser has no such setting", "prohlížeč takové nastavení nemá"),
    ("no setting for this browser", "pro tento prohlížeč není žádné nastavení"),
    (
        "browser not detected on this machine; planned against an empty state",
        "prohlížeč na tomto počítači nebyl nalezen; plán počítá s prázdným stavem",
    ),
    (
        "browser not detected on this machine; no shortcuts to change",
        "prohlížeč na tomto počítači nebyl nalezen; žádní zástupci ke změně",
    ),
    ("{}: {} refused by the safety filter", "{0}: {1} odmítnuto bezpečnostním filtrem"),
    (
        "{}: '{}' sets a different value than {}; the first one is kept",
        "{0}: '{1}' nastavuje jinou hodnotu než {2}; ponechá se první",
    ),
    (
        "existing value won: user.js (outside the managed block) {} = {}; planned {} not applied",
        "platí stávající hodnota: user.js (mimo spravovaný blok) {0} = {1}; plánované {2} se nepoužije",
    ),
    (
        "existing value won: policies.json {} = {}; planned {} not applied",
        "platí stávající hodnota: policies.json {0} = {1}; plánované {2} se nepoužije",
    ),
    (
        "existing value won: {} mandatory {} = {}; planned {} not applied",
        "platí stávající hodnota: {0} povinné {1} = {2}; plánované {3} se nepoužije",
    ),
    (
        "profile {}: no Preferences file yet (start the browser once); its settings are skipped",
        "profil {0}: soubor Preferences zatím neexistuje (jednou spusťte prohlížeč); jeho nastavení se přeskočí",
    ),
    (
        "profile {}: the Preferences file is not a JSON object; nothing is planned for it",
        "profil {0}: soubor Preferences není objekt JSON; nic se pro něj neplánuje",
    ),
    (
        "profile {}: {} cannot be set, a part of its path holds a value that is not an object",
        "profil {0}: {1} nejde nastavit, část jeho cesty obsahuje hodnotu, která není objekt",
    ),
    (
        "existing policies.json is not valid JSON ({}); it has to be fixed before anything can be merged",
        "stávající policies.json není platný JSON ({0}); před sloučením je potřeba ho opravit",
    ),
    (
        "conflict: {} is set in the registry ({}) = {}; the registry wins over policies.json, so planned {} is not written",
        "konflikt: {0} je nastaveno v registru ({1}) = {2}; registr má přednost před policies.json, takže plánované {3} se nezapíše",
    ),
    ("{}: unknown shortcut setting '{}'", "{0}: neznámé nastavení zástupce '{1}'"),
    ("{}: shortcut {}: {}", "{0}: zástupce {1}: {2}"),
    ("{} has no parameter '{}'", "{0} nemá parametr '{1}'"),
    (
        "built-in icons are not available yet; give your own .ico or .png with --param app.custom-icon.icon=FILE",
        "vestavěné ikony zatím nejsou k dispozici; zadejte vlastní .ico nebo .png v parametru ikony",
    ),
    ("icon not used: {}", "ikona se nepoužije: {0}"),
    ("no icon file was prepared", "nebyl připraven žádný soubor ikony"),
    (
        "the Start menu folder of the user is unknown; no launchers are made",
        "složka nabídky Start uživatele není známa; zástupci se nevytvoří",
    ),
    (
        "there is no shortcut to copy, so no launchers are made",
        "není co zkopírovat, zástupci se nevytvoří",
    ),
    (
        "the switch {} is forbidden by the safety rules; no launcher for {}",
        "přepínač {0} zakazují bezpečnostní pravidla; zástupce pro {1} se nevytvoří",
    ),
];

/// Matches the rest of a text against the literals between the values; fills `out`.
fn fill(parts: &[&str], rest: &str, out: &mut Vec<String>) -> bool {
    match parts {
        [] => rest.is_empty(),
        // The last literal closes the text; the value before it is everything up to there.
        [last] => match rest.strip_suffix(last) {
            Some(value) => {
                out.push(value.to_owned());
                true
            }
            None => false,
        },
        [sep, more @ ..] => {
            let mut from = 0;
            while let Some(i) = rest[from..].find(sep) {
                let at = from + i;
                out.push(rest[..at].to_owned());
                if fill(more, &rest[at + sep.len()..], out) {
                    return true;
                }
                out.pop();
                from = at + 1;
                while from < rest.len() && !rest.is_char_boundary(from) {
                    from += 1;
                }
                if from >= rest.len() {
                    break;
                }
            }
            false
        }
    }
}

/// Matches `text` against a template; returns the values in place of each `{}`.
fn capture(template: &str, text: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = template.split("{}").collect();
    let rest = text.strip_prefix(parts[0])?;
    let mut out = Vec::new();
    if parts.len() == 1 {
        return rest.is_empty().then_some(out);
    }
    fill(&parts[1..], rest, &mut out).then_some(out)
}

/// A message of a plan or the feature list in `lang`; unknown messages stay in English.
pub fn message(lang: Lang, text: &str) -> String {
    if lang != Lang::Cs {
        return text.to_owned();
    }
    for (en, cs) in MESSAGES {
        if let Some(values) = capture(en, text) {
            let mut s = (*cs).to_owned();
            for (i, v) in values.iter().enumerate() {
                s = s.replace(&format!("{{{i}}}"), v);
            }
            return s;
        }
    }
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_translated_with_their_values() {
        assert_eq!(
            message(
                Lang::Cs,
                "Brave is running (brave.exe): close it before applying, its profile files are refused while it runs"
            ),
            "Brave běží (brave.exe): před zápisem ho zavřete, dokud běží, soubory jeho profilu se nezapisují"
        );
        assert_eq!(
            message(Lang::Cs, "the browser cannot do this: policies"),
            "prohlížeč tohle neumí: policies"
        );
        assert_eq!(
            message(
                Lang::Cs,
                r"C:\Program Files\X Name: another value is already set (1); it is kept, Browser Forge's 0 is not written"
            ),
            r"C:\Program Files\X Name: už je nastavena jiná hodnota (1); zůstane, hodnota 0 od Browser Forge se nezapíše"
        );
    }

    #[test]
    fn unknown_messages_and_english_stay_as_they_are() {
        assert_eq!(message(Lang::Cs, "something new"), "something new");
        assert_eq!(
            message(Lang::En, "the browser has no such setting"),
            "the browser has no such setting"
        );
    }

    #[test]
    fn catalog_texts_have_czech_with_english_fallback() {
        let cat = Catalog::embedded().expect("catalog");
        assert_eq!(
            feature_title(&cat, Lang::Cs, "look.vertical-tabs").as_deref(),
            Some("Svislé karty")
        );
        assert_eq!(
            feature_title(&cat, Lang::En, "look.vertical-tabs").as_deref(),
            Some("Vertical tabs")
        );
        assert_eq!(
            preset_title(&cat, Lang::Cs, "minimal", "x"),
            "Jen prohlížeč"
        );
        assert_eq!(preset_title(&cat, Lang::Cs, "nope", "x"), "x");
        // Every feature, category and preset has a Czech title.
        for c in &cat.categories {
            assert!(
                c.cs.as_ref().and_then(|t| t.title.as_ref()).is_some(),
                "{}",
                c.category
            );
            for f in &c.features {
                assert!(
                    f.cs.as_ref().and_then(|t| t.title.as_ref()).is_some(),
                    "{:?}",
                    f.id
                );
            }
        }
        for (id, p) in &cat.presets.presets {
            assert!(
                p.cs.as_ref().and_then(|t| t.title.as_ref()).is_some(),
                "{id}"
            );
        }
    }
}
