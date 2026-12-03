//! The real `catalog/` of this repository must load and pass the same rules as `tools/catalog.py`.

use catalog::{validate, Catalog};
use std::path::Path;

#[test]
fn embedded_catalog_is_valid() {
    let c = Catalog::embedded().expect("embedded catalog parses");
    let errors = validate(&c);
    assert!(errors.is_empty(), "{errors:#?}");
    assert!(c.browsers.browsers.len() >= 15);
    assert!(c.feature_ids().len() >= 197);
}

#[test]
fn disk_and_embedded_catalogs_agree() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog");
    let disk = Catalog::from_dir(&dir).expect("catalog dir parses");
    let embedded = Catalog::embedded().unwrap();
    assert_eq!(disk.feature_ids(), embedded.feature_ids());
    assert!(validate(&disk).is_empty());
}

#[test]
fn presets_are_cumulative() {
    let c = Catalog::embedded().unwrap();
    let order = [
        "minimal", "balanced", "privacy", "paranoid", "hardened", "fortress",
    ];
    let mut previous = 0;
    for name in order {
        let ids = c
            .expand_preset(name)
            .unwrap_or_else(|| panic!("preset {name}"));
        assert!(
            ids.len() > previous,
            "{name} must add features to its parent"
        );
        previous = ids.len();
    }
    assert!(c.expand_preset("nope").is_none());
}

#[test]
fn balanced_has_no_may_break_features() {
    let c = Catalog::embedded().unwrap();
    for id in c.expand_preset("balanced").unwrap() {
        assert_ne!(
            c.feature(&id).unwrap().risk.as_deref(),
            Some("may-break"),
            "{id}"
        );
    }
}
