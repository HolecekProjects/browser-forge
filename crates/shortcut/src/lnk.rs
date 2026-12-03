//! The Windows Shell Link (`.lnk`) format, MS-SHLLINK.
//!
//! Layout: a 76-byte header, an optional item-ID list, an optional link info, up to five
//! length-prefixed strings (description, relative path, working directory, arguments, icon
//! location), then extra data blocks and a four-byte terminator. Only the description, the
//! arguments and the icon location (plus the icon index in the header and the copy of the icon
//! path in the icon-environment block) are ever changed; every other byte is carried over.

use std::fmt;

const HEADER_LEN: usize = 76;
const HEADER_SIZE_VALUE: u32 = 0x4C;
/// CLSID {00021401-0000-0000-C000-000000000046} in file order.
const LINK_CLSID: [u8; 16] = [
    0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];
const FLAGS_AT: usize = 0x14;
const ICON_INDEX_AT: usize = 0x38;

const HAS_ID_LIST: u32 = 0x01;
const HAS_LINK_INFO: u32 = 0x02;
const HAS_NAME: u32 = 0x04;
const HAS_RELATIVE_PATH: u32 = 0x08;
const HAS_WORKING_DIR: u32 = 0x10;
const HAS_ARGUMENTS: u32 = 0x20;
const HAS_ICON_LOCATION: u32 = 0x40;
const IS_UNICODE: u32 = 0x80;
const STRING_FLAGS: u32 =
    HAS_NAME | HAS_RELATIVE_PATH | HAS_WORKING_DIR | HAS_ARGUMENTS | HAS_ICON_LOCATION;

const SIG_ICON_ENVIRONMENT: u32 = 0xA000_0007;
const SIG_PROPERTY_STORE: u32 = 0xA000_0009;
/// `System.AppUserModel.ID`: {9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, property 5.
const AUMID_FORMAT: [u8; 16] = [
    0x55, 0x28, 0x4C, 0x9F, 0x79, 0x9F, 0x39, 0x4B, 0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3,
];
const AUMID_ID: u32 = 5;
const VT_LPWSTR: u16 = 0x1F;
const MAX_PATH: usize = 260;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LnkError {
    #[error("not a Windows shortcut (.lnk)")]
    NotALink,
    #[error("the shortcut is cut short ({0})")]
    Truncated(&'static str),
    #[error(
        "the shortcut stores its text in the ANSI code page; only Unicode shortcuts are edited"
    )]
    Ansi,
    #[error("the shortcut holds text that is not valid UTF-16")]
    BadText,
    #[error("{0}")]
    Invalid(String),
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// A parsed shortcut. Cloning and writing it back without changes gives the original bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Lnk {
    header: Vec<u8>,
    /// The item-ID list as stored (with its two-byte size), or empty.
    id_list: Vec<u8>,
    /// The link info as stored (with its size), or empty.
    link_info: Vec<u8>,
    description: Option<String>,
    relative_path: Option<String>,
    working_dir: Option<String>,
    arguments: Option<String>,
    icon_location: Option<String>,
    /// Extra data blocks as stored (size, signature, data).
    blocks: Vec<Vec<u8>>,
    /// The terminator and anything after it.
    tail: Vec<u8>,
}

impl fmt::Debug for Lnk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lnk")
            .field("target", &self.target())
            .field("description", &self.description)
            .field("arguments", &self.arguments)
            .field("icon", &self.icon())
            .field("aumid", &self.aumid())
            .finish()
    }
}

fn read_string(b: &[u8], pos: &mut usize) -> Result<String, LnkError> {
    let count = u16_at(b, *pos).ok_or(LnkError::Truncated("string length"))? as usize;
    let start = *pos + 2;
    let raw = b
        .get(start..start + count * 2)
        .ok_or(LnkError::Truncated("string"))?;
    *pos = start + count * 2;
    let units: Vec<u16> = raw
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&units).map_err(|_| LnkError::BadText)
}

fn write_string(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend_from_slice(&(units.len() as u16).to_le_bytes());
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

impl Lnk {
    pub fn parse(b: &[u8]) -> Result<Lnk, LnkError> {
        if b.len() < HEADER_LEN || u32_at(b, 0) != Some(HEADER_SIZE_VALUE) || b[4..20] != LINK_CLSID
        {
            return Err(LnkError::NotALink);
        }
        let flags = u32_at(b, FLAGS_AT).ok_or(LnkError::NotALink)?;
        if flags & STRING_FLAGS != 0 && flags & IS_UNICODE == 0 {
            return Err(LnkError::Ansi);
        }
        let header = b[..HEADER_LEN].to_vec();
        let mut pos = HEADER_LEN;
        let mut id_list = Vec::new();
        if flags & HAS_ID_LIST != 0 {
            let size = u16_at(b, pos).ok_or(LnkError::Truncated("item-ID list"))? as usize;
            id_list = b
                .get(pos..pos + 2 + size)
                .ok_or(LnkError::Truncated("item-ID list"))?
                .to_vec();
            pos += 2 + size;
        }
        let mut link_info = Vec::new();
        if flags & HAS_LINK_INFO != 0 {
            let size = u32_at(b, pos).ok_or(LnkError::Truncated("link info"))? as usize;
            link_info = b
                .get(pos..pos + size)
                .ok_or(LnkError::Truncated("link info"))?
                .to_vec();
            pos += size;
        }
        let mut strings: [Option<String>; 5] = Default::default();
        for (slot, bit) in strings.iter_mut().zip([
            HAS_NAME,
            HAS_RELATIVE_PATH,
            HAS_WORKING_DIR,
            HAS_ARGUMENTS,
            HAS_ICON_LOCATION,
        ]) {
            if flags & bit != 0 {
                *slot = Some(read_string(b, &mut pos)?);
            }
        }
        let mut blocks = Vec::new();
        let tail;
        loop {
            match u32_at(b, pos) {
                Some(size) if size >= 8 => {
                    let block = b
                        .get(pos..pos + size as usize)
                        .ok_or(LnkError::Truncated("extra data block"))?;
                    blocks.push(block.to_vec());
                    pos += size as usize;
                }
                _ => {
                    tail = b[pos.min(b.len())..].to_vec();
                    break;
                }
            }
        }
        let [description, relative_path, working_dir, arguments, icon_location] = strings;
        Ok(Lnk {
            header,
            id_list,
            link_info,
            description,
            relative_path,
            working_dir,
            arguments,
            icon_location,
            blocks,
            tail,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut flags = u32_at(&self.header, FLAGS_AT).unwrap_or(0) & !STRING_FLAGS;
        let strings = [
            (&self.description, HAS_NAME),
            (&self.relative_path, HAS_RELATIVE_PATH),
            (&self.working_dir, HAS_WORKING_DIR),
            (&self.arguments, HAS_ARGUMENTS),
            (&self.icon_location, HAS_ICON_LOCATION),
        ];
        for (s, bit) in &strings {
            if s.is_some() {
                flags |= bit;
            }
        }
        if strings.iter().any(|(s, _)| s.is_some()) {
            flags |= IS_UNICODE;
        }
        let mut out = self.header.clone();
        out[FLAGS_AT..FLAGS_AT + 4].copy_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&self.id_list);
        out.extend_from_slice(&self.link_info);
        for (s, _) in &strings {
            if let Some(s) = s {
                write_string(&mut out, s);
            }
        }
        for block in &self.blocks {
            out.extend_from_slice(block);
        }
        out.extend_from_slice(&self.tail);
        out
    }

    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    pub fn arguments(&self) -> Option<&str> {
        self.arguments.as_deref()
    }

    /// The icon location string and index; `None` if the shortcut uses its target's own icon.
    pub fn icon(&self) -> Option<(&str, i32)> {
        let path = self.icon_location.as_deref()?;
        let index = u32_at(&self.header, ICON_INDEX_AT).unwrap_or(0) as i32;
        Some((path, index))
    }

    /// The full path of the target, from the link info (`LocalBasePath` + `CommonPathSuffix`).
    pub fn target(&self) -> Option<String> {
        let li = &self.link_info;
        if li.len() < 28 {
            return None;
        }
        let header_size = u32_at(li, 4)? as usize;
        let flags = u32_at(li, 8)?;
        if flags & 1 == 0 {
            return None;
        }
        let ansi = |off: usize| -> Option<String> {
            let rest = li.get(off..)?;
            let end = rest.iter().position(|&c| c == 0)?;
            Some(rest[..end].iter().map(|&c| c as char).collect())
        };
        let wide = |off: usize| -> Option<String> {
            let rest = li.get(off..)?;
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .collect();
            String::from_utf16(&units).ok()
        };
        let (base_off, suffix_off) = (u32_at(li, 16)? as usize, u32_at(li, 24)? as usize);
        if header_size >= 0x24 {
            let (bu, su) = (u32_at(li, 28)? as usize, u32_at(li, 32)? as usize);
            if bu != 0 {
                let base = wide(bu)?;
                let suffix = if su != 0 { wide(su)? } else { String::new() };
                return Some(format!("{base}{suffix}"));
            }
        }
        let base = ansi(base_off)?;
        let suffix = if suffix_off != 0 {
            ansi(suffix_off)?
        } else {
            String::new()
        };
        Some(format!("{base}{suffix}"))
    }

    /// The AppUserModelID in the property store, if there is one. It is only ever read.
    pub fn aumid(&self) -> Option<String> {
        for block in &self.blocks {
            if u32_at(block, 4) != Some(SIG_PROPERTY_STORE) {
                continue;
            }
            let mut pos = 8;
            while let Some(storage) = u32_at(block, pos) {
                if storage == 0 {
                    break;
                }
                if block.get(pos + 8..pos + 24) == Some(&AUMID_FORMAT[..]) {
                    let mut p = pos + 24;
                    while let Some(value_size) = u32_at(block, p) {
                        if value_size == 0 {
                            break;
                        }
                        if u32_at(block, p + 4) == Some(AUMID_ID)
                            && u16_at(block, p + 9) == Some(VT_LPWSTR)
                        {
                            let chars = u32_at(block, p + 13)? as usize;
                            let raw = block.get(p + 17..p + 17 + chars * 2)?;
                            let units: Vec<u16> = raw
                                .chunks_exact(2)
                                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                                .take_while(|&u| u != 0)
                                .collect();
                            return String::from_utf16(&units).ok();
                        }
                        p += value_size as usize;
                    }
                }
                pos += storage as usize;
            }
        }
        None
    }

    pub fn set_description(&mut self, text: Option<&str>) -> Result<(), LnkError> {
        self.description = check_text(text)?;
        Ok(())
    }

    pub fn set_arguments(&mut self, text: Option<&str>) -> Result<(), LnkError> {
        self.arguments = check_text(text)?;
        Ok(())
    }

    /// Sets the icon location and index, and the copy of the path in the icon-environment block
    /// (which Windows keeps next to it) if the shortcut has one.
    pub fn set_icon(&mut self, path: &str, index: i32) -> Result<(), LnkError> {
        if path.is_empty() || path.contains('\0') || path.encode_utf16().count() >= MAX_PATH {
            return Err(LnkError::Invalid(format!(
                "the icon path must be 1 to {} characters",
                MAX_PATH - 1
            )));
        }
        self.icon_location = Some(path.to_owned());
        self.header[ICON_INDEX_AT..ICON_INDEX_AT + 4]
            .copy_from_slice(&(index as u32).to_le_bytes());
        for block in &mut self.blocks {
            if u32_at(block, 4) == Some(SIG_ICON_ENVIRONMENT) && block.len() == 8 + 260 + 520 {
                let (ansi, wide) = block[8..].split_at_mut(260);
                ansi.fill(0);
                for (slot, ch) in ansi.iter_mut().zip(path.chars()) {
                    *slot = if ch.is_ascii() { ch as u8 } else { b'?' };
                }
                wide.fill(0);
                for (chunk, unit) in wide.chunks_exact_mut(2).zip(path.encode_utf16()) {
                    chunk.copy_from_slice(&unit.to_le_bytes());
                }
            }
        }
        Ok(())
    }
}

fn check_text(text: Option<&str>) -> Result<Option<String>, LnkError> {
    match text {
        None => Ok(None),
        Some(t) if t.contains('\0') || t.encode_utf16().count() > 1023 => Err(LnkError::Invalid(
            "the text must be at most 1023 characters without NUL".into(),
        )),
        Some(t) => Ok(Some(t.to_owned())),
    }
}
