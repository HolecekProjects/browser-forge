//! `.reg` backup of the keys an apply is about to change.
//!
//! The backup is a safety net for a human (`regedit` import). `revert` never reads it: it restores
//! the values recorded in `state.json`.

use super::traits::{KeyContents, RawValue};
use crate::registry::reg_escape;

/// `keys` are `(key below HKLM, current contents or None if the key does not exist yet)`.
pub fn render_backup(now: &str, browser: &str, keys: &[(String, Option<KeyContents>)]) -> String {
    let mut out = String::from("Windows Registry Editor Version 5.00\r\n");
    out.push_str("\r\n; Browser Forge backup of the keys it is about to change\r\n");
    out.push_str(&format!("; taken {now} for {browser}\r\n"));
    out.push_str(
        "; revert restores values from state.json, not from this file; import it by hand only\r\n",
    );
    for (key, contents) in keys {
        let Some(contents) = contents else {
            out.push_str(&format!(
                "\r\n; key did not exist: HKEY_LOCAL_MACHINE\\{key}\r\n"
            ));
            continue;
        };
        out.push_str(&format!("\r\n[HKEY_LOCAL_MACHINE\\{key}]\r\n"));
        for (name, value) in &contents.values {
            let escaped = reg_escape(name);
            match value {
                RawValue::Dword(n) => out.push_str(&format!("\"{escaped}\"=dword:{n:08x}\r\n")),
                RawValue::Str(s) => {
                    out.push_str(&format!("\"{escaped}\"=\"{}\"\r\n", reg_escape(s)))
                }
                RawValue::Other(kind) => out.push_str(&format!(
                    "; skipped \"{escaped}\" ({kind}): type not exported\r\n"
                )),
            }
        }
    }
    out
}
