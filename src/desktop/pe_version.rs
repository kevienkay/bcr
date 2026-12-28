//! Read PE version resources without loading the executable or invoking Windows.
use object::{
    read::pe::{ImageNtHeaders, PeFile, ResourceNameOrId},
    LittleEndian as LE,
};
use std::{collections::BTreeMap, fmt::Write};

pub(super) fn append<Pe: ImageNtHeaders>(file: &PeFile<'_, Pe>, text: &mut String) {
    let sections = file.section_table();
    let Ok(Some(dir)) = file
        .data_directories()
        .resource_directory(file.data(), &sections)
    else {
        return;
    };
    let Ok(root) = dir.root() else { return };
    let Some(ids) = root
        .entries
        .iter()
        .find(|entry| {
            matches!(
                entry.name_or_id(),
                ResourceNameOrId::Id(object::pe::RT_VERSION)
            )
        })
        .and_then(|entry| entry.data(dir).ok()?.table())
    else {
        return;
    };

    // Bound work even if directory entries alias the same table or data.
    let mut versions = BTreeMap::new();
    for id in ids.entries.iter().take(64) {
        let Some(languages) = id.data(dir).ok().and_then(|d| d.table()) else {
            continue;
        };
        for lang in languages.entries.iter().take(64) {
            let ResourceNameOrId::Id(language) = lang.name_or_id() else {
                continue;
            };
            let Some(data) = lang.data(dir).ok().and_then(|d| d.data()) else {
                continue;
            };
            let Some(bytes) = sections
                .pe_data_at(file.data(), data.offset_to_data.get(LE))
                .and_then(|b| b.get(..data.size.get(LE) as usize))
            else {
                continue;
            };
            if let Some(fields) = fields(bytes) {
                let ResourceNameOrId::Id(id) = id.name_or_id() else {
                    continue;
                };
                versions.insert((id, language), fields);
            }
            if versions.len() == 64 {
                break;
            }
        }
        if versions.len() == 64 {
            break;
        }
    }
    for ((id, lang), fields) in versions {
        let _ = writeln!(text, "\n[Version {id} / {lang:04X}]");
        for (key, value) in fields {
            let _ = writeln!(text, "{key} = {value}");
        }
    }
}

// VS_VERSIONINFO and its children use byte lengths for blocks and binary
// values, UTF-16 code units for text values, and DWORD-aligned children.
struct Block<'a> {
    size: usize,
    key: String,
    value: &'a [u8],
    children: &'a [u8],
}

fn wide(bytes: &[u8]) -> String {
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .take_while(|&c| c != 0);
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl<'a> Block<'a> {
    fn parse(bytes: &'a [u8]) -> Option<Self> {
        let header = bytes.get(..6)?;
        let size = u16::from_le_bytes([header[0], header[1]]) as usize;
        let block = bytes.get(..size)?;
        let key_data = block.get(6..)?;
        let end = key_data
            .as_chunks::<2>()
            .0
            .iter()
            .position(|&c| c == [0, 0])?
            * 2;
        let start = (8 + end).next_multiple_of(4);
        let unit = if u16::from_le_bytes([header[4], header[5]]) == 1 {
            2
        } else {
            1
        };
        let limit = start + unit * u16::from_le_bytes([header[2], header[3]]) as usize;
        Some(Self {
            size,
            key: wide(&key_data[..end]),
            value: block.get(start..limit)?,
            children: block.get(limit.next_multiple_of(4)..).unwrap_or_default(),
        })
    }
    fn children(&self) -> impl Iterator<Item = Block<'a>> {
        let mut rest = self.children;
        std::iter::from_fn(move || {
            let block = Self::parse(rest)?;
            rest = rest
                .get(block.size.next_multiple_of(4)..)
                .unwrap_or_default();
            Some(block)
        })
    }
}

fn fields(bytes: &[u8]) -> Option<BTreeMap<String, String>> {
    let root = Block::parse(bytes)?;
    if root.key != "VS_VERSION_INFO" {
        return None;
    }
    let mut values = BTreeMap::new();
    if root.value.len() >= 52 && root.value.starts_with(&0xfeef04bdu32.to_le_bytes()) {
        for (key, start) in [("FileVersion", 8), ("ProductVersion", 16)] {
            let parts = [2, 0, 6, 4].map(|delta| {
                let i = start + delta;
                u16::from_le_bytes([root.value[i], root.value[i + 1]]).to_string()
            });
            values.insert(key.into(), parts.join("."));
        }
    }
    for info in root.children().filter(|b| b.key == "StringFileInfo") {
        for table in info.children() {
            if table.key.len() != 8 || !table.key.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            for item in table.children() {
                values.insert(format!("{}.{}", table.key, item.key), wide(item.value));
            }
        }
    }
    (!values.is_empty()).then_some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn block(name: &str, value: &[u8], child: &[u8]) -> Vec<u8> {
        let text = name != "VS_VERSION_INFO";
        let len = value.len() / (1 + usize::from(text));
        let mut b = vec![0, 0, len as u8, 0, u8::from(text), 0];
        b.extend(utf16(name));
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend(value);
        if !child.is_empty() {
            b.resize(b.len().next_multiple_of(4), 0);
            b.extend(child);
        }
        let size = b.len() as u16;
        b[..2].copy_from_slice(&size.to_le_bytes());
        b
    }

    #[test]
    fn pe_file_version_language_strings_and_truncated_data() {
        let company = block("CompanyName", &utf16("示例公司"), &[]);
        let table = block("080404B0", &[], &company);
        let strings = block("StringFileInfo", &[], &table);
        let mut fixed = [0; 52];
        fixed[..4].copy_from_slice(&0xfeef04bdu32.to_le_bytes());
        fixed[8..24].copy_from_slice(&[2, 0, 1, 0, 4, 0, 3, 0, 6, 0, 5, 0, 8, 0, 7, 0]);
        let root = block("VS_VERSION_INFO", &fixed, &strings);
        for len in 0..root.len() {
            assert!(fields(&root[..len]).is_none());
        }
        let mut pe = [0u8; 1024];
        pe[..2].copy_from_slice(b"MZ");
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[224..229].copy_from_slice(b".rsrc");
        for (i, v) in [(68, 0x8664u16), (70, 1), (84, 136), (88, 0x20b)] {
            pe[i..i + 2].copy_from_slice(&v.to_le_bytes());
        }
        for (i, v) in [
            (60, 64u32),
            (196, 3),
            (216, 0x1000),
            (220, 512),
            (232, 512),
            (236, 0x1000),
            (240, 512),
            (244, 512),
        ] {
            pe[i..i + 4].copy_from_slice(&v.to_le_bytes());
        }
        let res = &mut pe[512..];
        for (i, id, ptr) in [
            (0, 16u32, 0x80000018u32),
            (24, 1, 0x80000030),
            (48, 0x804, 72),
        ] {
            res[i + 14] = 1;
            res[i + 16..i + 20].copy_from_slice(&id.to_le_bytes());
            res[i + 20..i + 24].copy_from_slice(&ptr.to_le_bytes());
        }
        res[72..76].copy_from_slice(&0x1060u32.to_le_bytes());
        res[76..80].copy_from_slice(&(root.len() as u32).to_le_bytes());
        res[96..96 + root.len()].copy_from_slice(&root);
        let text = crate::gui::inspect::Format::Pe.text(&pe).unwrap();
        for expected in [
            "[Version 1 / 0804]",
            "FileVersion = 1.2.3.4",
            "ProductVersion = 5.6.7.8",
            "080404B0.CompanyName = 示例公司",
        ] {
            assert!(text.contains(expected), "{text}");
        }
        pe[584..588].copy_from_slice(&u32::MAX.to_le_bytes());
        let text = crate::gui::inspect::Format::Pe.text(&pe).unwrap();
        assert!(!text.contains("FileVersion"));
        assert!(text.contains("[Sections]"));
    }
}
