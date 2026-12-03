//! Lists, for every browser installed on this machine, each feature the window shows as
//! unavailable and why (the same computation as the window). Reads only.
//!
//! `cargo run -p browser-forge-gui --example availability`

use browser_forge_gui::vm::{self, Availability};
use detect::HostSystem;

fn main() {
    let cat = catalog::Catalog::embedded().expect("catalog");
    let installed = detect::detect_browsers(&cat, &HostSystem);
    let mut seen = std::collections::BTreeSet::new();
    for b in &installed {
        if !seen.insert(b.id.clone()) {
            continue;
        }
        let plans: Vec<_> = vm::availability_requests(&cat, &b.id)
            .iter()
            .filter_map(|r| engine::compute_plan(&cat, &HostSystem, r).ok())
            .collect();
        let mine: Vec<_> = plans
            .iter()
            .flat_map(|p| p.browsers.iter())
            .filter(|p| p.browser == b.id)
            .collect();
        let rows = vm::feature_rows_with(&cat, &mine, &vm::shortcut_features(&cat, &b.id));
        let name = cat
            .browser(&b.id)
            .map_or(b.id.as_str(), |x| x.name.as_str());
        let total: usize = rows.iter().map(|c| c.features.len()).sum();
        let off: Vec<_> = rows
            .iter()
            .flat_map(|c| c.features.iter().map(move |f| (c, f)))
            .filter_map(|(c, f)| match &f.availability {
                Availability::Unavailable(why) => Some((c, f, why)),
                Availability::Available => None,
            })
            .collect();
        println!(
            "## {name} ({}) - {} of {total} unavailable",
            b.id,
            off.len()
        );
        for (c, f, why) in off {
            println!("- {} / {} ({}): {why}", c.category, f.id, f.title);
        }
        println!();
    }
}
