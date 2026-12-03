//! The rules every front end gets from `engine::write`: no whole-browser revert without an
//! explicit confirmation, no write to a daily browser without its confirmation.

use adapters::apply::MockBackend;
use catalog::Catalog;
use detect::testing::FakeSystem;
use engine::write::{apply_gates, revert, reverts_everything, ApplyRequest};
use engine::PlanRequest;
use state::Selector;

fn selector(browser: Option<&str>, features: &[&str], all: bool) -> Selector {
    Selector {
        features: features.iter().map(|s| (*s).to_owned()).collect(),
        browser: browser.map(str::to_owned),
        all,
    }
}

#[test]
fn a_revert_without_features_is_a_revert_of_everything() {
    assert!(reverts_everything(&selector(Some("edge"), &[], false)));
    assert!(reverts_everything(&selector(None, &[], true)));
    assert!(reverts_everything(&selector(None, &["ai.devtools"], true)));
    assert!(!reverts_everything(&selector(
        Some("edge"),
        &["ai.devtools"],
        false
    )));
}

#[test]
fn reverting_everything_needs_the_confirmation_and_changes_nothing_without_it() {
    let mut b = MockBackend::new();
    b.elevated = true;
    for sel in [
        selector(Some("edge"), &[], false),
        selector(None, &[], true),
    ] {
        let e = revert(&FakeSystem::windows(), &mut b, &sel, false).unwrap_err();
        assert!(e.contains("explicit confirmation"), "{e}");
    }
    assert!(b.events().is_empty(), "nothing was read or written");
    // With features it goes through (here: nothing applied, nothing to do).
    let sel = selector(Some("edge"), &["ai.devtools"], false);
    assert!(revert(&FakeSystem::windows(), &mut b, &sel, false).is_ok());
}

#[test]
fn daily_browsers_need_their_confirmation() {
    let cat = Catalog::embedded().unwrap();
    let mut b = MockBackend::new();
    b.elevated = true;
    let req = |browser: &str| ApplyRequest {
        plan: PlanRequest {
            preset: "none".into(),
            browsers: vec![browser.into()],
            ..PlanRequest::default()
        },
        ..ApplyRequest::default()
    };
    let e = apply_gates(&cat, &b, &req("chrome")).unwrap_err();
    assert!(e.contains("--i-know-chrome-is-my-daily-browser"), "{e}");
    let e = apply_gates(&cat, &b, &req("firefox")).unwrap_err();
    assert!(e.contains("--i-know-firefox-is-my-daily-browser"), "{e}");
    let mut ok = req("chrome");
    ok.chrome_confirmed = true;
    assert!(apply_gates(&cat, &b, &ok).is_ok());
    b.elevated = false;
    let e = apply_gates(&cat, &b, &ok).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
}
