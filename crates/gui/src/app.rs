//! The window: browsers on the left; on the right the features of the selected browser, what
//! Browser Forge applied (revert), the history and the drift check. Plans, writes and reverts run
//! on worker threads through `engine`, which holds every rule (supported browser, daily-browser
//! confirmation, administrator, whole-browser revert confirmation); writing itself stays in
//! `adapters`. The window only asks and shows.

use crate::i18n::{t, Lang};
use crate::theme::GRID;
use crate::vm::{
    self, AppliedBrowser, Availability, BrowserRow, CategoryRows, CheckRow, DiffLine, HistoryRow,
    PlanView,
};
use crate::{browser_icon, icons, theme, tr, widgets};
use catalog::Catalog;
use detect::{HostSystem, System};
use eframe::egui::{self, CornerRadius, Margin, RichText, Sense, Stroke};
use engine::write::{ApplyRequest, WrittenKind};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// What the machine looks like: detected browsers, the state file, administrator rights.
#[derive(Clone)]
struct Machine {
    browsers: Vec<BrowserRow>,
    applied: Vec<AppliedBrowser>,
    history: Vec<HistoryRow>,
    elevated: bool,
    /// The icon of each browser, read from its executable.
    icons: Vec<(String, egui::ColorImage)>,
    /// The executable of each browser, to tell again and again whether it runs.
    exes: Vec<(String, std::path::PathBuf)>,
}

/// How often the window asks again whether each browser runs.
const RUNNING_EVERY: std::time::Duration = std::time::Duration::from_secs(3);

/// What a worker thread reports.
enum Loaded {
    Machine(Result<Machine, String>),
    /// Whether each browser (by id) runs now.
    Running(Vec<(String, bool)>),
    Features(String, Result<Vec<CategoryRows>, String>),
    Preview(Result<Vec<PlanView>, String>),
    /// Lines to show, and the error that stopped the work, if any.
    Done(Vec<String>, Option<String>, Option<Undo>),
    Checked(Result<Vec<CheckRow>, String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Features,
    Revert,
    History,
    Check,
}

/// The features one apply wrote for one browser: what "Undo" reverts.
#[derive(Clone, Debug)]
struct Undo {
    browser: String,
    features: Vec<String>,
}

/// What a write or revert reports: lines to show, the error that stopped it, what Undo reverts.
type Report = (Vec<String>, Option<String>, Option<Undo>);

/// The confirmation before writing.
struct ApplyAsk {
    browser: String,
    name: String,
    features: Vec<String>,
    to_write: usize,
    /// Applied features that were switched off: reverted before the write.
    removals: Vec<String>,
    /// Switched on and not applied before: what Undo of this write reverts.
    additions: Vec<String>,
    /// Chrome, Firefox or Developer Edition: needs the extra confirmation.
    daily: bool,
    daily_ok: bool,
    params: BTreeMap<String, String>,
}

/// The confirmation before reverting.
struct RevertAsk {
    selector: state::Selector,
    title: String,
    /// For a revert of everything: the word to type (the browser id, or `all`).
    word: Option<String>,
    typed: String,
}

pub struct App {
    lang: Lang,
    dark: bool,
    tab: Tab,
    cat: Arc<Catalog>,
    machine: Option<Result<Machine, String>>,
    selected: Option<String>,
    features: Option<Result<Vec<CategoryRows>, String>>,
    /// Checked features, per browser id. Starts as what is applied (state.json); a switch the
    /// person turns off is reverted, one they turn on is written.
    checked: BTreeMap<String, BTreeSet<String>>,
    /// What was applied, per browser id, when the switches were last set from state.json.
    synced: BTreeMap<String, BTreeSet<String>>,
    /// When the window last asked whether the browsers run (and whether it is asking now).
    running_asked: Option<std::time::Instant>,
    running_busy: bool,
    /// `None` while nothing was asked; `Some(None)` while it is being computed.
    preview: Option<Option<Result<Vec<PlanView>, String>>>,
    apply_ask: Option<ApplyAsk>,
    revert_ask: Option<RevertAsk>,
    /// The report of the last write or revert; `Some(None)` while it runs.
    result: Option<Option<Report>>,
    check: Option<Option<Result<Vec<CheckRow>, String>>>,
    /// Feature parameters per browser id, `FEATURE.PARAM` -> value.
    params: BTreeMap<String, BTreeMap<String, String>>,
    /// The preset picked in the features panel.
    preset: String,
    /// Where the profile is saved and loaded.
    profile_path: String,
    /// The answer to the last save or load.
    notice: Option<Result<String, String>>,
    /// Browser icons, uploaded once per browser.
    icons: BTreeMap<String, egui::TextureHandle>,
    /// The text of the feature search.
    search: String,
    /// "Apply" asked for a plan: open the confirmation as soon as the plan is there.
    apply_after_preview: bool,
    /// The theme the context was styled with (`None` before the first frame).
    styled: Option<bool>,
    /// The language the window title was last set in (`None` before the first frame).
    titled: Option<Lang>,
    jobs: Vec<Receiver<Loaded>>,
}

/// `Documents\browser-forge.yaml` of the person, the default place of the profile.
fn default_profile_path() -> String {
    std::env::var_os("USERPROFILE")
        .map(|home| {
            std::path::PathBuf::from(home)
                .join("Documents")
                .join("browser-forge.yaml")
                .display()
                .to_string()
        })
        .unwrap_or_else(|| "browser-forge.yaml".into())
}

/// Adds a line to the GUI log; a log that cannot be written does not stop anything.
fn log(line: &str) {
    let _ = adapters::apply::append_log(line);
}

impl App {
    pub fn new(cat: Catalog) -> Self {
        let mut app = Self::empty(cat);
        app.load_machine();
        app
    }

    fn empty(cat: Catalog) -> Self {
        Self {
            lang: Lang::Cs,
            dark: true,
            tab: Tab::Features,
            cat: Arc::new(cat),
            machine: None,
            selected: None,
            features: None,
            checked: BTreeMap::new(),
            synced: BTreeMap::new(),
            running_asked: None,
            running_busy: false,
            preview: None,
            apply_ask: None,
            revert_ask: None,
            result: None,
            check: None,
            params: BTreeMap::new(),
            preset: "minimal".into(),
            profile_path: default_profile_path(),
            notice: None,
            icons: BTreeMap::new(),
            search: String::new(),
            apply_after_preview: false,
            styled: None,
            titled: None,
            jobs: Vec::new(),
        }
    }

    /// The parameters chosen for the selected browser.
    fn params_of_selected(&self) -> BTreeMap<String, String> {
        self.selected
            .as_ref()
            .and_then(|id| self.params.get(id))
            .cloned()
            .unwrap_or_default()
    }

    fn save_profile(&mut self) {
        let doc = vm::profile_of(&self.checked, &self.params);
        let path = std::path::PathBuf::from(self.profile_path.trim());
        let outcome = engine::profile::to_text(&doc).and_then(|text| {
            adapters::apply::save_profile(&path, &text).map_err(|e| e.to_string())
        });
        log(&format!("save profile {}: {outcome:?}", path.display()));
        self.notice = Some(outcome.map(|()| path.display().to_string()));
    }

    fn load_profile(&mut self) {
        let path = std::path::PathBuf::from(self.profile_path.trim());
        let outcome = engine::profile::read(&HostSystem, &self.cat, &path)
            .and_then(|doc| vm::selection_of(&self.cat, &doc));
        log(&format!(
            "load profile {}: {}",
            path.display(),
            outcome.as_ref().map_or_else(|e| e.clone(), |_| "ok".into())
        ));
        match outcome {
            Ok((checked, params)) => {
                // Like `import`: the profile's features are added to what is applied; opening a
                // profile never switches an applied feature off (that would revert it).
                let mut checked = checked;
                for (id, set) in &mut checked {
                    set.extend(self.applied_of(id));
                }
                for (id, applied) in &self.synced {
                    checked.entry(id.clone()).or_insert_with(|| applied.clone());
                }
                self.checked = checked;
                self.params = params;
                self.notice = Some(Ok(path.display().to_string()));
            }
            Err(e) => self.notice = Some(Err(e)),
        }
    }

    /// A window with the given rows and nothing loading: for tests and the screenshots in
    /// `docs/`. Nothing is detected or read.
    pub fn with_data(
        cat: Catalog,
        browsers: Vec<BrowserRow>,
        selected: Option<String>,
        features: Vec<CategoryRows>,
        checked: &[&str],
    ) -> Self {
        let mut app = Self::empty(cat);
        app.machine = Some(Ok(Machine {
            browsers,
            applied: Vec::new(),
            history: Vec::new(),
            elevated: true,
            icons: Vec::new(),
            exes: Vec::new(),
        }));
        app.features = Some(Ok(features));
        if let Some(id) = &selected {
            app.checked.insert(
                id.clone(),
                checked.iter().map(|s| (*s).to_owned()).collect(),
            );
        }
        app.selected = selected;
        app
    }

    /// Fills the revert and history tabs (for the screenshots).
    pub fn with_state(&mut self, st: &state::State) {
        if let Some(Ok(m)) = &mut self.machine {
            m.applied = vm::applied(st);
            m.history = vm::history(st);
        }
        self.sync_checked();
    }

    /// The switches of a browser that are on, what Apply would revert and what it would add
    /// (for tests).
    #[doc(hidden)]
    pub fn switches(&self, id: &str) -> (BTreeSet<String>, Vec<String>, Vec<String>) {
        (
            self.checked.get(id).cloned().unwrap_or_default(),
            self.removals_of(id),
            self.additions_of(id),
        )
    }

    /// Switches a feature of a browser on or off, as its switch does (for tests).
    #[doc(hidden)]
    pub fn set_switch(&mut self, id: &str, feature: &str, on: bool) {
        let set = self.checked.entry(id.to_owned()).or_default();
        if on {
            set.insert(feature.to_owned());
        } else {
            set.remove(feature);
        }
    }

    /// Loads the icon of a browser from its executable, if it has one (for the screenshots; the
    /// window reads them itself). Reads only.
    /// Uses this image as the icon of a browser (for the screenshots, which show logos bundled
    /// with the example instead of reading the machine's executables).
    pub fn set_icon(&mut self, ctx: &egui::Context, id: &str, image: egui::ColorImage) {
        let texture = ctx.load_texture(
            format!("browser-icon-{id}"),
            image,
            egui::TextureOptions::LINEAR,
        );
        self.icons.insert(id.to_owned(), texture);
    }

    pub fn load_icon(&mut self, ctx: &egui::Context, id: &str, exe: &std::path::Path) {
        if let Some(image) = browser_icon::from_exe(&HostSystem, exe) {
            let texture = ctx.load_texture(
                format!("browser-icon-{id}"),
                image,
                egui::TextureOptions::LINEAR,
            );
            self.icons.insert(id.to_owned(), texture);
        }
    }

    /// Shows the plan window with these views (for the screenshots).
    pub fn show_preview(&mut self, views: Vec<PlanView>) {
        self.preview = Some(Some(Ok(views)));
    }

    /// Opens the confirmation before writing what `v` plans (for the screenshots).
    pub fn show_apply_ask(&mut self, v: &PlanView) {
        self.open_apply_ask(v);
    }

    /// Shows these drift-check rows on the Check tab (for the screenshots).
    pub fn show_check(&mut self, rows: Vec<CheckRow>) {
        self.check = Some(Some(Ok(rows)));
        self.tab = Tab::Check;
    }

    /// Fills the search box, which opens every category with a match (for the screenshots).
    pub fn set_search(&mut self, query: &str) {
        self.search = query.to_owned();
    }

    /// Opens a tab by name: `features`, `revert`, `history` or `check` (for the screenshots).
    pub fn open_tab(&mut self, name: &str) {
        self.tab = match name {
            "revert" => Tab::Revert,
            "history" => Tab::History,
            "check" => Tab::Check,
            _ => Tab::Features,
        };
    }

    /// Sets the path shown in the profile field (the screenshots use a neutral one).
    pub fn set_profile_path(&mut self, path: &str) {
        path.clone_into(&mut self.profile_path);
    }

    /// Switches the language of the texts.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    /// Chooses the dark or the light theme (the window applies it to the context).
    pub fn set_dark(&mut self, ctx: &egui::Context, dark: bool) {
        if self.styled.is_none() {
            theme::install_fonts(ctx);
        }
        self.dark = dark;
        theme::apply(ctx, dark);
        self.styled = Some(dark);
    }

    /// The ids of the features checked for the selected browser.
    pub fn checked(&self) -> Vec<String> {
        self.selected
            .as_ref()
            .and_then(|id| self.checked.get(id))
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// The features applied (state.json) for a browser.
    fn applied_of(&self, id: &str) -> BTreeSet<String> {
        match &self.machine {
            Some(Ok(m)) => vm::applied_features(&m.applied, id),
            _ => BTreeSet::new(),
        }
    }

    /// Applied features of the selected browser whose switch was turned off: they are reverted.
    fn removals(&self) -> Vec<String> {
        self.selected
            .as_deref()
            .map_or_else(Vec::new, |id| self.removals_of(id))
    }

    fn removals_of(&self, id: &str) -> Vec<String> {
        let checked = self.checked.get(id).cloned().unwrap_or_default();
        self.applied_of(id)
            .into_iter()
            .filter(|f| !checked.contains(f))
            .collect()
    }

    /// Switched on and not applied yet: what a write adds.
    fn additions(&self) -> Vec<String> {
        self.selected
            .as_deref()
            .map_or_else(Vec::new, |id| self.additions_of(id))
    }

    fn additions_of(&self, id: &str) -> Vec<String> {
        let applied = self.applied_of(id);
        self.checked
            .get(id)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|f| !applied.contains(f))
            .collect()
    }

    /// The switches start as what is applied. They follow state.json while the person has not
    /// changed them; a choice of theirs is kept.
    fn sync_checked(&mut self) {
        let Some(Ok(m)) = &self.machine else { return };
        let ids: Vec<String> = m.browsers.iter().map(|b| b.id.clone()).collect();
        for id in ids {
            let now = self.applied_of(&id);
            let untouched = match (self.checked.get(&id), self.synced.get(&id)) {
                (None, _) => true,
                (Some(c), Some(s)) => c == s,
                (Some(_), None) => false,
            };
            if untouched {
                self.checked.insert(id.clone(), now.clone());
            }
            self.synced.insert(id, now);
        }
    }

    fn elevated(&self) -> bool {
        matches!(&self.machine, Some(Ok(m)) if m.elevated)
    }

    fn browser_name(&self, id: &str) -> String {
        self.cat
            .browser(id)
            .map_or_else(|| id.to_owned(), |b| b.name.clone())
    }

    /// Draws the whole window into `ui`; [`eframe::App::ui`] calls this.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.titled != Some(self.lang) {
            self.titled = Some(self.lang);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(window_title(self.lang)));
        }
        if self.styled != Some(self.dark) {
            let dark = self.dark;
            self.set_dark(&ctx, dark);
        }
        self.poll(&ctx);
        self.ask_running();
        if !self.jobs.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // Keeps "running / closed" current while the window is idle.
        ctx.request_repaint_after(RUNNING_EVERY);
        let p = theme::current(&ctx);
        let bar = |fill| {
            egui::Frame::new()
                .fill(fill)
                .inner_margin(Margin::symmetric(16, 0))
                .stroke(Stroke::new(1.0, p.border))
        };
        egui::Panel::top("top")
            .frame(bar(p.panel))
            .show(ui, |ui| self.top_bar(ui));
        if self.tab == Tab::Features && self.selected.is_some() {
            egui::Panel::bottom("actions")
                .frame(bar(p.panel))
                .show(ui, |ui| self.action_bar(ui));
        }
        egui::Panel::left("browsers")
            .resizable(true)
            .default_size(36.0 * GRID)
            .frame(
                egui::Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(12, 0)),
            )
            .show(ui, |ui| self.browser_list(ui));
        if self.preview.is_some() {
            egui::Panel::right("plan")
                .resizable(true)
                .default_size(44.0 * GRID)
                .min_size(34.0 * GRID)
                .max_size(60.0 * GRID)
                .frame(
                    egui::Frame::new()
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, p.border))
                        .inner_margin(Margin::symmetric(16, 0)),
                )
                .show(ui, |ui| self.plan_panel(ui));
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ui, |ui| match self.tab {
                Tab::Features => self.feature_list(ui),
                Tab::Revert => self.revert_tab(ui),
                Tab::History => self.history_tab(ui),
                Tab::Check => self.check_tab(ui),
            });
        self.apply_window(&ctx);
        self.revert_window(&ctx);
        self.result_window(&ctx);
    }

    /// Opens the confirmation for writing what `v` plans.
    fn open_apply_ask(&mut self, v: &PlanView) {
        let daily =
            v.browser == "chrome" || adapters::apply::FIREFOX_DAILY.contains(&v.browser.as_str());
        self.apply_ask = Some(ApplyAsk {
            browser: v.browser.clone(),
            name: v.name.clone(),
            features: self.checked(),
            to_write: v.writes.len(),
            removals: self.removals(),
            additions: self.additions(),
            daily,
            daily_ok: false,
            params: self.params_of_selected(),
        });
    }

    // ------------------------------------------------------------------ workers

    fn spawn(&mut self, work: impl FnOnce() -> Loaded + Send + 'static) {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        self.jobs.push(rx);
    }

    /// Every few seconds, whether each browser runs (a browser started or closed after the
    /// window opened is shown as it is).
    fn ask_running(&mut self) {
        if self.running_busy
            || self
                .running_asked
                .is_some_and(|t| t.elapsed() < RUNNING_EVERY)
        {
            return;
        }
        let Some(Ok(m)) = &self.machine else { return };
        let exes = m.exes.clone();
        self.running_asked = Some(std::time::Instant::now());
        self.running_busy = true;
        self.spawn(move || {
            Loaded::Running(
                exes.into_iter()
                    .map(|(id, exe)| (id, HostSystem.is_exe_running(&exe)))
                    .collect(),
            )
        });
    }

    fn load_machine(&mut self) {
        let cat = Arc::clone(&self.cat);
        self.machine = None;
        self.spawn(move || Loaded::Machine(read_machine(&cat)));
    }

    fn load_features(&mut self, browser: String) {
        let cat = Arc::clone(&self.cat);
        self.features = None;
        self.spawn(move || {
            let plans: Result<Vec<_>, String> = vm::availability_requests(&cat, &browser)
                .iter()
                .map(|req| engine::compute_plan(&cat, &HostSystem, req))
                .collect();
            let rows = plans.map(|plans| {
                let mine: Vec<_> = plans
                    .iter()
                    .flat_map(|p| p.browsers.iter())
                    .filter(|b| b.browser == browser)
                    .collect();
                // Shortcut features are planned by the shortcut planner, not by these plans.
                vm::feature_rows_with(&cat, &mine, &vm::shortcut_features(&cat, &browser))
            });
            Loaded::Features(browser, rows)
        });
    }

    fn load_preview(&mut self) {
        let Some(browser) = self.selected.clone() else {
            return;
        };
        let checked = self.checked();
        let removals = self.removals();
        let lang = self.lang;
        let params = self.params_of_selected();
        let cat = Arc::clone(&self.cat);
        self.preview = Some(None);
        self.spawn(move || {
            let req = vm::selection_request_with(&browser, &checked, &params);
            let views = engine::compute_plan(&cat, &HostSystem, &req).and_then(|plan| {
                let shortcuts = engine::compute_shortcuts(&cat, &HostSystem, &req, &plan)?;
                let mut views = vm::plan_views(&cat, &plan, &shortcuts, &|exe| {
                    HostSystem.is_process_running(exe)
                });
                // Applied features switched off: what their revert restores.
                if !removals.is_empty() {
                    let mut backend = adapters::apply::host_backend()?;
                    let preview = engine::write::revert_preview(
                        backend.as_mut(),
                        &vm::undo_selector(&browser, &removals),
                    )?;
                    if let Some(v) = views.iter_mut().find(|v| v.browser == browser) {
                        v.reverts = vm::revert_lines(&preview.chosen);
                        // Shared with a feature that stays on: left as it is.
                        v.reverts.extend(
                            vm::revert_lines(&preview.shared)
                                .into_iter()
                                .map(|l| format!("{} ({})", l, t(lang, "kept_shared"))),
                        );
                    }
                }
                Ok(views)
            });
            Loaded::Preview(views)
        });
    }

    fn start_apply(&mut self, ask: &ApplyAsk) {
        let cat = Arc::clone(&self.cat);
        let req = ApplyRequest {
            plan: vm::selection_request_with(&ask.browser, &ask.features, &ask.params),
            chrome_confirmed: ask.daily_ok && ask.browser == "chrome",
            firefox_confirmed: ask.daily_ok
                && adapters::apply::FIREFOX_DAILY.contains(&ask.browser.as_str()),
            shortcuts_only: false,
        };
        // Undo of this write reverts what it switched on, not what was applied before.
        let undo = (!ask.additions.is_empty()).then(|| Undo {
            browser: ask.browser.clone(),
            features: ask.additions.clone(),
        });
        let removals = ask.removals.clone();
        let browser = ask.browser.clone();
        let write = !ask.features.is_empty();
        self.result = Some(None);
        let lang = self.lang;
        self.spawn(move || {
            let mut lines = Vec::new();
            // Switched-off features go back first; then what stays on is written. After a revert
            // the write always runs: a setting a reverted feature shared with one that stays was
            // just restored and is written again here.
            let outcome = (|| {
                if !removals.is_empty() {
                    revert(
                        &vm::undo_selector(&browser, &removals),
                        false,
                        lang,
                        &mut lines,
                    )?;
                }
                if write {
                    let before = lines.len();
                    apply(&cat, &req, lang, &mut lines)?;
                    // "Nothing to write" after a revert is not news.
                    if !removals.is_empty()
                        && lines.len() == before + 1
                        && lines[before] == t(lang, "nothing_to_write")
                    {
                        lines.pop();
                    }
                }
                Ok::<(), String>(())
            })();
            Loaded::Done(lines, outcome.err(), undo)
        });
    }

    fn start_revert(&mut self, selector: state::Selector, everything_confirmed: bool) {
        self.result = Some(None);
        let lang = self.lang;
        self.spawn(move || {
            let mut lines = Vec::new();
            let outcome = revert(&selector, everything_confirmed, lang, &mut lines);
            Loaded::Done(lines, outcome.err(), None)
        });
    }

    fn start_check(&mut self) {
        self.check = Some(None);
        self.spawn(|| {
            Loaded::Checked((|| {
                let mut backend = adapters::apply::host_backend()?;
                let (st, _) =
                    adapters::apply::read_state(backend.as_mut()).map_err(|e| e.to_string())?;
                Ok(vm::check_rows(&adapters::check::check(&st, &HostSystem)))
            })())
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let mut done = Vec::new();
        self.jobs.retain(|rx| match rx.try_recv() {
            Ok(msg) => {
                done.push(msg);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        });
        for msg in done {
            match msg {
                Loaded::Machine(m) => {
                    if let Ok(m) = &m {
                        for (id, image) in &m.icons {
                            if !self.icons.contains_key(id) {
                                let texture = ctx.load_texture(
                                    format!("browser-icon-{id}"),
                                    image.clone(),
                                    egui::TextureOptions::LINEAR,
                                );
                                self.icons.insert(id.clone(), texture);
                            }
                        }
                    }
                    self.machine = Some(m);
                    self.sync_checked();
                }
                Loaded::Running(states) => {
                    self.running_busy = false;
                    if let Some(Ok(m)) = &mut self.machine {
                        for (id, running) in states {
                            if let Some(row) = m.browsers.iter_mut().find(|b| b.id == id) {
                                row.running = running;
                            }
                        }
                    }
                }
                Loaded::Features(id, rows) => {
                    if self.selected.as_deref() == Some(id.as_str()) {
                        self.features = Some(rows);
                    }
                }
                Loaded::Preview(views) => {
                    if self.preview.is_some() {
                        self.preview = Some(Some(views));
                    }
                    if std::mem::take(&mut self.apply_after_preview) {
                        let first = match &self.preview {
                            Some(Some(Ok(views))) => views.iter().find(|v| !v.is_empty()).cloned(),
                            _ => None,
                        };
                        if let Some(v) = first {
                            self.open_apply_ask(&v);
                            self.preview = None;
                        }
                    }
                }
                Loaded::Done(lines, error, undo) => {
                    for l in &lines {
                        log(l);
                    }
                    if let Some(e) = &error {
                        log(&format!("error: {e}"));
                    }
                    self.result = Some(Some((lines, error, undo)));
                    // What is applied changed: read the machine again.
                    self.load_machine();
                    if let Some(id) = self.selected.clone() {
                        self.load_features(id);
                    }
                }
                Loaded::Checked(rows) => self.check = Some(Some(rows)),
            }
        }
    }

    // ------------------------------------------------------------------ panels

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let p = theme::current(ui.ctx());
        ui.add_space(GRID);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(icons::SHIELD_CHECK)
                    .size(24.0)
                    .color(p.accent),
            );
            ui.label(
                RichText::new("Browser Forge")
                    .family(theme::semibold())
                    .size(18.0),
            );
            ui.add_space(2.0 * GRID);
            for (tab, key, icon) in [
                (Tab::Features, "tab_features", icons::SLIDERS),
                (Tab::Revert, "tab_revert", icons::UNDO),
                (Tab::History, "tab_history", icons::HISTORY),
                (Tab::Check, "tab_check", icons::PULSE),
            ] {
                let selected = self.tab == tab;
                let text = RichText::new(format!("{icon}  {}", t(lang, key)));
                let text = if selected {
                    text.color(p.accent).family(theme::semibold())
                } else {
                    text.color(p.dim)
                };
                let button = egui::Button::new(text)
                    .frame(selected)
                    .min_size(egui::vec2(0.0, 4.0 * GRID));
                if ui.add(button).clicked() {
                    self.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(icons::REFRESH)
                            .min_size(egui::vec2(4.0 * GRID, 4.0 * GRID)),
                    )
                    .on_hover_text(t(lang, "refresh"))
                    .clicked()
                {
                    self.selected = None;
                    self.features = None;
                    self.load_machine();
                }
                let (theme_icon, theme_tip) = if self.dark {
                    (icons::SUN, t(lang, "light"))
                } else {
                    (icons::MOON, t(lang, "dark"))
                };
                if ui
                    .add(egui::Button::new(theme_icon).min_size(egui::vec2(4.0 * GRID, 4.0 * GRID)))
                    .on_hover_text(theme_tip)
                    .clicked()
                {
                    let dark = !self.dark;
                    self.set_dark(ui.ctx(), dark);
                }
                let other = if lang == Lang::Cs { "EN" } else { "CZ" };
                if ui
                    .add(
                        egui::Button::new(format!("{}  {other}", icons::TRANSLATE))
                            .min_size(egui::vec2(0.0, 4.0 * GRID)),
                    )
                    .clicked()
                {
                    self.lang = if lang == Lang::Cs { Lang::En } else { Lang::Cs };
                }
                self.profile_menu(ui);
            });
        });
        if matches!(&self.machine, Some(Ok(m)) if !m.elevated) {
            ui.add_space(GRID);
            egui::Frame::new()
                .fill(p.warn.gamma_multiply(if p.dark { 0.14 } else { 0.10 }))
                .stroke(Stroke::new(1.0, p.warn.gamma_multiply(0.6)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(icons::SHIELD_WARNING)
                                .size(18.0)
                                .color(p.warn),
                        );
                        ui.label(t(lang, "not_elevated"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, t(lang, "relaunch"), true).clicked() {
                                let relaunched = std::env::current_exe()
                                    .and_then(|exe| adapters::apply::relaunch_elevated(&exe));
                                if relaunched.is_ok() {
                                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                        });
                    });
                });
        }
        ui.add_space(GRID);
    }

    /// Save and load the profile (browser-forge.yaml), in a menu of the top bar.
    fn profile_menu(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let p = theme::current(ui.ctx());
        ui.menu_button(
            format!("{}  {}", icons::SAVE, t(lang, "profile_menu")),
            |ui| {
                ui.set_min_width(44.0 * GRID);
                ui.label(RichText::new(t(lang, "profile")).small().color(p.dim));
                ui.add(
                    egui::TextEdit::singleline(&mut self.profile_path).desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    if widgets::button(
                        ui,
                        format!("{}  {}", icons::SAVE, t(lang, "save_profile")),
                        true,
                    )
                    .clicked()
                    {
                        self.save_profile();
                    }
                    if widgets::button(
                        ui,
                        format!("{}  {}", icons::OPEN, t(lang, "load_profile")),
                        true,
                    )
                    .clicked()
                    {
                        self.load_profile();
                    }
                });
                match &self.notice {
                    Some(Ok(path)) => {
                        ui.label(
                            RichText::new(format!(
                                "{} {} {path}",
                                icons::CHECK,
                                t(lang, "profile_ok")
                            ))
                            .small()
                            .color(p.ok),
                        );
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).small().color(p.danger));
                    }
                    None => {}
                }
            },
        );
    }

    fn browser_list(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let p = theme::current(ui.ctx());
        ui.add_space(GRID);
        ui.label(
            RichText::new(t(lang, "browsers").to_uppercase())
                .small()
                .color(p.dim),
        );
        let rows = match &self.machine {
            None => {
                widgets::skeleton_cards(ui, 5, 6.0 * GRID);
                return;
            }
            Some(Err(e)) => {
                widgets::empty_state(ui, icons::WARNING, t(lang, "error"), e);
                return;
            }
            Some(Ok(m)) => m.browsers.clone(),
        };
        if rows.is_empty() {
            widgets::empty_state(
                ui,
                icons::BROWSERS,
                t(lang, "no_browsers"),
                t(lang, "no_browsers_hint"),
            );
            return;
        }
        let mut pick = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for b in &rows {
                    let selected = self.selected.as_deref() == Some(b.id.as_str());
                    let card = widgets::card(&p, selected).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            match self.icons.get(&b.id) {
                                Some(tex) => {
                                    ui.add(
                                        egui::Image::new(tex)
                                            .fit_to_exact_size(egui::vec2(4.0 * GRID, 4.0 * GRID)),
                                    );
                                }
                                None => widgets::letter_icon(
                                    ui,
                                    b.name.chars().next().unwrap_or('?'),
                                    4.0 * GRID,
                                ),
                            }
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&b.name).family(theme::semibold()),
                                    )
                                    .truncate(),
                                );
                                ui.label(
                                    RichText::new(b.version.as_deref().unwrap_or_default())
                                        .small()
                                        .color(p.dim),
                                );
                            });
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0.5 * GRID, 0.5 * GRID);
                            if b.running {
                                widgets::chip(
                                    ui,
                                    format!("{} {}", icons::LIGHTNING, t(lang, "running")),
                                    p.info,
                                );
                            } else {
                                widgets::chip(ui, t(lang, "closed"), p.dim);
                            }
                            if b.verified {
                                widgets::chip(
                                    ui,
                                    format!("{} {}", icons::CHECK, t(lang, "verified")),
                                    p.ok,
                                );
                            } else {
                                widgets::chip(
                                    ui,
                                    format!("{} {}", icons::WARNING, t(lang, "experimental")),
                                    p.warn,
                                );
                            }
                            if b.applied > 0 {
                                widgets::chip(
                                    ui,
                                    format!("{}: {}", t(lang, "applied"), b.applied),
                                    p.accent,
                                );
                            }
                        });
                    });
                    let response = ui
                        .interact(
                            card.response.rect,
                            ui.scope_id().with(&b.id),
                            Sense::click(),
                        )
                        .on_hover_text(&b.install_dir);
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, selected, &b.name)
                    });
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if response.clicked() {
                        pick = Some(b.id.clone());
                    }
                }
            });
        if let Some(id) = pick {
            if self.selected.as_deref() != Some(id.as_str()) {
                self.selected = Some(id.clone());
                self.tab = Tab::Features;
                self.load_features(id);
            }
        }
    }

    /// The action bar under the features: how many changes are selected, Preview and Apply.
    fn action_bar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let p = theme::current(ui.ctx());
        // Changes against what is applied: switched on (written) and switched off (reverted).
        let count = self.additions().len() + self.removals().len();
        let elevated = self.elevated();
        ui.add_space(GRID);
        ui.horizontal(|ui| {
            ui.label(RichText::new(icons::LIST_CHECKS).size(18.0).color(p.dim));
            ui.label(format!("{} {count}", t(lang, "selected_changes")));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let apply = widgets::primary_button(
                    ui,
                    format!("{}  {}", icons::CHECK, t(lang, "apply_btn")),
                    count > 0 && elevated,
                );
                let apply = if elevated {
                    apply
                } else {
                    apply.on_disabled_hover_text(t(lang, "not_elevated"))
                };
                if apply.clicked() {
                    self.apply_after_preview = true;
                    self.load_preview();
                }
                if widgets::button(
                    ui,
                    format!("{}  {}", icons::EYE, t(lang, "preview_btn")),
                    count > 0,
                )
                .clicked()
                {
                    self.apply_after_preview = false;
                    self.load_preview();
                }
            });
        });
        ui.add_space(GRID);
    }

    fn feature_list(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let p = theme::current(ui.ctx());
        let Some(selected) = self.selected.clone() else {
            widgets::empty_state(
                ui,
                icons::BROWSERS,
                t(lang, "pick_browser"),
                t(lang, "pick_browser_hint"),
            );
            return;
        };
        let mut cats = match &self.features {
            None => {
                ui.add_space(GRID);
                widgets::skeleton_cards(ui, 6, 6.0 * GRID);
                return;
            }
            Some(Err(e)) => {
                widgets::empty_state(ui, icons::WARNING, t(lang, "error"), e);
                return;
            }
            Some(Ok(c)) => c.clone(),
        };
        tr::categories(&self.cat, lang, &mut cats);

        // Search and presets.
        ui.add_space(GRID);
        ui.horizontal(|ui| {
            ui.label(RichText::new(icons::SEARCH).size(16.0).color(p.dim));
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(t(lang, "search_hint"))
                    .desired_width(32.0 * GRID),
            );
        });
        let presets = vm::presets(&self.cat);
        let mut use_preset = None;
        ui.add_space(GRID / 2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(GRID, GRID);
            ui.label(RichText::new(t(lang, "preset")).color(p.dim));
            for (id, title) in &presets {
                let title = tr::preset_title(&self.cat, lang, id, title);
                let pill = widgets::pill(ui, title, self.preset == *id);
                let pill = match tr::preset_description(&self.cat, lang, id) {
                    Some(d) => pill.on_hover_text(d),
                    None => pill,
                };
                if pill.clicked() {
                    use_preset = Some(id.clone());
                }
            }
            if widgets::button(
                ui,
                format!("{}  {}", icons::X_CIRCLE, t(lang, "clear")),
                true,
            )
            .clicked()
            {
                self.checked.insert(selected.clone(), BTreeSet::new());
                self.preset.clear();
            }
        });
        if let Some(id) = use_preset {
            match vm::preset_features(&self.cat, &id) {
                Ok(features) => {
                    let available: BTreeSet<&str> = cats
                        .iter()
                        .flat_map(|c| &c.features)
                        .filter(|f| f.availability == Availability::Available)
                        .map(|f| f.id.as_str())
                        .collect();
                    let picked = features
                        .into_iter()
                        .filter(|f| available.contains(f.as_str()))
                        .collect();
                    self.checked.insert(selected.clone(), picked);
                    self.preset = id;
                }
                Err(e) => self.notice = Some(Err(e)),
            }
        }
        ui.add_space(GRID);

        let query = self.search.trim().to_lowercase();
        let matches = |f: &vm::FeatureRow| {
            query.is_empty()
                || f.title.to_lowercase().contains(&query)
                || f.description.to_lowercase().contains(&query)
                || f.id.to_lowercase().contains(&query)
        };
        let cat = Arc::clone(&self.cat);
        let applied = self.applied_of(&selected);
        let params = self.params.entry(selected.clone()).or_default();
        let checked = self.checked.entry(selected).or_default();
        let mut shown = 0;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, c) in cats.iter().enumerate() {
                    let visible: Vec<&vm::FeatureRow> =
                        c.features.iter().filter(|f| matches(f)).collect();
                    if visible.is_empty() {
                        continue;
                    }
                    shown += visible.len();
                    let on_count = c
                        .features
                        .iter()
                        .filter(|f| checked.contains(&f.id))
                        .count();
                    let header = RichText::new(format!(
                        "{}  {}   {on_count}/{}",
                        icons::category(&c.category),
                        c.title,
                        c.features.len()
                    ))
                    .family(theme::semibold())
                    .size(15.0);
                    let mut section = egui::CollapsingHeader::new(header)
                        .id_salt(&c.category)
                        .default_open(i == 0);
                    if !query.is_empty() {
                        section = section.open(Some(true));
                    }
                    section.show(ui, |ui| {
                        for f in visible {
                            let mut choice = Choice {
                                applied: &applied,
                                checked,
                                params,
                            };
                            feature_card(ui, &p, lang, &cat, f, &mut choice);
                        }
                    });
                }
                if shown == 0 {
                    widgets::empty_state(ui, icons::SEARCH, t(lang, "no_match"), &self.search);
                }
            });
    }

    /// The icon of a browser (from its executable) or a letter in a circle.
    fn browser_badge(&self, ui: &mut egui::Ui, id: &str, name: &str, size: f32) {
        match self.icons.get(id) {
            Some(tex) => {
                ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(size, size)));
            }
            None => widgets::letter_icon(ui, name.chars().next().unwrap_or('?'), size),
        }
    }

    fn revert_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let p = theme::current(ui.ctx());
        ui.add_space(2.0 * GRID);
        widgets::section_title(ui, icons::UNDO, t(lang, "tab_revert"));
        ui.label(RichText::new(t(lang, "revert_note")).color(p.dim));
        ui.add_space(GRID);
        let applied = match &self.machine {
            Some(Ok(m)) => m.applied.clone(),
            Some(Err(e)) => {
                widgets::empty_state(ui, icons::WARNING, t(lang, "error"), e);
                return;
            }
            None => {
                widgets::skeleton_cards(ui, 3, 6.0 * GRID);
                return;
            }
        };
        if applied.is_empty() {
            widgets::empty_state(
                ui,
                icons::CHECK,
                t(lang, "nothing_applied"),
                t(lang, "nothing_applied_hint"),
            );
            return;
        }
        let mut ask = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for b in &applied {
                    let name = self.browser_name(&b.browser);
                    let total: usize = b.features.iter().map(|(_, n)| n).sum();
                    widgets::card(&p, false).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            self.browser_badge(ui, &b.browser, &name, 3.0 * GRID);
                            ui.label(RichText::new(&name).family(theme::semibold()).size(15.0));
                            widgets::chip(ui, format!("{}: {total}", t(lang, "applied")), p.accent);
                        });
                        ui.add_space(GRID / 2.0);
                        for (feature, n) in &b.features {
                            ui.separator();
                            ui.horizontal(|ui| {
                                let title = tr::feature_title(&self.cat, lang, feature)
                                    .unwrap_or_else(|| feature.clone());
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(title).family(theme::semibold()));
                                    ui.label(
                                        RichText::new(format!("{feature} · {n}"))
                                            .small()
                                            .color(p.dim),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let label = format!(
                                            "{}  {}",
                                            icons::UNDO,
                                            t(lang, "revert_feature")
                                        );
                                        if widgets::button(ui, label, true).clicked() {
                                            ask = Some(RevertAsk {
                                                selector: vm::undo_selector(
                                                    &b.browser,
                                                    std::slice::from_ref(feature),
                                                ),
                                                title: format!("{name}: {feature}"),
                                                word: None,
                                                typed: String::new(),
                                            });
                                        }
                                    },
                                );
                            });
                        }
                        ui.separator();
                        if widgets::danger_button(ui, t(lang, "revert_browser"), true).clicked() {
                            ask = Some(RevertAsk {
                                selector: state::Selector {
                                    features: Vec::new(),
                                    browser: Some(b.browser.clone()),
                                    all: false,
                                },
                                title: name.clone(),
                                word: Some(b.browser.clone()),
                                typed: String::new(),
                            });
                        }
                    });
                    ui.add_space(GRID);
                }
                widgets::card(&p, false)
                    .stroke(Stroke::new(1.0, p.danger.gamma_multiply(0.6)))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{}  {}",
                                        icons::WARNING,
                                        t(lang, "danger_zone")
                                    ))
                                    .family(theme::semibold())
                                    .color(p.danger),
                                );
                                ui.label(
                                    RichText::new(t(lang, "revert_all_note"))
                                        .small()
                                        .color(p.dim),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if widgets::danger_button(ui, t(lang, "revert_all"), true)
                                        .clicked()
                                    {
                                        ask = Some(RevertAsk {
                                            selector: state::Selector {
                                                features: Vec::new(),
                                                browser: None,
                                                all: true,
                                            },
                                            title: t(lang, "revert_all")
                                                .trim_end_matches('…')
                                                .to_owned(),
                                            word: Some("all".into()),
                                            typed: String::new(),
                                        });
                                    }
                                },
                            );
                        });
                    });
            });
        if ask.is_some() {
            self.revert_ask = ask;
        }
    }

    fn history_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let p = theme::current(ui.ctx());
        ui.add_space(2.0 * GRID);
        widgets::section_title(ui, icons::HISTORY, t(lang, "tab_history"));
        ui.label(RichText::new(t(lang, "history_note")).color(p.dim));
        ui.add_space(GRID);
        let rows = match &self.machine {
            Some(Ok(m)) => m.history.clone(),
            Some(Err(e)) => {
                widgets::empty_state(ui, icons::WARNING, t(lang, "error"), e);
                return;
            }
            None => {
                widgets::skeleton_cards(ui, 4, 4.0 * GRID);
                return;
            }
        };
        if rows.is_empty() {
            widgets::empty_state(
                ui,
                icons::HISTORY,
                t(lang, "history_empty"),
                t(lang, "history_empty_hint"),
            );
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for r in &rows {
                    widgets::card(&p, false).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (label, color) = match r.status {
                                "applied" => (t(lang, "status_applied"), p.accent),
                                "reverted" => (t(lang, "status_reverted"), p.dim),
                                _ => (t(lang, "status_pending"), p.warn),
                            };
                            widgets::chip(ui, label, color);
                            ui.label(
                                RichText::new(self.browser_name(&r.browser))
                                    .family(theme::semibold()),
                            );
                            ui.label(RichText::new(&r.features).color(p.dim));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(RichText::new(&r.time).small().color(p.dim));
                                },
                            );
                        });
                        ui.add(
                            egui::Label::new(RichText::new(&r.place).small().color(p.dim))
                                .truncate(),
                        );
                        ui.horizontal_wrapped(|ui| {
                            widgets::chip(ui, tr::value(lang, &r.before), p.dim);
                            ui.label(RichText::new("->").color(p.dim));
                            widgets::chip(ui, tr::value(lang, &r.after), p.accent);
                        });
                    });
                }
            });
    }

    fn check_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let p = theme::current(ui.ctx());
        ui.add_space(2.0 * GRID);
        ui.horizontal(|ui| {
            widgets::section_title(ui, icons::PULSE, t(lang, "tab_check"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let running = matches!(self.check, Some(None));
                if widgets::primary_button(
                    ui,
                    format!("{}  {}", icons::PULSE, t(lang, "check_run")),
                    !running,
                )
                .clicked()
                {
                    self.start_check();
                }
            });
        });
        ui.label(RichText::new(t(lang, "check_note")).color(p.dim));
        ui.add_space(GRID);
        let rows = match &self.check {
            None => {
                widgets::empty_state(
                    ui,
                    icons::PULSE,
                    t(lang, "check_idle"),
                    t(lang, "check_idle_hint"),
                );
                return;
            }
            Some(None) => {
                widgets::skeleton_cards(ui, 3, 4.0 * GRID);
                return;
            }
            Some(Some(Err(e))) => {
                widgets::empty_state(ui, icons::WARNING, t(lang, "error"), e);
                return;
            }
            Some(Some(Ok(rows))) => rows.clone(),
        };
        if rows.is_empty() {
            widgets::empty_state(
                ui,
                icons::CHECK,
                t(lang, "nothing_applied"),
                t(lang, "nothing_applied_hint"),
            );
            return;
        }
        let problems = rows.iter().filter(|r| r.status != "ok").count();
        ui.horizontal(|ui| {
            widgets::chip(
                ui,
                format!(
                    "{} {}: {}",
                    icons::CHECK,
                    t(lang, "check_ok"),
                    rows.len() - problems
                ),
                p.ok,
            );
            let color = if problems == 0 { p.dim } else { p.danger };
            widgets::chip(
                ui,
                format!(
                    "{} {}: {problems}",
                    icons::WARNING,
                    t(lang, "check_problems")
                ),
                color,
            );
        });
        ui.add_space(GRID);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for r in &rows {
                    let color = match r.status {
                        "ok" => p.ok,
                        "CAME BACK" | "UNREADABLE" => p.danger,
                        _ => p.warn,
                    };
                    widgets::card(&p, false).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            widgets::chip(ui, r.status, color);
                            ui.label(
                                RichText::new(self.browser_name(&r.browser))
                                    .family(theme::semibold()),
                            );
                            ui.label(RichText::new(&r.features).color(p.dim));
                        });
                        ui.add(
                            egui::Label::new(RichText::new(&r.what).small().color(p.dim))
                                .truncate(),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(t(lang, "expected")).small().color(p.dim));
                            widgets::chip(ui, tr::value(lang, &r.expected), p.dim);
                            ui.label(RichText::new(t(lang, "found")).small().color(p.dim));
                            widgets::chip(ui, tr::value(lang, &r.found), color);
                        });
                    });
                }
            });
    }

    /// The plan, as a panel on the right: per browser what would be written, what stays, and
    /// warnings; the Apply button stays at the top so a long plan never hides it.
    fn plan_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let p = theme::current(ui.ctx());
        let mut close = false;
        ui.add_space(2.0 * GRID);
        ui.horizontal(|ui| {
            widgets::section_title(ui, icons::EYE, t(lang, "preview_title"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(icons::X_CIRCLE).frame(false))
                    .on_hover_text(t(lang, "close"))
                    .clicked()
                {
                    close = true;
                }
            });
        });
        ui.add_space(GRID);
        match &self.preview {
            None => {}
            Some(None) => widgets::skeleton_cards(ui, 3, 6.0 * GRID),
            Some(Some(Err(e))) => widgets::empty_state(ui, icons::WARNING, t(lang, "error"), e),
            Some(Some(Ok(views))) => {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for v in views {
                            ui.horizontal(|ui| {
                                self.browser_badge(ui, &v.browser, &v.name, 3.0 * GRID);
                                ui.label(
                                    RichText::new(&v.name).family(theme::semibold()).size(15.0),
                                );
                                if !v.is_empty() {
                                    widgets::chip(
                                        ui,
                                        format!("{}: {}", t(lang, "to_write"), v.writes.len()),
                                        p.accent,
                                    );
                                }
                                if v.requires_admin {
                                    widgets::chip(
                                        ui,
                                        format!("{} {}", icons::SHIELD, t(lang, "admin")),
                                        p.dim,
                                    );
                                }
                            });
                            for w in &v.warnings {
                                widgets::callout(ui, icons::WARNING, &tr::message(lang, w), p.warn);
                            }
                            if v.is_empty() {
                                widgets::callout(
                                    ui,
                                    icons::CHECK,
                                    t(lang, "nothing_to_write"),
                                    p.ok,
                                );
                            } else {
                                if !v.writes.is_empty() {
                                    ui.label(
                                        RichText::new(t(lang, "will_write"))
                                            .family(theme::semibold()),
                                    );
                                    for l in &v.writes {
                                        diff_row(ui, &p, lang, l, true);
                                    }
                                }
                                if !v.reverts.is_empty() {
                                    ui.label(
                                        RichText::new(t(lang, "will_revert"))
                                            .family(theme::semibold()),
                                    );
                                    for l in &v.reverts {
                                        widgets::callout(
                                            ui,
                                            icons::UNDO,
                                            &tr::value(lang, l),
                                            p.info,
                                        );
                                    }
                                }
                            }
                            if !v.other.is_empty() {
                                egui::CollapsingHeader::new(format!(
                                    "{} ({})",
                                    t(lang, "unchanged_kept"),
                                    v.other.len()
                                ))
                                .id_salt(format!("other-{}", v.browser))
                                .show(ui, |ui| {
                                    for l in &v.other {
                                        diff_row(ui, &p, lang, l, false);
                                    }
                                });
                            }
                            ui.add_space(2.0 * GRID);
                        }
                    });
            }
        }
        if close {
            self.preview = None;
        }
    }

    fn apply_window(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let p = theme::current(ctx);
        let Some(ask) = &mut self.apply_ask else {
            return;
        };
        let mut go = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("apply-ask")).show(ctx, |ui| {
            ui.set_width(52.0 * GRID);
            widgets::section_title(ui, icons::CHECK, t(lang, "apply_title"));
            ui.add_space(GRID);
            ui.label(RichText::new(&ask.name).family(theme::semibold()));
            ui.label(format!("{} {}", t(lang, "apply_summary"), ask.to_write));
            if !ask.removals.is_empty() {
                // Applied features switched off: reverted first.
                let names: Vec<String> = ask
                    .removals
                    .iter()
                    .map(|f| tr::feature_title(&self.cat, lang, f).unwrap_or_else(|| f.clone()))
                    .collect();
                widgets::callout(
                    ui,
                    icons::UNDO,
                    &format!("{} {}", t(lang, "apply_summary_revert"), names.join(", ")),
                    p.info,
                );
            }
            // What this write switches on; features already applied stay as they are.
            ui.add(
                egui::Label::new(
                    RichText::new(
                        ask.additions
                            .iter()
                            .map(|f| {
                                tr::feature_title(&self.cat, lang, f).unwrap_or_else(|| f.clone())
                            })
                            .collect::<Vec<_>>()
                            .join(", "),
                    )
                    .small()
                    .color(p.dim),
                )
                .wrap(),
            );
            widgets::callout(ui, icons::SAVE, t(lang, "backup_note"), p.info);
            if ask.daily {
                widgets::callout(ui, icons::WARNING, t(lang, "daily_text"), p.warn);
                ui.checkbox(&mut ask.daily_ok, t(lang, "daily_ok"));
            }
            ui.add_space(GRID);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ready = !ask.daily || ask.daily_ok;
                    if widgets::primary_button(ui, t(lang, "confirm"), ready).clicked() {
                        go = true;
                    }
                    if widgets::button(ui, t(lang, "cancel"), true).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if go {
            if let Some(ask) = self.apply_ask.take() {
                self.preview = None;
                self.start_apply(&ask);
            }
        } else if cancel || modal.should_close() {
            self.apply_ask = None;
        }
    }

    fn revert_window(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let p = theme::current(ctx);
        let Some(ask) = &mut self.revert_ask else {
            return;
        };
        let mut go = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("revert-ask")).show(ctx, |ui| {
            ui.set_width(52.0 * GRID);
            widgets::section_title(ui, icons::UNDO, t(lang, "revert_title"));
            ui.add_space(GRID);
            ui.label(RichText::new(&ask.title).family(theme::semibold()));
            let ready = match &ask.word {
                None => {
                    ui.label(t(lang, "revert_feature_q"));
                    true
                }
                Some(word) => {
                    widgets::callout(ui, icons::WARNING, t(lang, "revert_everything_q"), p.danger);
                    ui.label(RichText::new(word).monospace().family(theme::semibold()));
                    ui.add(egui::TextEdit::singleline(&mut ask.typed).desired_width(f32::INFINITY));
                    ask.typed.trim() == word
                }
            };
            ui.add_space(GRID);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let clicked = if ask.word.is_some() {
                        widgets::danger_button(ui, t(lang, "revert_do"), ready).clicked()
                    } else {
                        widgets::primary_button(ui, t(lang, "revert_do"), ready).clicked()
                    };
                    if clicked {
                        go = true;
                    }
                    if widgets::button(ui, t(lang, "cancel"), true).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if go {
            if let Some(ask) = self.revert_ask.take() {
                // Only a typed word (checked above) confirms a revert of everything.
                let everything_confirmed = ask.word.is_some();
                self.start_revert(ask.selector, everything_confirmed);
            }
        } else if cancel || modal.should_close() {
            self.revert_ask = None;
        }
    }

    fn result_window(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let p = theme::current(ctx);
        let Some(state) = &self.result else { return };
        let mut close = false;
        let mut undo = None;
        let modal = egui::Modal::new(egui::Id::unique("result")).show(ctx, |ui| {
            ui.set_width(60.0 * GRID);
            match state {
                None => {
                    widgets::section_title(ui, icons::REFRESH, t(lang, "working"));
                    widgets::skeleton_cards(ui, 2, 3.0 * GRID);
                }
                Some((lines, error, u)) => {
                    if error.is_some() {
                        widgets::section_title(ui, icons::WARNING, t(lang, "result_error"));
                    } else {
                        widgets::section_title(ui, icons::CHECK, t(lang, "result_ok"));
                    }
                    ui.add_space(GRID);
                    egui::ScrollArea::vertical()
                        .max_height(40.0 * GRID)
                        .show(ui, |ui| {
                            for l in lines {
                                ui.add(egui::Label::new(RichText::new(l).small()).wrap());
                            }
                        });
                    if let Some(e) = error {
                        widgets::callout(ui, icons::X_CIRCLE, e, p.danger);
                        if e.contains("is running") {
                            widgets::callout(ui, icons::WINDOW, t(lang, "close_browser"), p.info);
                        }
                    }
                    ui.add_space(GRID);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::primary_button(ui, t(lang, "close"), true).clicked() {
                                close = true;
                            }
                            if let Some(u) = u {
                                if !lines.is_empty()
                                    && widgets::button(
                                        ui,
                                        format!("{}  {}", icons::UNDO, t(lang, "undo")),
                                        true,
                                    )
                                    .clicked()
                                {
                                    undo = Some(u.clone());
                                }
                            }
                        });
                    });
                }
            }
        });
        let running = matches!(self.result, Some(None));
        if let Some(u) = undo {
            let name = self.browser_name(&u.browser);
            self.revert_ask = Some(RevertAsk {
                selector: vm::undo_selector(&u.browser, &u.features),
                title: format!("{name}: {}", u.features.join(", ")),
                word: None,
                typed: String::new(),
            });
            self.result = None;
        } else if close || (modal.should_close() && !running) {
            self.result = None;
        }
    }
}

/// One feature as a card: title, description, risk and availability chips, its parameters when
/// on, and the switch on the right.
/// What one browser's switches stand at: applied (state.json), checked, and the parameters.
struct Choice<'a> {
    applied: &'a BTreeSet<String>,
    checked: &'a mut BTreeSet<String>,
    params: &'a mut BTreeMap<String, String>,
}

fn feature_card(
    ui: &mut egui::Ui,
    p: &theme::Palette,
    lang: Lang,
    cat: &Catalog,
    f: &vm::FeatureRow,
    choice: &mut Choice<'_>,
) {
    let Choice {
        applied,
        checked,
        params,
    } = choice;
    let available = f.availability == Availability::Available;
    let is_applied = applied.contains(&f.id);
    let mut on = checked.contains(&f.id);
    widgets::card(p, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let switch_width = 6.0 * GRID;
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - switch_width).max(10.0 * GRID));
                let title = RichText::new(&f.title).family(theme::semibold());
                ui.add(egui::Label::new(if available {
                    title
                } else {
                    title.color(p.dim)
                }));
                if !f.description.is_empty() {
                    ui.add(
                        egui::Label::new(RichText::new(&f.description).small().color(p.dim)).wrap(),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.5 * GRID, 0.5 * GRID);
                    let (risk, color) = match f.risk.as_str() {
                        "safe" => (t(lang, "risk_safe"), p.ok),
                        "may-break" | "breaks" => (t(lang, "risk_breaks"), p.danger),
                        "" => ("", p.dim),
                        _ => (t(lang, "risk_changes"), p.warn),
                    };
                    if is_applied {
                        // On the machine now (state.json). Switching it off reverts it.
                        let chip = widgets::chip(
                            ui,
                            format!("{} {}", icons::CHECK, t(lang, "applied")),
                            p.accent,
                        );
                        if !on {
                            chip.on_hover_text(t(lang, "will_revert_hint"));
                        }
                    }
                    if !risk.is_empty() {
                        widgets::chip(ui, risk, color);
                    }
                    if let Availability::Unavailable(why) = &f.availability {
                        widgets::chip(
                            ui,
                            format!("{} {}", icons::X_CIRCLE, t(lang, "unavailable")),
                            p.dim,
                        )
                        .on_hover_text(why);
                        ui.label(RichText::new(why).small().italics().color(p.dim));
                    }
                });
                if vm::installs_extension(cat, &f.id) {
                    ui.label(
                        RichText::new(format!(
                            "{} {}",
                            icons::WARNING,
                            t(lang, "ext_policy_warning")
                        ))
                        .small()
                        .color(p.warn),
                    );
                }
                if on {
                    for spec in vm::feature_params(cat, &f.id) {
                        let value = params.entry(spec.key.clone()).or_default();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&spec.key).small().color(p.dim));
                            if spec.choices.is_empty() {
                                ui.add(
                                    egui::TextEdit::singleline(value)
                                        .hint_text(&spec.default)
                                        .desired_width(36.0 * GRID),
                                );
                            } else {
                                let shown = if value.is_empty() {
                                    spec.default.clone()
                                } else {
                                    value.clone()
                                };
                                egui::ComboBox::from_id_salt(&spec.key)
                                    .selected_text(shown)
                                    .show_ui(ui, |ui| {
                                        for c in &spec.choices {
                                            ui.selectable_value(value, c.clone(), c);
                                        }
                                    });
                            }
                        });
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let response = widgets::toggle(ui, &mut on, available);
                let response = response.on_hover_text(&f.id);
                if response.changed() {
                    if on {
                        checked.insert(f.id.clone());
                    } else {
                        checked.remove(&f.id);
                    }
                }
            });
        });
    });
}

/// One planned value: the setting, old -> new, and where it lives (hover: the features).
fn diff_row(ui: &mut egui::Ui, p: &theme::Palette, lang: Lang, l: &DiffLine, write: bool) {
    widgets::card(p, false)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&l.name).family(theme::semibold()))
                    .on_hover_text(&l.features);
                widgets::chip(ui, tr::value(lang, &l.old), p.dim);
                ui.label(RichText::new("->").color(p.dim));
                widgets::chip(
                    ui,
                    tr::value(lang, &l.new),
                    if write { p.accent } else { p.dim },
                );
            });
            ui.add(egui::Label::new(RichText::new(&l.place).small().color(p.dim)).truncate());
        });
}

/// Detected browsers, what Browser Forge applied and administrator rights (reads only).
fn read_machine(cat: &Catalog) -> Result<Machine, String> {
    let installed = detect::detect_browsers(cat, &HostSystem);
    let mut backend = adapters::apply::host_backend()?;
    let elevated = backend.is_elevated();
    let (st, _) = adapters::apply::read_state(backend.as_mut()).map_err(|e| e.to_string())?;
    Ok(Machine {
        browsers: vm::browser_rows(cat, &installed, &st, &|exe| HostSystem.is_exe_running(exe)),
        applied: vm::applied(&st),
        history: vm::history(&st),
        elevated,
        icons: installed
            .iter()
            .filter_map(|b| Some((b.id.clone(), browser_icon::from_exe(&HostSystem, &b.exe)?)))
            .collect(),
        exes: installed
            .iter()
            .map(|b| (b.id.clone(), b.exe.clone()))
            .collect(),
    })
}

/// Writes through `engine::write`, with the same rules and reports as `browser-forge apply`.
fn apply(
    cat: &Catalog,
    req: &ApplyRequest,
    lang: Lang,
    lines: &mut Vec<String>,
) -> Result<(), String> {
    let mut backend = adapters::apply::host_backend()?;
    let prepared = engine::write::prepare_apply(cat, &HostSystem, backend.as_ref(), req)?;
    if prepared.to_write == 0 {
        lines.push(t(lang, "nothing_to_write").into());
        return Ok(());
    }
    engine::write::apply_elevation(cat, backend.as_ref(), &prepared, req)?;
    // The same unit as the confirmation: values (policies and prefs), not state records.
    let planned: BTreeMap<String, (usize, usize)> = prepared
        .plan
        .browsers
        .iter()
        .map(|b| {
            (
                b.browser.clone(),
                engine::write::changes(b, req.shortcuts_only),
            )
        })
        .collect();
    engine::write::execute_apply(
        cat,
        &HostSystem,
        backend.as_mut(),
        &prepared,
        req,
        &mut |done| {
            lines.push(match done.kind {
                WrittenKind::Settings => {
                    let (policies, prefs) = planned.get(&done.browser).copied().unwrap_or_default();
                    format!(
                        "{}: {} {} ({} {policies}, {} {prefs})",
                        done.name,
                        t(lang, "written_values"),
                        policies + prefs,
                        t(lang, "policies"),
                        t(lang, "prefs"),
                    )
                }
                WrittenKind::Shortcuts => format!(
                    "{}: {} {}",
                    done.name,
                    t(lang, "written_shortcuts"),
                    done.written
                ),
            });
            for b in &done.backups {
                lines.push(format!("{} {b}", t(lang, "backup")));
            }
            if let Some(u) = &done.undo {
                lines.push(format!("{} {u}", t(lang, "undo_cli")));
            }
            Ok(())
        },
    )
}

/// Reverts through `engine::write`, with the same rules and reports as `browser-forge revert`.
fn revert(
    selector: &state::Selector,
    everything_confirmed: bool,
    lang: Lang,
    lines: &mut Vec<String>,
) -> Result<(), String> {
    let mut backend = adapters::apply::host_backend()?;
    let preview = engine::write::revert_preview(backend.as_mut(), selector)?;
    if preview.chosen.is_empty() {
        lines.push(t(lang, "nothing_applied").into());
        return Ok(());
    }
    let done = engine::write::revert(
        &HostSystem,
        backend.as_mut(),
        selector,
        everything_confirmed,
    )?;
    lines.push(format!(
        "{} {}; {} {}; {} {}",
        t(lang, "reverted_records"),
        done.restored,
        t(lang, "already_original"),
        done.already_original,
        t(lang, "removed_created"),
        done.keys_removed
    ));
    if done.prefs_restored > 0 {
        lines.push(format!(
            "{} {}",
            t(lang, "prefs_put_back"),
            done.prefs_restored
        ));
    }
    for c in done.changed_since.iter().chain(&done.changed_files) {
        lines.push(format!("{} {c}", t(lang, "changed_left")));
    }
    for w in &done.pref_warnings {
        lines.push(w.clone());
    }
    for c in &done.still_present {
        lines.push(format!("{} {c}", t(lang, "still_present")));
    }
    Ok(())
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

/// The title bar: the name, the version and what the window is for, in the window's language.
pub fn window_title(lang: Lang) -> String {
    let what = match lang {
        Lang::Cs => "nastavení prohlížečů",
        Lang::En => "browser settings",
    };
    format!("Browser Forge {} – {what}", env!("CARGO_PKG_VERSION"))
}
