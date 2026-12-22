//! OneDrive 虚拟文件系统。
//!
//! 通过 Microsoft Graph API 把 OneDrive 当作目录树。URL 规范：`onedrive://path`
//! - 凭证：`BCR_ONEDRIVE_TOKEN` 环境变量或 `~/.bcr-cloud.toml` 的
//!   `[onedrive] token = "..."`（OAuth access token，需用户自行申请）
//! - 可读写：read/write/delete/rename/mkdir；mtime 取 Graph 的 lastModifiedDateTime
//! - 路径规范：`/me/drive/root:/path` 冒号语法

use super::Vfs;
use crate::fsscan::{FileMeta, Filter};
use reqwest::blocking::Client;
use reqwest::header::AUTHORIZATION;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

/// 凭证来源：BCR_ONEDRIVE_TOKEN 环境变量优先，其次 ~/.bcr-cloud.toml
fn token() -> Option<String> {
    #[cfg(not(feature = "legacy-egui"))]
    if let Some(token) = super::cloud_auth::token(super::cloud_auth::Provider::OneDrive) {
        return Some(token);
    }
    if let Ok(t) = std::env::var("BCR_ONEDRIVE_TOKEN") {
        if !t.is_empty() {
            return Some(t);
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()?;
    let path = std::path::Path::new(&home).join(".bcr-cloud.toml");
    let content = std::fs::read_to_string(path).ok()?;
    // 简单解析 [onedrive] 段的 token
    let mut in_onedrive = false;
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with("[onedrive]") {
            in_onedrive = true;
            continue;
        }
        if in_onedrive {
            if line.starts_with('[') {
                break;
            }
            if let Some(v) = line.strip_prefix("token") {
                let v = v.trim_start_matches('=').trim().trim_matches('"');
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

/// Graph API 目录项
#[derive(Deserialize)]
struct GraphItem {
    name: String,
    folder: Option<serde_json::Value>,
    size: Option<u64>,
    #[serde(rename = "lastModifiedDateTime")]
    last_modified: Option<String>,
}

/// Graph API children 响应
#[derive(Deserialize)]
struct ChildrenResp {
    value: Vec<GraphItem>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
}

/// OneDrive 虚拟文件系统
pub struct OneDriveVfs {
    desc: String,
    client: Client,
    /// Relative path below the drive root.
    root: String,
}

impl OneDriveVfs {
    /// 打开 OneDrive（token 从环境变量或 ~/.bcr-cloud.toml 读取）
    pub fn connect(rest: &str) -> io::Result<Self> {
        let _t = token().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "缺少 OneDrive token（设置 BCR_ONEDRIVE_TOKEN 或 ~/.bcr-cloud.toml [onedrive] token）",
            )
        })?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| io::Error::other(format!("HTTP 客户端构建失败: {e}")))?;
        let root = rest.trim_matches('/').to_owned();
        Ok(OneDriveVfs {
            desc: format!("onedrive://{}", rest),
            client,
            root,
        })
    }

    fn item_url(&self, rel: &str) -> String {
        const ROOT: &str = "https://graph.microsoft.com/v1.0/me/drive/root";
        let path = self
            .root
            .split('/')
            .chain(rel.split('/'))
            .filter(|part| !part.is_empty())
            .map(crate::vfs::webdav::encode_segment)
            .collect::<Vec<_>>()
            .join("/");
        if path.is_empty() {
            ROOT.into()
        } else {
            format!("{ROOT}:/{path}:")
        }
    }

    fn list_dir(&self, rel: &str) -> io::Result<Vec<GraphItem>> {
        let mut url = reqwest::Url::parse(&format!("{}/children", self.item_url(rel)))
            .map_err(io::Error::other)?;
        let mut items = Vec::new();
        loop {
            let resp = self
                .client
                .get(url)
                .header(
                    AUTHORIZATION,
                    format!("Bearer {}", token().unwrap_or_default()),
                )
                .send()
                .map_err(io::Error::other)?;
            if !resp.status().is_success() {
                return Err(io::Error::other(format!(
                    "Graph children HTTP {}",
                    resp.status()
                )));
            }
            let page: ChildrenResp =
                serde_json::from_slice(&resp.bytes().map_err(io::Error::other)?)
                    .map_err(io::Error::other)?;
            items.extend(page.value);
            let Some(next) = page.next else {
                return Ok(items);
            };
            url = reqwest::Url::parse(&next).map_err(io::Error::other)?;
            if url.scheme() != "https"
                || url.host_str() != Some("graph.microsoft.com")
                || url.port_or_known_default() != Some(443)
            {
                return Err(io::Error::other("Graph 返回了无效分页地址"));
            }
        }
    }

    fn scan_rec(
        &self,
        prefix: &str,
        filter: &Filter,
        out: &mut BTreeMap<String, FileMeta>,
    ) -> io::Result<()> {
        for item in self.list_dir(prefix)? {
            if item.name.is_empty() {
                continue;
            }
            let rel = if prefix.is_empty() {
                item.name
            } else {
                format!("{prefix}/{}", item.name)
            };
            if item.folder.is_some() {
                if filter.is_excluded(&rel) || filter.is_excluded(&format!("{rel}/")) {
                    continue;
                }
                self.scan_rec(&rel, filter, out)?;
            } else if filter.accept(&rel) {
                out.insert(
                    rel,
                    FileMeta {
                        size: item.size.unwrap_or(0),
                        mtime: parse_graph_date(item.last_modified.as_deref()),
                        mode: None,
                        symlink: None,
                        attributes: Default::default(),
                    },
                );
            }
        }
        Ok(())
    }
}

/// 解析 Graph ISO 8601 日期（含毫秒与 Z）
fn parse_graph_date(s: Option<&str>) -> SystemTime {
    let Some(s) = s else { return UNIX_EPOCH };
    let s = s.trim();
    let Some((date, time)) = s.split_once('T') else {
        return UNIX_EPOCH;
    };
    let time = time.trim_end_matches('Z');
    let mut dp = date.split('-');
    let (Some(year), Some(month), Some(day)) = (dp.next(), dp.next(), dp.next()) else {
        return UNIX_EPOCH;
    };
    let (Ok(year), Ok(month), Ok(day)) = (
        year.parse::<i64>(),
        month.parse::<u32>(),
        day.parse::<u32>(),
    ) else {
        return UNIX_EPOCH;
    };
    let t = time.split('.').next().unwrap_or(time);
    let mut tp = t.split(':');
    let (Some(hour), Some(minute), Some(second)) = (tp.next(), tp.next(), tp.next()) else {
        return UNIX_EPOCH;
    };
    let (Ok(hour), Ok(minute), Ok(second)) = (
        hour.parse::<u64>(),
        minute.parse::<u64>(),
        second.parse::<u64>(),
    ) else {
        return UNIX_EPOCH;
    };
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((month + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let secs = days * 86400 + hour as i64 * 3600 + minute as i64 * 60 + second as i64;
    if secs >= 0 {
        UNIX_EPOCH + std::time::Duration::from_secs(secs as u64)
    } else {
        UNIX_EPOCH
    }
}

impl Vfs for OneDriveVfs {
    fn describe(&self) -> String {
        self.desc.clone()
    }

    fn child_dirs(&self) -> io::Result<Vec<String>> {
        Ok(self
            .list_dir("")?
            .into_iter()
            .filter(|item| item.folder.is_some())
            .map(|item| item.name)
            .collect())
    }

    fn scan(&self, filter: &Filter) -> io::Result<BTreeMap<String, FileMeta>> {
        let mut map = BTreeMap::new();
        self.scan_rec("", filter, &mut map)?;
        Ok(map)
    }

    fn read(&self, rel: &str) -> io::Result<Vec<u8>> {
        let url = format!("{}/content", self.item_url(rel));
        let resp = self
            .client
            .get(&url)
            .header(
                AUTHORIZATION,
                format!("Bearer {}", token().unwrap_or_default()),
            )
            .send()
            .map_err(|e| io::Error::other(format!("Graph 读取 {rel} 失败: {e}")))?;
        if !resp.status().is_success() {
            return Err(io::Error::other(format!(
                "Graph 读取 {rel} HTTP {}",
                resp.status()
            )));
        }
        resp.bytes()
            .map(|b| b.to_vec())
            .map_err(|e| io::Error::other(format!("读取 {rel} 失败: {e}")))
    }

    fn hash(&self, rel: &str) -> io::Result<blake3::Hash> {
        let data = self.read(rel)?;
        Ok(blake3::hash(&data))
    }

    fn exists(&self, rel: &str) -> io::Result<bool> {
        let url = self.item_url(rel);
        let resp = self
            .client
            .get(&url)
            .header(
                AUTHORIZATION,
                format!("Bearer {}", token().unwrap_or_default()),
            )
            .send()
            .map_err(|e| io::Error::other(format!("Graph exists {rel}: {e}")))?;
        Ok(resp.status().is_success())
    }

    fn write(&self, rel: &str, data: &[u8]) -> io::Result<()> {
        let url = format!("{}/content", self.item_url(rel));
        let resp = self
            .client
            .put(&url)
            .header(
                AUTHORIZATION,
                format!("Bearer {}", token().unwrap_or_default()),
            )
            .body(data.to_vec())
            .send()
            .map_err(|e| io::Error::other(format!("Graph 写入 {rel} 失败: {e}")))?;
        if !resp.status().is_success() {
            return Err(io::Error::other(format!(
                "Graph 写入 {rel} HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }

    fn delete(&self, rel: &str) -> io::Result<()> {
        let url = self.item_url(rel);
        let resp = self
            .client
            .delete(&url)
            .header(
                AUTHORIZATION,
                format!("Bearer {}", token().unwrap_or_default()),
            )
            .send()
            .map_err(|e| io::Error::other(format!("Graph 删除 {rel} 失败: {e}")))?;
        if !resp.status().is_success() {
            return Err(io::Error::other(format!(
                "Graph 删除 {rel} HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }

    fn remove_dir(&self, rel: &str) -> io::Result<()> {
        // OneDrive 目录为空时 DELETE 即可
        self.delete(rel)
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        if from == to {
            return Ok(());
        }
        // 读→写→删（Graph PATCH 移动需要 parentReference，简化实现）
        let data = self.read(from)?;
        self.write(to, &data)?;
        self.delete(from)
    }

    fn set_mtime(&self, _rel: &str, _t: SystemTime) -> io::Result<()> {
        // Graph 无可靠设置 mtime 的简单途径，静默忽略
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_url_builds_colon_syntax() {
        // 不实际连接（无 token 时 connect 会失败），直接构造验证 URL 拼接
        let v = OneDriveVfs {
            desc: "onedrive://".into(),
            client: Client::new(),
            root: "docs".into(),
        };
        assert_eq!(
            v.item_url(""),
            "https://graph.microsoft.com/v1.0/me/drive/root:/docs:"
        );
        assert_eq!(
            v.item_url("a.txt"),
            "https://graph.microsoft.com/v1.0/me/drive/root:/docs/a.txt:"
        );
        assert_eq!(
            v.item_url("sub/b.txt"),
            "https://graph.microsoft.com/v1.0/me/drive/root:/docs/sub/b.txt:"
        );
    }

    #[test]
    fn graph_date_parses() {
        let t = parse_graph_date(Some("2026-08-11T12:34:56.789Z"));
        let secs = t.duration_since(UNIX_EPOCH).unwrap().as_secs();
        assert!(secs > 1_780_000_000, "secs={secs}");
        assert_eq!(parse_graph_date(None), UNIX_EPOCH);
        assert_eq!(parse_graph_date(Some("garbage")), UNIX_EPOCH);
    }
}
