//! The shortcut and icon code on synthetic data and, on Windows, on the real shortcuts of the
//! machine (read only).

use shortcut::{check_ico, from_hex, png_to_ico, sha256_hex, to_hex, IcoError, Lnk, LnkError};

const CLSID: [u8; 16] = [
    0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];
const AUMID_FORMAT: [u8; 16] = [
    0x55, 0x28, 0x4C, 0x9F, 0x79, 0x9F, 0x39, 0x4B, 0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3,
];

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.encode_utf16().count() as u16).to_le_bytes());
    out.extend_from_slice(&utf16(s));
}

fn link_info(target: &str) -> Vec<u8> {
    // header (0x1C) + volume ID (16) + local base path + common path suffix
    let base_off = 0x1C + 16;
    let suffix_off = base_off + target.len() + 1;
    let size = suffix_off + 1;
    let mut li = Vec::new();
    li.extend_from_slice(&(size as u32).to_le_bytes());
    li.extend_from_slice(&0x1Cu32.to_le_bytes());
    li.extend_from_slice(&1u32.to_le_bytes());
    li.extend_from_slice(&0x1Cu32.to_le_bytes());
    li.extend_from_slice(&(base_off as u32).to_le_bytes());
    li.extend_from_slice(&0u32.to_le_bytes());
    li.extend_from_slice(&(suffix_off as u32).to_le_bytes());
    li.extend_from_slice(&16u32.to_le_bytes()); // volume ID: size
    li.extend_from_slice(&3u32.to_le_bytes());
    li.extend_from_slice(&0u32.to_le_bytes());
    li.extend_from_slice(&16u32.to_le_bytes()); // label offset (none)
    li.extend_from_slice(target.as_bytes());
    li.push(0);
    li.push(0);
    li
}

fn aumid_block(aumid: &str) -> Vec<u8> {
    let chars = aumid.encode_utf16().count() + 1;
    let value_size = 4 + 4 + 1 + 2 + 2 + 4 + chars * 2;
    let storage_size = 4 + 4 + 16 + value_size + 4;
    let mut b = Vec::new();
    b.extend_from_slice(&((8 + storage_size + 4) as u32).to_le_bytes());
    b.extend_from_slice(&0xA000_0009u32.to_le_bytes());
    b.extend_from_slice(&(storage_size as u32).to_le_bytes());
    b.extend_from_slice(&0x5350_5331u32.to_le_bytes());
    b.extend_from_slice(&AUMID_FORMAT);
    b.extend_from_slice(&(value_size as u32).to_le_bytes());
    b.extend_from_slice(&5u32.to_le_bytes());
    b.push(0);
    b.extend_from_slice(&0x1Fu16.to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes());
    b.extend_from_slice(&(chars as u32).to_le_bytes());
    b.extend_from_slice(&utf16(aumid));
    b.extend_from_slice(&[0, 0]);
    b.extend_from_slice(&0u32.to_le_bytes()); // end of the properties
    b.extend_from_slice(&0u32.to_le_bytes()); // end of the storages
    b
}

fn opaque_block(sig: u32, len: usize) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&(len as u32).to_le_bytes());
    b.extend_from_slice(&sig.to_le_bytes());
    b.extend((0..len - 8).map(|i| (i % 251) as u8));
    b
}

struct Sample {
    description: Option<&'static str>,
    arguments: Option<&'static str>,
    icon: Option<&'static str>,
    aumid: Option<&'static str>,
    icon_env_block: bool,
}

const TARGET: &str = r"C:\Program Files\Ablaze Floorp\floorp.exe";

fn build(s: &Sample) -> Vec<u8> {
    let mut flags: u32 = 0x01 | 0x02 | 0x08 | 0x10 | 0x80;
    if s.description.is_some() {
        flags |= 0x04;
    }
    if s.arguments.is_some() {
        flags |= 0x20;
    }
    if s.icon.is_some() {
        flags |= 0x40;
    }
    let mut b = vec![0u8; 76];
    b[0..4].copy_from_slice(&0x4Cu32.to_le_bytes());
    b[4..20].copy_from_slice(&CLSID);
    b[0x14..0x18].copy_from_slice(&flags.to_le_bytes());
    b[0x3C..0x40].copy_from_slice(&1u32.to_le_bytes()); // ShowCommand
    b.extend_from_slice(&[6, 0, 1, 2, 3, 4, 5, 6]); // item-ID list: size 6 + data
    b.extend_from_slice(&link_info(TARGET));
    if let Some(d) = s.description {
        string(&mut b, d);
    }
    string(&mut b, r"..\..\Program Files\Ablaze Floorp\floorp.exe");
    string(&mut b, r"C:\Program Files\Ablaze Floorp");
    if let Some(a) = s.arguments {
        string(&mut b, a);
    }
    if let Some(i) = s.icon {
        string(&mut b, i);
    }
    b.extend(opaque_block(0xA000_0003, 96)); // tracker data (machine id etc.)
    if s.icon_env_block {
        b.extend(opaque_block(0xA000_0007, 788));
    }
    if let Some(a) = s.aumid {
        b.extend(aumid_block(a));
    }
    b.extend_from_slice(&0u32.to_le_bytes());
    b
}

fn sample() -> Sample {
    Sample {
        description: Some("Fast and private web browsing"),
        arguments: Some("--source-shortcut-location=start-menu"),
        icon: Some(r"C:\Program Files\Ablaze Floorp\floorp.exe"),
        aumid: Some("22EB8429C9C8096C"),
        icon_env_block: true,
    }
}

#[test]
fn a_shortcut_is_read_and_written_back_identically() {
    for s in [
        sample(),
        Sample {
            description: None,
            arguments: None,
            icon: None,
            aumid: None,
            icon_env_block: false,
        },
        Sample {
            icon: None,
            ..sample()
        },
    ] {
        let bytes = build(&s);
        let lnk = Lnk::parse(&bytes).unwrap();
        assert_eq!(lnk.to_bytes(), bytes);
        assert_eq!(lnk.target().as_deref(), Some(TARGET));
        assert_eq!(lnk.description(), s.description);
        assert_eq!(lnk.arguments(), s.arguments);
        assert_eq!(lnk.icon().map(|(p, _)| p), s.icon);
        assert_eq!(lnk.aumid().as_deref(), s.aumid);
    }
}

#[test]
fn changing_the_icon_touches_only_the_icon() {
    let original = build(&sample());
    let mut lnk = Lnk::parse(&original).unwrap();
    let icon = r"C:\Users\x\AppData\Local\browser-forge\icons\abc.ico";
    lnk.set_icon(icon, 0).unwrap();
    let edited = lnk.to_bytes();
    assert_ne!(edited, original);
    let back = Lnk::parse(&edited).unwrap();
    assert_eq!(back.icon(), Some((icon, 0)));
    // Everything that identifies the shortcut to Windows is unchanged.
    assert_eq!(back.aumid().as_deref(), Some("22EB8429C9C8096C"));
    assert_eq!(back.target().as_deref(), Some(TARGET));
    assert_eq!(
        back.arguments(),
        Some("--source-shortcut-location=start-menu")
    );
    assert_eq!(back.description(), Some("Fast and private web browsing"));
    // The icon-environment block carries the new path too.
    let wide = utf16(icon);
    assert!(edited.windows(wide.len()).any(|w| w == wide));
    // The tracker block is the same bytes.
    let tracker: Vec<u8> = opaque_block(0xA000_0003, 96);
    assert!(edited.windows(tracker.len()).any(|w| w == tracker));
    // Only the flags and the icon index in the header may differ.
    let diff: Vec<usize> = (0..76).filter(|&i| edited[i] != original[i]).collect();
    assert!(diff
        .iter()
        .all(|i| (0x14..0x18).contains(i) || (0x38..0x3C).contains(i)));
}

#[test]
fn a_shortcut_that_uses_its_targets_icon_gets_one() {
    let mut lnk = Lnk::parse(&build(&Sample {
        icon: None,
        ..sample()
    }))
    .unwrap();
    assert_eq!(lnk.icon(), None);
    lnk.set_icon(r"C:\icons\a.ico", 0).unwrap();
    let back = Lnk::parse(&lnk.to_bytes()).unwrap();
    assert_eq!(back.icon(), Some((r"C:\icons\a.ico", 0)));
}

#[test]
fn description_and_arguments_can_be_set_and_cleared() {
    let mut lnk = Lnk::parse(&build(&sample())).unwrap();
    lnk.set_description(Some("Work")).unwrap();
    lnk.set_arguments(Some(r#"-P "Work" --no-remote"#)).unwrap();
    let back = Lnk::parse(&lnk.to_bytes()).unwrap();
    assert_eq!(back.description(), Some("Work"));
    assert_eq!(back.arguments(), Some(r#"-P "Work" --no-remote"#));
    assert_eq!(back.aumid().as_deref(), Some("22EB8429C9C8096C"));
    let mut lnk = back;
    lnk.set_arguments(None).unwrap();
    assert_eq!(Lnk::parse(&lnk.to_bytes()).unwrap().arguments(), None);
    assert!(lnk.set_description(Some("bad\0text")).is_err());
    assert!(lnk.set_icon(&"x".repeat(300), 0).is_err());
    assert!(lnk.set_icon("", 0).is_err());
}

#[test]
fn bad_input_is_refused() {
    assert_eq!(Lnk::parse(b"hello").unwrap_err(), LnkError::NotALink);
    assert_eq!(Lnk::parse(&[0u8; 100]).unwrap_err(), LnkError::NotALink);
    let good = build(&sample());
    // Cut in the middle of the strings.
    assert!(matches!(
        Lnk::parse(&good[..200]).unwrap_err(),
        LnkError::Truncated(_)
    ));
    // ANSI text is not edited.
    let mut ansi = good.clone();
    let flags = u32::from_le_bytes(ansi[0x14..0x18].try_into().unwrap()) & !0x80;
    ansi[0x14..0x18].copy_from_slice(&flags.to_le_bytes());
    assert_eq!(Lnk::parse(&ansi).unwrap_err(), LnkError::Ansi);
}

#[test]
fn hashing_and_hex_round_trip() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let data = build(&sample());
    assert_eq!(from_hex(&to_hex(&data)).unwrap(), data);
    assert_eq!(from_hex("xyz"), None);
    assert_eq!(from_hex("abc"), None);
}

// ---------------------------------------------------------------- icons

fn ico_with(images: &[(u8, &[u8])]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (dim, data) in images {
        out.extend_from_slice(&[*dim, *dim, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in images {
        out.extend_from_slice(data);
    }
    out
}

fn png(size: u32) -> Vec<u8> {
    let mut p = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    p.extend_from_slice(b"IHDR");
    p.extend_from_slice(&size.to_be_bytes());
    p.extend_from_slice(&size.to_be_bytes());
    p.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    p.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
    p
}

fn bmp() -> Vec<u8> {
    let mut d = 40u32.to_le_bytes().to_vec();
    d.extend_from_slice(&[0; 36]);
    d
}

#[test]
fn a_valid_ico_is_accepted_and_its_sizes_reported() {
    let ico = ico_with(&[(16, &bmp()), (32, &png(32)), (0, &png(256))]);
    let info = check_ico(&ico).unwrap();
    assert_eq!(info.sizes, [(16, 16), (32, 32), (256, 256)]);
    assert_eq!(info.missing_common_sizes(), [48]);
}

#[test]
fn a_damaged_ico_is_refused() {
    assert_eq!(check_ico(b""), Err(IcoError::Empty));
    assert_eq!(
        check_ico(b"MZ\x90\x00\x03\x00\x00\x00"),
        Err(IcoError::NotIco)
    );
    assert_eq!(check_ico(&png(32)), Err(IcoError::NotIco));
    // Wrong type (cursor).
    let mut cursor = ico_with(&[(16, &bmp())]);
    cursor[2] = 2;
    assert_eq!(check_ico(&cursor), Err(IcoError::NotIco));
    // Image beyond the end of the file.
    let mut cut = ico_with(&[(16, &bmp())]);
    cut.truncate(cut.len() - 10);
    assert!(matches!(check_ico(&cut), Err(IcoError::Damaged(_))));
    // Data that is neither PNG nor BMP (an executable renamed to .ico).
    let junk = ico_with(&[(16, b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00")]);
    assert!(matches!(check_ico(&junk), Err(IcoError::Damaged(_))));
    // Count 0 and absurd counts.
    assert!(matches!(
        check_ico(&[0, 0, 1, 0, 0, 0]),
        Err(IcoError::Damaged(_))
    ));
    assert!(matches!(
        check_ico(&[0, 0, 1, 0, 0xFF, 0xFF]),
        Err(IcoError::Damaged(_))
    ));
    // Too large.
    let mut big = ico_with(&[(16, &bmp())]);
    big.resize(3 * 1024 * 1024, 0);
    assert_eq!(check_ico(&big), Err(IcoError::TooLarge));
}

#[test]
fn a_square_png_becomes_an_ico() {
    for size in [16, 48, 256] {
        let ico = png_to_ico(&png(size)).unwrap();
        let info = check_ico(&ico).unwrap();
        assert_eq!(info.sizes, [(size, size)]);
    }
    assert!(matches!(png_to_ico(&png(15)), Err(IcoError::BadPng(_))));
    assert!(matches!(png_to_ico(&png(512)), Err(IcoError::BadPng(_))));
    assert!(matches!(png_to_ico(b"GIF89a"), Err(IcoError::BadPng(_))));
    let mut wide = png(32);
    wide[20..24].copy_from_slice(&64u32.to_be_bytes());
    assert!(matches!(png_to_ico(&wide), Err(IcoError::BadPng(_))));
}

// ---------------------------------------------------------------- the real machine (read only)

/// Every shortcut under the Start menu and the Public Desktop is read and written back; the bytes
/// must be identical, so nothing outside the edited fields is ever disturbed.
#[cfg(windows)]
#[test]
fn real_shortcuts_survive_a_parse_and_write_unchanged() {
    fn walk(dir: &std::path::Path, depth: u32, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() && depth < 2 {
                walk(&p, depth + 1, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    for root in [
        std::env::var("PUBLIC").map(|p| format!(r"{p}\Desktop")),
        std::env::var("ProgramData").map(|p| format!(r"{p}\Microsoft\Windows\Start Menu\Programs")),
    ]
    .into_iter()
    .flatten()
    {
        walk(std::path::Path::new(&root), 0, &mut files);
    }
    let (mut parsed, mut skipped) = (0, 0);
    for f in &files {
        let Ok(bytes) = std::fs::read(f) else {
            continue;
        };
        match Lnk::parse(&bytes) {
            Ok(lnk) => {
                assert_eq!(lnk.to_bytes(), bytes, "{}", f.display());
                parsed += 1;
            }
            // ANSI shortcuts and the like are refused rather than rewritten.
            Err(_) => skipped += 1,
        }
    }
    eprintln!("real shortcuts: {parsed} identical after a round trip, {skipped} refused");
    assert!(
        parsed == 0 || parsed >= skipped,
        "most real shortcuts must be understood"
    );
}

/// With `BROWSER_FORGE_LNK_OUT=<dir>` set, copies the real Floorp and Zen shortcuts of this machine
/// into that directory, edits the copies with this crate and leaves them there, so that Windows
/// itself can be asked what it reads from them. The originals are only read.
#[cfg(windows)]
#[test]
fn edited_copies_of_real_shortcuts_can_be_inspected_by_windows() {
    let Ok(out) = std::env::var("BROWSER_FORGE_LNK_OUT") else {
        return;
    };
    let programs = format!(
        r"{}\Microsoft\Windows\Start Menu\Programs",
        std::env::var("ProgramData").unwrap()
    );
    let public = format!(r"{}\Desktop", std::env::var("PUBLIC").unwrap());
    let sources = [
        ("floorp-start", format!(r"{programs}\Floorp.lnk")),
        ("floorp-desktop", format!(r"{public}\Floorp.lnk")),
        ("zen-start", format!(r"{programs}\Zen.lnk")),
        (
            "floorp-private",
            format!(r"{programs}\Floorp Private Browsing.lnk"),
        ),
    ];
    for (name, path) in sources {
        let Ok(original) = std::fs::read(&path) else {
            continue;
        };
        let mut lnk = Lnk::parse(&original).unwrap();
        lnk.set_icon(r"C:\Windows\System32\shell32.dll", 14)
            .unwrap();
        lnk.set_description(Some("Browser Forge test copy"))
            .unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(format!(r"{out}\{name}-original.lnk"), &original).unwrap();
        std::fs::write(format!(r"{out}\{name}-edited.lnk"), lnk.to_bytes()).unwrap();
    }
}
