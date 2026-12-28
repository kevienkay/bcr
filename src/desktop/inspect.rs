use super::ext;
use anyhow::{ensure, Context, Result};
use object::{read::pe, NameOrOrdinal, Object, ObjectSection};
use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Registry,
    Pe,
}

impl Format {
    fn from_path(path: &str) -> Option<Self> {
        #[cfg(windows)]
        if path.starts_with(super::registry::SCHEME) {
            return Some(Self::Registry);
        }
        match ext(path).as_str() {
            "reg" => Some(Self::Registry),
            "exe" | "dll" | "mui" => Some(Self::Pe),
            _ => None,
        }
    }

    pub fn pair(paths: [&str; 2]) -> Option<Self> {
        let format = paths.into_iter().find_map(Self::from_path)?;
        paths
            .into_iter()
            .all(|path| path.is_empty() || Self::from_path(path) == Some(format))
            .then_some(format)
    }

    pub fn text(self, bytes: &[u8]) -> Result<String> {
        match self {
            Self::Pe => executable(bytes),
            Self::Registry => {
                let text = crate::encoding::decode(bytes);
                ensure!(!text.is_binary, "无法读取注册表导出文本");
                Ok(registry_export(&text.text).unwrap_or(text.text))
            }
        }
    }
}

fn executable(bytes: &[u8]) -> Result<String> {
    if let Ok(file) = pe::PeFile64::parse(bytes) {
        pe_text(&file)
    } else {
        pe_text(&pe::PeFile32::parse(bytes).context("无法读取 Windows PE 文件")?)
    }
}

fn pe_text<Pe: pe::ImageNtHeaders>(file: &pe::PeFile<'_, Pe>) -> Result<String> {
    let mut text = format!(
        "PE{} {:?}\nEntry: {:#x}\nFlags: {:?}\n",
        if file.is_64() { "32+" } else { "32" },
        file.architecture(),
        file.entry(),
        file.flags()
    );
    super::pe_version::append(file, &mut text);
    text.push_str("\n[Sections]\n");
    for section in file.sections() {
        let digest = blake3::hash(section.data()?);
        writeln!(
            text,
            "{} · {} bytes · {}",
            section.name().unwrap_or("?"),
            section.size(),
            digest
        )?;
    }
    let label = |name: NameOrOrdinal<&[u8]>| match name {
        NameOrOrdinal::Name(name) => String::from_utf8_lossy(name).into_owned(),
        NameOrOrdinal::Ordinal(ordinal) => format!("#{ordinal}"),
    };
    let mut imports = file
        .imports()?
        .map(|item| {
            let item = item?;
            Ok(format!(
                "{}!{}",
                String::from_utf8_lossy(item.library()),
                label(item.name())
            ))
        })
        .collect::<object::read::Result<Vec<_>>>()?;
    imports.sort_unstable();
    let mut exports = file
        .exports()?
        .map(|item| item.map(|item| label(item.name())))
        .collect::<object::read::Result<Vec<_>>>()?;
    exports.sort_unstable();
    writeln!(
        text,
        "\n[Imports]\n{}\n\n[Exports]\n{}",
        imports.join("\n"),
        exports.join("\n")
    )?;
    Ok(text)
}

// Sort snapshot exports by key and value name. Keep the original text for
// scripts whose order matters, including deletions and repeated assignments.
fn registry_export(text: &str) -> Option<String> {
    let mut lines = text.lines();
    let header = lines.next()?.trim();
    if !matches!(header, "Windows Registry Editor Version 5.00" | "REGEDIT4") {
        return None;
    }
    let mut sections = BTreeMap::new();
    let mut section = None;
    while let Some(line) = lines.next() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(key) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if !key.starts_with("HKEY_") || sections.contains_key(&key.to_lowercase()) {
                return None;
            }
            let (_, values) = sections
                .entry(key.to_lowercase())
                .or_insert((key, BTreeMap::new()));
            section = Some(values);
        } else {
            let values = section.as_deref_mut()?;
            let (name, value) = registry_value(line)?;
            if value == "-" {
                return None;
            }
            let mut contents = line.to_owned();
            let mut continuation = value.starts_with("hex") && value.ends_with('\\');
            while continuation {
                let line = lines.next()?.trim();
                contents.pop();
                contents.push_str(line);
                continuation = line.ends_with('\\');
            }
            if values.insert(name.to_lowercase(), contents).is_some() {
                return None;
            }
        }
    }
    let mut projected = format!("{header}\n");
    for (_, (key, values)) in sections {
        let _ = writeln!(projected, "\n[{key}]");
        for (_, value) in values {
            let _ = writeln!(projected, "{value}");
        }
    }
    Some(projected)
}

fn registry_value(line: &str) -> Option<(&str, &str)> {
    if let Some(value) = line.strip_prefix('@') {
        return Some(("@", value.trim_start().strip_prefix('=')?.trim()));
    }
    let mut escaped = false;
    let name = line.strip_prefix('"')?;
    for (i, ch) in name.char_indices() {
        match ch {
            '"' if !escaped => {
                let value = name[i + 1..].trim_start().strip_prefix('=')?;
                return Some((&line[..i + 2], value.trim()));
            }
            '\\' => escaped = !escaped,
            _ => escaped = false,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{executable, registry_export};

    #[test]
    fn registry_snapshot_order_and_wrapping_do_not_create_differences() {
        let header = "Windows Registry Editor Version 5.00";
        let a = format!("{header}\n[HKEY_CURRENT_USER\\B]\n\"B\"=hex:01,\\\n  02\n\"A=\"=dword:1\n[HKEY_CURRENT_USER\\A]\n@=\"default\"");
        let b = format!("{header}\n[HKEY_CURRENT_USER\\A]\n@=\"default\"\n[HKEY_CURRENT_USER\\B]\n\"A=\"=dword:1\n\"B\"=hex:01,02\n");
        assert_eq!(registry_export(&a), registry_export(&b));
        assert!(registry_export(&a).is_some());
        assert!(registry_export(&format!("{a}\n[-HKEY_CURRENT_USER\\A]\n")).is_none());
        assert!(registry_export(&format!("{a}\n@=\"again\"\n")).is_none());
    }

    #[test]
    fn pe_summary_detects_section_changes_without_execution() {
        let mut pe = [0u8; 512];
        pe[..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&64u32.to_le_bytes());
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[70..72].copy_from_slice(&1u16.to_le_bytes());
        pe[84..86].copy_from_slice(&112u16.to_le_bytes());
        pe[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        pe[200..205].copy_from_slice(b".data");
        pe[208..212].copy_from_slice(&4u32.to_le_bytes());
        pe[216..220].copy_from_slice(&4u32.to_le_bytes());
        pe[220..224].copy_from_slice(&256u32.to_le_bytes());
        let first = executable(&pe).unwrap();
        pe[256] = 1;
        let second = executable(&pe).unwrap();
        assert!(first.contains("PE32+ X86_64"));
        assert!(first.contains(".data · 4 bytes"));
        assert_ne!(first, second);
    }
}
