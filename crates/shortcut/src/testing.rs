//! Synthetic shortcuts and icons for tests (of this and of the other crates). The bytes follow
//! the real layout (item-ID list, link info, strings, tracker, icon-environment and property
//! store blocks) but hold nothing of any real machine.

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
    let base_off = 0x1C + 16;
    let suffix_off = base_off + target.len() + 1;
    let mut li = Vec::new();
    li.extend_from_slice(&((suffix_off + 1) as u32).to_le_bytes());
    li.extend_from_slice(&0x1Cu32.to_le_bytes());
    li.extend_from_slice(&1u32.to_le_bytes());
    li.extend_from_slice(&0x1Cu32.to_le_bytes());
    li.extend_from_slice(&(base_off as u32).to_le_bytes());
    li.extend_from_slice(&0u32.to_le_bytes());
    li.extend_from_slice(&(suffix_off as u32).to_le_bytes());
    li.extend_from_slice(&16u32.to_le_bytes());
    li.extend_from_slice(&3u32.to_le_bytes());
    li.extend_from_slice(&0u32.to_le_bytes());
    li.extend_from_slice(&16u32.to_le_bytes());
    li.extend_from_slice(target.as_bytes());
    li.extend_from_slice(&[0, 0]);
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
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b
}

fn opaque_block(sig: u32, len: usize) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&(len as u32).to_le_bytes());
    b.extend_from_slice(&sig.to_le_bytes());
    b.extend((0..len - 8).map(|i| (i % 251) as u8));
    b
}

/// A synthetic Unicode shortcut.
#[derive(Clone, Debug, Default)]
pub struct SampleLnk {
    pub target: String,
    pub description: Option<String>,
    pub arguments: Option<String>,
    pub icon: Option<String>,
    pub aumid: Option<String>,
}

impl SampleLnk {
    pub fn new(target: &str) -> Self {
        SampleLnk {
            target: target.to_owned(),
            ..SampleLnk::default()
        }
    }

    pub fn description(mut self, text: &str) -> Self {
        self.description = Some(text.to_owned());
        self
    }

    pub fn arguments(mut self, text: &str) -> Self {
        self.arguments = Some(text.to_owned());
        self
    }

    pub fn icon(mut self, path: &str) -> Self {
        self.icon = Some(path.to_owned());
        self
    }

    pub fn aumid(mut self, id: &str) -> Self {
        self.aumid = Some(id.to_owned());
        self
    }

    pub fn build(&self) -> Vec<u8> {
        let mut flags: u32 = 0x01 | 0x02 | 0x08 | 0x10 | 0x80;
        for (present, bit) in [
            (self.description.is_some(), 0x04),
            (self.arguments.is_some(), 0x20),
            (self.icon.is_some(), 0x40),
        ] {
            if present {
                flags |= bit;
            }
        }
        let mut b = vec![0u8; 76];
        b[0..4].copy_from_slice(&0x4Cu32.to_le_bytes());
        b[4..20].copy_from_slice(&CLSID);
        b[0x14..0x18].copy_from_slice(&flags.to_le_bytes());
        b[0x3C..0x40].copy_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&[6, 0, 1, 2, 3, 4, 5, 6]);
        b.extend_from_slice(&link_info(&self.target));
        if let Some(d) = &self.description {
            string(&mut b, d);
        }
        string(&mut b, r"..\..\relative\program.exe");
        let dir = self
            .target
            .rsplit_once('\\')
            .map_or("", |(dir, _)| dir)
            .to_owned();
        string(&mut b, &dir);
        if let Some(a) = &self.arguments {
            string(&mut b, a);
        }
        if let Some(i) = &self.icon {
            string(&mut b, i);
        }
        b.extend(opaque_block(0xA000_0003, 96));
        if self.icon.is_some() {
            b.extend(opaque_block(0xA000_0007, 788));
        }
        if let Some(a) = &self.aumid {
            b.extend(aumid_block(a));
        }
        b.extend_from_slice(&0u32.to_le_bytes());
        b
    }
}

/// A valid square PNG header (no real pixels): enough for the structure checks.
pub fn sample_png(size: u32) -> Vec<u8> {
    let mut p = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    p.extend_from_slice(b"IHDR");
    p.extend_from_slice(&size.to_be_bytes());
    p.extend_from_slice(&size.to_be_bytes());
    p.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    p.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
    p
}

/// An `.ico` with a 16, 32, 48 and 256 pixel image (BMP-style data of the right header).
pub fn sample_ico() -> Vec<u8> {
    let mut bmp = 40u32.to_le_bytes().to_vec();
    bmp.extend_from_slice(&[0; 36]);
    let dims = [16u8, 32, 48, 0];
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&(dims.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * dims.len();
    for dim in dims {
        out.extend_from_slice(&[dim, dim, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(bmp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += bmp.len();
    }
    for _ in dims {
        out.extend_from_slice(&bmp);
    }
    out
}
