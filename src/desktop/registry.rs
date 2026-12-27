use anyhow::{anyhow, ensure, Result};
use std::{collections::BTreeMap, fmt::Write as _, io};
use winreg::{enums::*, RegKey};

pub(super) const SCHEME: &str = "registry://";

struct Location<'a> {
    machine: Option<&'a str>,
    hive: winreg::HKEY,
    key: String,
}

impl<'a> Location<'a> {
    fn parse(address: &'a str) -> Result<Self> {
        let body = address
            .strip_prefix(SCHEME)
            .ok_or_else(|| anyhow!("请输入注册表地址"))?;
        let (first, rest) = body
            .split_once('/')
            .ok_or_else(|| anyhow!("请选择具体的注册表键"))?;
        let (machine, hive_name, key) = if hive(first).is_some() {
            (None, first, rest)
        } else {
            ensure!(
                !first.is_empty()
                    && first
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ".-_".contains(ch)),
                "无效的注册表计算机名"
            );
            let (hive_name, key) = rest
                .split_once('/')
                .ok_or_else(|| anyhow!("请选择具体的注册表键"))?;
            (Some(first), hive_name, key)
        };
        let hive = hive(hive_name).ok_or_else(|| anyhow!("不支持的注册表根键"))?;
        ensure!(
            machine.is_none() || hive == HKEY_LOCAL_MACHINE || hive == HKEY_USERS,
            "远程注册表支持 HKLM 和 HKU"
        );
        ensure!(
            !key.split('/')
                .any(|part| part.is_empty() || part.contains(['\\', '\0', '\r', '\n'])),
            "无效的注册表键路径"
        );
        Ok(Self {
            machine,
            hive,
            key: key.replace('/', "\\"),
        })
    }

    fn open(&self, access: u32) -> io::Result<RegKey> {
        use windows_sys::Win32::System::Registry::RegConnectRegistryW;
        let root = if let Some(machine) = self.machine {
            let host = format!("\\\\{machine}")
                .encode_utf16()
                .chain([0])
                .collect::<Vec<_>>();
            let mut handle = std::ptr::null_mut();
            let status = unsafe { RegConnectRegistryW(host.as_ptr(), self.hive, &mut handle) };
            if status != 0 {
                return Err(io::Error::from_raw_os_error(status as i32));
            }
            RegKey::predef(handle)
        } else {
            RegKey::predef(self.hive)
        };
        root.open_subkey_with_options_flags(&self.key, REG_OPTION_OPEN_LINK, access)
    }
}

fn hive(value: &str) -> Option<winreg::HKEY> {
    match value.to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => Some(HKEY_CURRENT_USER),
        "HKLM" | "HKEY_LOCAL_MACHINE" => Some(HKEY_LOCAL_MACHINE),
        "HKU" | "HKEY_USERS" => Some(HKEY_USERS),
        "HKCR" | "HKEY_CLASSES_ROOT" => Some(HKEY_CLASSES_ROOT),
        "HKCC" | "HKEY_CURRENT_CONFIG" => Some(HKEY_CURRENT_CONFIG),
        _ => None,
    }
}

pub(super) fn validate(address: &str) -> Result<()> {
    Location::parse(address).map(|_| ())
}

pub(super) fn read(address: &str) -> Result<String> {
    let key = Location::parse(address)?.open(KEY_READ)?;
    let mut text = String::new();
    read_key(&key, "", 0, &mut text)?;
    Ok(text)
}

fn read_key(key: &RegKey, path: &str, depth: usize, text: &mut String) -> Result<()> {
    ensure!(depth <= 256, "注册表键嵌套过深");
    writeln!(text, "[{}]", path)?;
    let mut values = BTreeMap::new();
    for entry in key.enum_values() {
        let (name, value) = entry?;
        values.insert(name.to_lowercase(), value);
    }
    let link = values.values().any(|value| value.vtype == REG_LINK);
    for (name, value) in values {
        let name = if name.is_empty() {
            "@".into()
        } else {
            format!("{name:?}")
        };
        write!(text, "{name} · {:?} = ", value.vtype)?;
        if value.vtype == REG_SZ || value.vtype == REG_EXPAND_SZ || value.vtype == REG_MULTI_SZ {
            let (pairs, _) = value.bytes.as_chunks::<2>();
            let words = pairs
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect::<Vec<_>>();
            match String::from_utf16(&words) {
                Ok(value) => write!(text, "{value:?}")?,
                Err(_) => write!(text, "{:02x?}", value.bytes.as_ref())?,
            }
        } else {
            write!(text, "{:02x?}", value.bytes.as_ref())?;
        }
        writeln!(text)?;
    }
    let limit = crate::encoding::env_max_bytes();
    ensure!(
        limit == 0 || text.len() as u64 <= limit,
        "注册表比较超过文本大小上限"
    );
    if !link {
        let mut children = key.enum_keys().collect::<io::Result<Vec<_>>>()?;
        children.sort_unstable_by_key(|name| name.to_lowercase());
        for name in children {
            ensure!(
                !name.contains(['/', '\r', '\n']),
                "注册表子键名称无法表示为路径"
            );
            let child =
                key.open_subkey_with_options_flags(&name, REG_OPTION_OPEN_LINK, KEY_READ)?;
            let name = name.to_lowercase();
            let relative = if path.is_empty() {
                name
            } else {
                format!("{path}/{name}")
            };
            read_key(&child, &relative, depth + 1, text)?;
        }
    }
    Ok(())
}

pub(super) fn edit_value(address: &str, name: &str, kind: &str, value: &str) -> Result<()> {
    ensure!(
        !name.contains('\0') && !value.contains('\0'),
        "名称或内容含有 NUL 字符"
    );
    let key = Location::parse(address)?.open(KEY_QUERY_VALUE | KEY_SET_VALUE)?;
    let kind = kind.trim().to_ascii_uppercase();
    if kind == "DELETE" {
        return Ok(key.delete_value(name)?);
    }
    let encode_text = |text: &str| {
        text.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    let number = || -> Result<u64> {
        if let Some(hex) = value.trim().strip_prefix("0x") {
            Ok(u64::from_str_radix(hex, 16)?)
        } else {
            Ok(value.trim().parse()?)
        }
    };
    let (vtype, bytes) = match kind.as_str() {
        "" | "REG_SZ" => (REG_SZ, encode_text(value)),
        "REG_EXPAND_SZ" => (REG_EXPAND_SZ, encode_text(value)),
        "REG_DWORD" => (REG_DWORD, u32::try_from(number()?)?.to_le_bytes().to_vec()),
        "REG_QWORD" => (REG_QWORD, number()?.to_le_bytes().to_vec()),
        "REG_BINARY" => {
            let hex = value
                .chars()
                .filter(|c| !c.is_ascii_whitespace() && *c != ',')
                .collect::<String>();
            ensure!(
                hex.is_ascii() && hex.len().is_multiple_of(2),
                "二进制值请输入完整的十六进制字节"
            );
            let bytes = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            (REG_BINARY, bytes)
        }
        "REG_MULTI_SZ" => {
            let strings: Vec<String> = serde_json::from_str(value)?;
            ensure!(
                strings
                    .iter()
                    .all(|value| !value.is_empty() && !value.contains('\0')),
                "多字符串数组中的值不能为空"
            );
            let mut bytes = strings
                .iter()
                .flat_map(|value| encode_text(value))
                .collect::<Vec<_>>();
            bytes.extend_from_slice(if strings.is_empty() {
                &[0, 0, 0, 0]
            } else {
                &[0, 0]
            });
            (REG_MULTI_SZ, bytes)
        }
        _ => anyhow::bail!("未知的注册表值类型 · {kind}"),
    };
    Ok(key.set_raw_value(
        name,
        &winreg::RegValue {
            vtype,
            bytes: bytes.into(),
        },
    )?)
}
