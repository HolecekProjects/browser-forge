//! Feature lookup and preset expansion (`expand_preset` in `tools/catalog.py`).

use crate::model::{Browser, Catalog, Category, Feature, Preset};
use crate::util::fnmatch;

impl Catalog {
    /// All features with their category, in file order.
    pub fn features(&self) -> impl Iterator<Item = (&Category, &Feature)> {
        self.categories
            .iter()
            .flat_map(|c| c.features.iter().map(move |f| (c, f)))
    }

    /// Unique feature ids in catalog order (features without an id are skipped).
    pub fn feature_ids(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (_, f) in self.features() {
            if let Some(id) = f.id.as_deref().filter(|i| !i.is_empty()) {
                if !out.iter().any(|o| o == id) {
                    out.push(id.to_owned());
                }
            }
        }
        out
    }

    pub fn feature(&self, id: &str) -> Option<&Feature> {
        self.features()
            .map(|(_, f)| f)
            .find(|f| f.id.as_deref() == Some(id))
    }

    pub fn browser(&self, id: &str) -> Option<&Browser> {
        self.browsers.browsers.iter().find(|b| b.id == id)
    }

    /// A preset or an add-on by name.
    pub fn preset(&self, name: &str) -> Option<&Preset> {
        self.presets
            .presets
            .get(name)
            .or_else(|| self.presets.addons.get(name))
    }

    /// Feature ids of a preset including everything it `extends`, in catalog order, without
    /// duplicates. `None` for an unknown name.
    pub fn expand_preset(&self, name: &str) -> Option<Vec<String>> {
        self.preset(name)?;
        Some(self.expand_with(name, &self.feature_ids()))
    }

    pub(crate) fn expand_with(&self, name: &str, ids: &[String]) -> Vec<String> {
        // `extends` always points at a main preset; the depth bound only protects against cycles
        // in a catalog that failed validation.
        fn go(c: &Catalog, name: &str, ids: &[String], depth: usize) -> Vec<String> {
            let Some(def) = c.preset(name) else {
                return Vec::new();
            };
            let mut out = match def.extends.as_deref() {
                Some(parent) if depth < 32 && c.presets.presets.contains_key(parent) => {
                    go(c, parent, ids, depth + 1)
                }
                _ => Vec::new(),
            };
            for pattern in &def.include {
                for f in ids {
                    if fnmatch(f, pattern) && !out.contains(f) {
                        out.push(f.clone());
                    }
                }
            }
            out
        }
        go(self, name, ids, 0)
    }
}
