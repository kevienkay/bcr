//! HTML 对比报告导出（P4）。
//!
//! 把目录对比结果（compare）渲染为自包含的 HTML 文件：内嵌 CSS、
//! 统计摘要 + 差异条目表格，浏览器直接打开即可查看。无外部依赖。

use crate::compare::{CompareResult, FileEntry, FileStatus};
use std::{fmt::Write, io::Read, path::Path, time::Duration};

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct DetailLimits {
    pub files: usize,
    pub kib: u64,
}

impl Default for DetailLimits {
    fn default() -> Self {
        Self {
            files: 100,
            kib: 128,
        }
    }
}

/// 把对比结果渲染为自包含 HTML 字符串
pub fn render_html(
    left_label: &str,
    right_label: &str,
    result: &CompareResult,
    generated_at: &str,
) -> String {
    render_html_opts(left_label, right_label, result, generated_at, None, false)
}

/// B3：支持自定义模板与文件级链接的 HTML 渲染。
/// - template：自定义 HTML 模板路径（占位符 {{TITLE}}/{{SUBTITLE}}/{{SUMMARY}}/{{ROWS}}/{{GENERATED}}/{{VERSION}}）；
///   None = 内置默认模板
/// - link_files：在同一个 HTML 中加入文件差异和索引链接。
pub fn render_html_opts(
    left_label: &str,
    right_label: &str,
    result: &CompareResult,
    generated_at: &str,
    template: Option<&str>,
    link_files: bool,
) -> String {
    render_html_details(
        left_label,
        right_label,
        result,
        generated_at,
        template,
        link_files,
        DetailLimits::default(),
    )
}

pub(crate) fn render_html_details(
    left_label: &str,
    right_label: &str,
    result: &CompareResult,
    generated_at: &str,
    template: Option<&str>,
    link_files: bool,
    limits: DetailLimits,
) -> String {
    let st = result.stats;
    let mut details = String::new();
    let mut remaining = (limits.files > 0).then_some(limits.files);
    let rows: String = result
        .entries
        .iter()
        .enumerate()
        .map(|(index, e)| {
            let letter = e.status.letter();
            let cls = status_class(letter);
            let rel = escape(&e.rel);
            let desc = match e.status {
                FileStatus::Moved => format!(
                    "{} → {}",
                    escape(&e.rel),
                    escape(e.moved_to.as_deref().unwrap_or(""))
                ),
                _ => e.paired_right.as_ref().map_or_else(|| rel.clone(), |right| format!("{rel} ⇄ {}", escape(right))),
            };
            let size = match (&e.left, &e.right) {
                (Some(l), Some(r)) => format!("{} → {}", fmt_size(l.size), fmt_size(r.size)),
                (Some(l), None) => format!("{} → -", fmt_size(l.size)),
                (None, Some(r)) => format!("- → {}", fmt_size(r.size)),
                (None, None) => String::new(),
            };
            let desc = if link_files && e.status != FileStatus::Same {
                let anchor = format!("file-{index}");
                let _ = write!(details, "<section id=\"{anchor}\"><h3>{desc}</h3><p>[{letter}] {size} <a href=\"#summary\">返回摘要</a></p>");
                let body = if e.status == FileStatus::Moved {
                    "文件内容相同。".into()
                } else if remaining == Some(0) {
                    "超出文件内容导出数量上限。".into()
                } else {
                    if let Some(remaining) = &mut remaining { *remaining -= 1; }
                    file_detail([left_label, right_label], e, limits.kib.saturating_mul(1024))
                };
                let _ = writeln!(details, "<pre>{}</pre></section>", escape(&body));
                format!("<a href=\"#{anchor}\">{desc}</a>")
            } else {
                desc
            };
            format!(
                "<tr><td><span class=\"tag {cls}\">[{letter}]</span></td><td class=\"path\">{desc}</td><td class=\"size\">{size}</td></tr>"
            )
        })
        .collect();
    let summary = format!(
        "<div class=\"summary\" id=\"summary\">
  <div class=\"item\"><span class=\"num\" style=\"color:#3aa35a\">{same}</span><span>相同</span></div>
  <div class=\"item\"><span class=\"num\" style=\"color:#e05555\">{lo}</span><span>仅左侧</span></div>
  <div class=\"item\"><span class=\"num\" style=\"color:#4a7ad0\">{ro}</span><span>仅右侧</span></div>
  <div class=\"item\"><span class=\"num\" style=\"color:#c9a227\">{diff}</span><span>内容不同</span></div>
  <div class=\"item\"><span class=\"num\" style=\"color:#a060c9\">{moved}</span><span>移动/重命名</span></div>
</div>",
        same = st.same,
        lo = st.left_only,
        ro = st.right_only,
        diff = st.differ,
        moved = st.moved,
    );

    let left = display_root(left_label);
    let right = display_root(right_label);
    if let Some(tpl_path) = template {
        // 自定义模板：读取文件并按占位符替换
        if let Ok(tpl) = std::fs::read_to_string(tpl_path) {
            let has_details = tpl.contains("{{DETAILS}}");
            let mut rendered = tpl
                .replace("{{TITLE}}", "📊 DuetDiff 对比报告")
                .replace("{{SUBTITLE}}", &format!("{left} ↔ {right}"))
                .replace("{{SUMMARY}}", &summary)
                .replace("{{ROWS}}", &rows)
                .replace("{{GENERATED}}", &escape(generated_at))
                .replace("{{VERSION}}", env!("CARGO_PKG_VERSION"));
            if has_details {
                return rendered.replace("{{DETAILS}}", &details);
            }
            if !details.is_empty() {
                let end = rendered.rfind("</body>").unwrap_or(rendered.len());
                rendered.insert_str(end, &details);
            }
            return rendered;
        }
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="zh">
<head>
<meta charset="utf-8">
<title>DuetDiff 对比报告: {left} ↔ {right}</title>
<style>
body {{ font-family: -apple-system, "Segoe UI", "Microsoft YaHei", sans-serif; margin: 24px; color: #222; }}
h1 {{ font-size: 20px; margin-bottom: 4px; }}
h2 {{ font-size: 14px; font-weight: normal; color: #666; margin-top: 0; }}
.summary {{ display: flex; gap: 16px; flex-wrap: wrap; margin: 16px 0; padding: 12px 16px; background: #f5f5f5; border-radius: 8px; }}
.summary .item {{ display: flex; align-items: baseline; gap: 6px; }}
.summary .num {{ font-size: 22px; font-weight: 700; }}
table {{ border-collapse: collapse; width: 100%; max-width: 900px; }}
th, td {{ text-align: left; padding: 6px 12px; border-bottom: 1px solid #eee; }}
th {{ background: #fafafa; font-size: 13px; color: #666; }}
td.path {{ font-family: ui-monospace, Menlo, Consolas, monospace; font-size: 13px; }}
td.path a {{ color: inherit; text-decoration: none; }}
td.path a:hover {{ text-decoration: underline; }}
section pre {{ white-space: pre-wrap; overflow-wrap: anywhere; background: #f5f5f5; padding: 12px; }}
td.size {{ font-family: ui-monospace, Menlo, Consolas, monospace; font-size: 12px; color: #888; text-align: right; }}
.tag {{ font-family: ui-monospace, Menlo, Consolas, monospace; font-weight: 700; }}
.tag.L {{ color: #e05555; }}
.tag.R {{ color: #4a7ad0; }}
.tag.C {{ color: #c9a227; }}
.tag.S {{ color: #3aa35a; }}
.tag.M {{ color: #a060c9; }}
.footer {{ margin-top: 16px; color: #999; font-size: 12px; }}
</style>
</head>
<body>
<h1>📊 DuetDiff 对比报告</h1>
<h2>{left} ↔ {right}</h2>
{summary}
<table>
<thead><tr><th>状态</th><th>路径</th><th>大小</th></tr></thead>
<tbody>{rows}</tbody>
</table>
{details}
<div class="footer">生成于 {generated_at} · DuetDiff {version}</div>
</body>
</html>"#,
        summary = summary,
        rows = rows,
        generated_at = escape(generated_at),
        version = env!("CARGO_PKG_VERSION"),
    )
}

fn display_root(path: &str) -> String {
    if let Some((scheme, rest)) = path.split_once("://") {
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host = authority.rsplit('@').next().unwrap_or_default();
        let host = host.split(['?', '#']).next().unwrap_or_default();
        let path = path.split(['?', '#']).next().unwrap_or_default();
        return escape(&format!("{scheme}://{host}/{path}"));
    }
    escape(path)
}

fn file_detail(roots: [&str; 2], entry: &FileEntry, max_bytes: u64) -> String {
    let texts = [0, 1].map(|side| {
        let Some(rel) = entry.side_path(side) else {
            return Ok(String::new());
        };
        if crate::vfs::is_remote(roots[side]) {
            return Err("此来源仅导出文件元数据。");
        }
        let path = Path::new(roots[side]).join(rel);
        let metadata = std::fs::symlink_metadata(&path).map_err(|_| "无法读取文件。")?;
        if !metadata.is_file() || metadata.len() > max_bytes {
            return Err("此类型或大小的文件仅导出元数据。");
        }
        let file = std::fs::File::open(path).map_err(|_| "无法读取文件。")?;
        let mut bytes = Vec::new();
        file.take(max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|_| "无法读取文件。")?;
        if bytes.len() as u64 > max_bytes {
            return Err("此大小的文件仅导出元数据。");
        }
        let decoded = crate::encoding::decode(&bytes);
        if decoded.is_binary {
            return Err("二进制文件仅导出元数据。");
        }
        Ok(decoded.text)
    });
    match texts {
        [Ok(left), Ok(right)] if left != right => similar::TextDiff::configure()
            .timeout(Duration::from_millis(100))
            .diff_lines(&left, &right)
            .unified_diff()
            .header(
                entry.side_path(0).unwrap_or("左侧"),
                entry.side_path(1).unwrap_or("右侧"),
            )
            .to_string(),
        [Ok(_), Ok(_)] => "当前文件没有可显示的文本差异。".into(),
        [Err(e), _] | [_, Err(e)] => e.into(),
    }
}

fn status_class(letter: char) -> &'static str {
    match letter {
        'L' => "L",
        'R' => "R",
        'C' => "C",
        'S' => "S",
        'M' => "M",
        _ => "",
    }
}

fn fmt_size(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if n >= GB as u64 {
        format!("{:.1} GB", n as f64 / GB)
    } else if n >= MB as u64 {
        format!("{:.1} MB", n as f64 / MB)
    } else if n >= KB as u64 {
        format!("{:.1} KB", n as f64 / KB)
    } else {
        format!("{n} B")
    }
}

/// HTML 转义
pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::{CompareResult, CompareStats, FileEntry};
    use crate::fsscan::FileMeta;
    use std::time::UNIX_EPOCH;

    fn meta(size: u64) -> FileMeta {
        FileMeta {
            size,
            mtime: UNIX_EPOCH,
            mode: None,
            symlink: None,
            attributes: Default::default(),
        }
    }

    fn result() -> CompareResult {
        CompareResult {
            entries: vec![
                FileEntry {
                    rel: "only_l.txt".into(),
                    status: FileStatus::LeftOnly,
                    left: Some(meta(1234)),
                    right: None,
                    moved_to: None,
                    paired_right: None,
                    attrs_differ: false,
                },
                FileEntry {
                    rel: "old.txt".into(),
                    status: FileStatus::Moved,
                    left: Some(meta(100)),
                    right: Some(meta(100)),
                    moved_to: Some("new.txt".into()),
                    paired_right: None,
                    attrs_differ: false,
                },
            ],
            stats: CompareStats {
                same: 5,
                left_only: 1,
                right_only: 0,
                differ: 0,
                moved: 1,
            },
            warnings: vec![],
        }
    }

    #[test]
    fn html_contains_summary_and_rows() {
        let html = render_html("/a", "/b", &result(), "2026-01-01");
        assert!(html.contains("📊"));
        assert!(html.contains("/a ↔ /b"));
        assert!(html.contains("only_l.txt"));
        assert!(html.contains("[L]"));
        assert!(html.contains("old.txt → new.txt"));
        assert!(html.contains("[M]"));
        assert!(html.contains(">5<"));
        assert!(html.contains(">1<"));
    }

    #[test]
    fn html_escapes_special_chars() {
        let mut r = result();
        r.entries[0].rel = "a<b>&\"c".into();
        let html = render_html("/a", "/b", &r, "t");
        assert!(html.contains("a&lt;b&gt;&amp;&quot;c"));
        assert!(!html.contains("<b>"));
    }

    #[test]
    fn fmt_size_units() {
        assert_eq!(fmt_size(500), "500 B");
        assert_eq!(fmt_size(2048), "2.0 KB");
        assert_eq!(fmt_size(3 * 1024 * 1024), "3.0 MB");
        assert_eq!(fmt_size(2 * 1024 * 1024 * 1024), "2.0 GB");
    }

    // ---- B3 模板与文件级链接 ----

    #[test]
    fn custom_template_replaces_placeholders() {
        let d = tempfile::tempdir().unwrap();
        let tpl = d.path().join("tpl.html");
        std::fs::write(
            &tpl,
            "<html><body>{{TITLE}}|{{SUBTITLE}}|{{SUMMARY}}|{{ROWS}}|{{VERSION}}</body></html>",
        )
        .unwrap();
        let html = render_html_opts(
            "/a",
            "/b",
            &result(),
            "t",
            Some(tpl.to_str().unwrap()),
            false,
        );
        assert!(html.contains("📊 DuetDiff 对比报告"));
        assert!(html.contains("/a ↔ /b"));
        assert!(html.contains("class=\"summary\""));
        assert!(html.contains("only_l.txt"));
        assert!(html.contains(env!("CARGO_PKG_VERSION")));
        assert!(!html.contains("{{ROWS}}"));
    }

    #[test]
    fn link_files_anchors_diff_rows() {
        let html = render_html_opts("/a", "/b", &result(), "t", None, true);
        for (index, entry) in result().entries.iter().enumerate() {
            if entry.status != FileStatus::Same {
                assert!(html.contains(&format!("href=\"#file-{index}\"")));
                assert!(html.contains(&format!("id=\"file-{index}\"")));
            }
        }
    }

    #[test]
    fn link_files_off_keeps_plain() {
        let html = render_html_opts("/a", "/b", &result(), "t", None, false);
        assert!(!html.contains(".html\""));
        assert!(html.contains("only_l.txt"));
    }

    #[test]
    fn linked_report_embeds_the_paired_files_and_escapes_their_content() {
        let tmp = tempfile::tempdir().unwrap();
        let [left, right] = ["left", "right"].map(|s| tmp.path().join(s));
        std::fs::create_dir(&left).unwrap();
        std::fs::create_dir(&right).unwrap();
        std::fs::write(left.join("before.txt"), "<old>\n").unwrap();
        std::fs::write(right.join("after.txt"), "<new>\n").unwrap();
        let result = CompareResult {
            entries: vec![FileEntry {
                rel: "before.txt".into(),
                paired_right: Some("after.txt".into()),
                status: FileStatus::Differ,
                left: Some(meta(6)),
                right: Some(meta(6)),
                moved_to: None,
                attrs_differ: false,
            }],
            ..Default::default()
        };
        let html = render_html_opts(
            left.to_str().unwrap(),
            right.to_str().unwrap(),
            &result,
            "t",
            None,
            true,
        );
        assert!(html.contains("href=\"#file-0\">before.txt ⇄ after.txt"));
        assert!(html.contains("--- before.txt\n+++ after.txt"));
        assert!(html.contains("-&lt;old&gt;\n+&lt;new&gt;"));
    }
}
