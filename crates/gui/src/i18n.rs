//! Czech and English texts of the window. One function, no files: a missing translation shows the
//! English text.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Cs,
    En,
}

/// The text for `key` in `lang`.
pub fn t(lang: Lang, key: &'static str) -> &'static str {
    if lang == Lang::En {
        return en(key);
    }
    match key {
        "browsers" => "Prohlížeče",
        "features" => "Funkce",
        "running" => "běží",
        "closed" => "zavřený",
        "applied" => "aplikováno",
        "ext_policy_warning" => {
            "Rozšíření nainstalované politikou nejde odinstalovat, dokud se funkce nevrátí."
        }
        "verified" => "ověřeno",
        "experimental" => "experimentální",
        "loading" => "Načítám…",
        "pick_browser" => "Vyberte prohlížeč vlevo.",
        "risk" => "riziko",
        "refresh" => "Obnovit",
        "not_elevated" => "Bez práv správce: jen čtení, nic se nezapíše.",
        "relaunch" => "Restartovat jako správce",
        "no_browsers" => "Nenašel jsem žádný podporovaný prohlížeč.",
        "title" => "Browser Forge – nastavení prohlížečů",
        "light" => "Světlý motiv",
        "dark" => "Tmavý motiv",
        "preview" => "Náhled plánu",
        "preview_title" => "Plán: co by se zapsalo",
        "will_write" => "Zapíše se:",
        "unchanged_kept" => "Beze změny nebo ponecháno",
        "nothing_to_write" => "Nic k zápisu: vše už je nastavené.",
        "needs_admin" => "Zápis vyžaduje práva správce.",
        "place" => "Kde",
        "setting" => "Nastavení",
        "old" => "Teď",
        "new" => "Nově",
        "warning" => "Pozor",
        "tab_features" => "Funkce",
        "tab_revert" => "Vrácení",
        "tab_history" => "Historie",
        "tab_check" => "Kontrola",
        "apply" => "Zapsat…",
        "apply_title" => "Zapsat nastavení?",
        "apply_summary" => "Hodnoty k zápisu (politiky a předvolby):",
        "written_values" => "zapsané hodnoty:",
        "written_shortcuts" => "změnění zástupci:",
        "policies" => "politiky",
        "prefs" => "předvolby",
        "backup" => "Záloha:",
        "undo_cli" => "Vrátit z příkazové řádky:",
        "reverted_records" => "Vrácené záznamy:",
        "already_original" => "už původní:",
        "removed_created" => "odstraněné klíče nebo soubory vytvořené Browser Forge:",
        "prefs_put_back" => "Předvolby vrácené v prefs.js:",
        "changed_left" => "Změněno po zápisu, ponecháno:",
        "still_present" => "Pořád obsahuje hodnotu Browser Forge, zůstává zapsané:",
        "backup_note" => "Před zápisem se uloží záloha; vše jde vrátit.",
        "daily_title" => "Denní prohlížeč",
        "daily_text" => {
            "Tento prohlížeč používáte každý den. Zápis změní jeho nastavení pro všechny profily."
        }
        "daily_ok" => "Rozumím, chci zapsat i do denního prohlížeče",
        "confirm" => "Zapsat",
        "cancel" => "Zrušit",
        "working" => "Pracuji…",
        "result_title" => "Výsledek",
        "revert_note" => "Co Browser Forge zapsal, po funkcích. Vrácení obnoví zálohovanou hodnotu.",
        "nothing_applied_hint" => "Až něco zapíšete na kartě Funkce, objeví se to tady.",
        "danger_zone" => "Vrátit úplně vše",
        "revert_all_note" => {
            "Vrátí všechny zápisy ve všech prohlížečích. Potvrzuje se napsáním slova."
        }
        "history_note" => "Každá zapsaná hodnota: kdy, kde, co bylo před a po.",
        "history_empty" => "Historie je prázdná",
        "history_empty_hint" => "Browser Forge zatím nic nezapsal.",
        "status_applied" => "zapsáno",
        "status_reverted" => "vráceno",
        "status_pending" => "nedokončeno",
        "check_idle" => "Kontrola ještě neproběhla",
        "check_idle_hint" => "Porovná zapsané hodnoty s tím, co je teď v prohlížečích. Jen čte.",
        "check_ok" => "v pořádku",
        "check_problems" => "odchylky",
        "admin" => "správce",
        "result_error" => "Zastaveno chybou",
        "result_ok" => "Hotovo",
        "to_write" => "k zápisu",
        "kept_shared" => "zůstane: sdílí ho funkce, která zůstává zapnutá",
        "will_revert" => "Vrátí se (vypnuté aplikované funkce):",
        "will_revert_hint" => "Funkce je zapsaná. Vypnutý přepínač ji při zápisu vrátí.",
        "apply_summary_revert" => "Nejdřív se vrátí:",
        "undo" => "Vrátit tento zápis",
        "close" => "Zavřít",
        "revert_feature" => "Vrátit",
        "revert_browser" => "Vrátit vše pro tento prohlížeč…",
        "revert_all" => "Vrátit úplně vše…",
        "revert_title" => "Vrátit nastavení?",
        "revert_feature_q" => "Vrátí se původní hodnoty této funkce.",
        "revert_everything_q" => {
            "Vrátí se vše, co Browser Forge zapsal, ze všech zápisů. Pro potvrzení napište:"
        }
        "revert_do" => "Vrátit",
        "nothing_applied" => "Browser Forge nemá nic zapsáno.",
        "check_run" => "Zkontrolovat",
        "check_note" => {
            "Porovná, co Browser Forge zapsal, se stavem počítače (třeba po aktualizaci prohlížeče)."
        }
        "time" => "Čas",
        "error" => "Něco se nepovedlo",
        "no_browsers_hint" => "Nainstalujte podporovaný prohlížeč a klikněte na Obnovit.",
        "pick_browser_hint" => "Vlevo vyberte prohlížeč; tady se ukážou jeho funkce.",
        "profile_menu" => "Profil",
        "selected_changes" => "Vybrané změny:",
        "apply_btn" => "Zapsat",
        "preview_btn" => "Náhled",
        "search_hint" => "Hledat funkce…",
        "no_match" => "Nic neodpovídá hledání",
        "risk_safe" => "bezpečné",
        "risk_changes" => "mění chování",
        "risk_breaks" => "může rozbít weby",
        "unavailable" => "nedostupné",
        "preset" => "Preset:",
        "use_preset" => "Použít",
        "clear" => "Zrušit výběr",
        "profile" => "Profil:",
        "save_profile" => "Uložit",
        "load_profile" => "Načíst",
        "profile_ok" => "Hotovo:",
        "status" => "Stav",
        "expected" => "Má být",
        "found" => "Je",
        "before_after" => "Předtím -> potom",
        "close_browser" => {
            "Zavřete prohlížeč a zkuste to znovu: jeho soubory nastavení nejdou měnit, když běží."
        }
        _ => en(key),
    }
}

fn en(key: &'static str) -> &'static str {
    match key {
        "browsers" => "Browsers",
        "features" => "Features",
        "running" => "running",
        "closed" => "closed",
        "applied" => "applied",
        "ext_policy_warning" => {
            "An extension installed by policy cannot be uninstalled until the feature is reverted."
        }
        "verified" => "verified",
        "experimental" => "experimental",
        "loading" => "Loading…",
        "pick_browser" => "Pick a browser on the left.",
        "risk" => "risk",
        "refresh" => "Refresh",
        "not_elevated" => "No administrator rights: read only, nothing will be written.",
        "relaunch" => "Restart as administrator",
        "no_browsers" => "No supported browser was found.",
        "title" => "Browser Forge – browser settings",
        "light" => "Light theme",
        "dark" => "Dark theme",
        "preview" => "Preview plan",
        "preview_title" => "Plan: what would be written",
        "will_write" => "Will be written:",
        "unchanged_kept" => "Unchanged or kept",
        "nothing_to_write" => "Nothing to write: everything is already set.",
        "needs_admin" => "Writing needs administrator rights.",
        "place" => "Where",
        "setting" => "Setting",
        "old" => "Now",
        "new" => "New",
        "warning" => "Warning",
        "tab_features" => "Features",
        "tab_revert" => "Revert",
        "tab_history" => "History",
        "tab_check" => "Check",
        "apply" => "Apply…",
        "apply_title" => "Write these settings?",
        "apply_summary" => "Values to write (policies and prefs):",
        "written_values" => "values written:",
        "written_shortcuts" => "shortcuts changed:",
        "policies" => "policies",
        "prefs" => "prefs",
        "backup" => "Backup:",
        "undo_cli" => "Undo on the command line:",
        "reverted_records" => "Records reverted:",
        "already_original" => "already original:",
        "removed_created" => "keys or files created by Browser Forge removed:",
        "prefs_put_back" => "Prefs put back in prefs.js:",
        "changed_left" => "Changed after the apply, left as it is:",
        "still_present" => "Still holds Browser Forge's value, stays applied:",
        "backup_note" => "A backup is taken before writing; everything can be reverted.",
        "daily_title" => "Daily browser",
        "daily_text" => {
            "You use this browser every day. Writing changes its settings for all profiles."
        }
        "daily_ok" => "I understand, write to my daily browser too",
        "confirm" => "Write",
        "cancel" => "Cancel",
        "working" => "Working…",
        "result_title" => "Result",
        "revert_note" => {
            "What Browser Forge wrote, per feature. Reverting restores the backed-up value."
        }
        "nothing_applied_hint" => "Once you apply something on the Features tab, it shows up here.",
        "danger_zone" => "Revert everything",
        "revert_all_note" => "Reverts every write in every browser. You confirm by typing a word.",
        "history_note" => "Every value written: when, where, what it was before and after.",
        "history_empty" => "The history is empty",
        "history_empty_hint" => "Browser Forge has not written anything yet.",
        "status_applied" => "applied",
        "status_reverted" => "reverted",
        "status_pending" => "unfinished",
        "check_idle" => "No check yet",
        "check_idle_hint" => {
            "Compares the written values with what the browsers have now. Reads only."
        }
        "check_ok" => "ok",
        "check_problems" => "drifts",
        "admin" => "administrator",
        "result_error" => "Stopped by an error",
        "result_ok" => "Done",
        "to_write" => "to write",
        "kept_shared" => "kept: a feature that stays on shares it",
        "will_revert" => "Reverted (applied features switched off):",
        "will_revert_hint" => "This feature is applied. With the switch off, Apply reverts it.",
        "apply_summary_revert" => "Reverted first:",
        "undo" => "Undo this write",
        "close" => "Close",
        "revert_feature" => "Revert",
        "revert_browser" => "Revert everything for this browser…",
        "revert_all" => "Revert everything…",
        "revert_title" => "Revert settings?",
        "revert_feature_q" => "The original values of this feature are restored.",
        "revert_everything_q" => {
            "Everything Browser Forge wrote is restored, from every apply. To confirm, type:"
        }
        "revert_do" => "Revert",
        "nothing_applied" => "Browser Forge has nothing applied.",
        "check_run" => "Check",
        "check_note" => {
            "Compares what Browser Forge wrote with the machine (for example after a browser update)."
        }
        "time" => "Time",
        "error" => "Something went wrong",
        "no_browsers_hint" => "Install a supported browser and click Refresh.",
        "pick_browser_hint" => "Pick a browser on the left; its features show here.",
        "profile_menu" => "Profile",
        "selected_changes" => "Selected changes:",
        "apply_btn" => "Apply",
        "preview_btn" => "Preview",
        "search_hint" => "Search features…",
        "no_match" => "Nothing matches the search",
        "risk_safe" => "safe",
        "risk_changes" => "changes behaviour",
        "risk_breaks" => "may break sites",
        "unavailable" => "not available",
        "preset" => "Preset:",
        "use_preset" => "Use",
        "clear" => "Clear selection",
        "profile" => "Profile:",
        "save_profile" => "Save",
        "load_profile" => "Load",
        "profile_ok" => "Done:",
        "status" => "Status",
        "expected" => "Expected",
        "found" => "Found",
        "before_after" => "Before -> after",
        "close_browser" => {
            "Close the browser and try again: its settings files cannot be changed while it runs."
        }
        other => other,
    }
}
