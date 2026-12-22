use super::*;
use anyhow::{ensure, Context as _, Result};
use std::{
    collections::{BTreeMap, HashMap},
    io::{Read, Seek},
    process::{Command, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct FileFormat {
    pub viewer: String,
    pub syntax: String,
    pub anchor: String,
    pub converter: String,
}

impl FileFormat {
    pub fn validate(&self, mask: &str) -> Result<()> {
        ensure!(!mask.is_empty(), "请输入文件名匹配规则");
        globset::Glob::new(mask)?;
        ensure!(
            self.viewer.is_empty() || self.kind().is_some(),
            "查看器可填 text、table、hex、picture 或 media"
        );
        if !self.syntax.is_empty() {
            ensure!(
                crate::highlight::syntax_for(&self.grammar("")).is_some(),
                "请输入已支持的语法扩展名"
            );
        }
        if !self.anchor.is_empty() {
            regex::Regex::new(&self.anchor)?;
        }
        if !self.converter.is_empty() {
            ensure!(
                Path::new(&self.converter).is_absolute() && Path::new(&self.converter).is_file(),
                "请使用本地转换程序的绝对路径"
            );
            ensure!(
                self.viewer.is_empty() || self.kind() == Some(Kind::Diff),
                "转换仅用于文本比较"
            );
        }
        Ok(())
    }

    pub fn kind(&self) -> Option<Kind> {
        match self.viewer.as_str() {
            "text" => Some(Kind::Diff),
            "table" => Some(Kind::Csv),
            "hex" => Some(Kind::Hex),
            "picture" => Some(Kind::Image),
            "media" => Some(Kind::Media),
            _ => None,
        }
    }

    pub fn grammar(&self, path: &str) -> String {
        if self.syntax.is_empty() {
            path.to_owned()
        } else {
            format!("input.{}", self.syntax)
        }
    }
}

pub(super) fn matching<'a>(
    formats: &'a BTreeMap<String, FileFormat>,
    path: &str,
) -> Option<&'a FileFormat> {
    if path.is_empty() {
        return None;
    }
    let name = Path::new(path).file_name()?;
    formats.iter().find_map(|(mask, rule)| {
        let matcher = globset::GlobBuilder::new(mask)
            .case_insensitive(true)
            .build()
            .ok()?
            .compile_matcher();
        matcher.is_match(name).then_some(rule)
    })
}

pub(super) fn convert(path: &str, program: &str) -> Result<engine::Source> {
    crate::encoding::check_size(path)?;
    let path = Path::new(path).canonicalize()?;
    ensure!(path.is_file(), "转换输入必须是本地文件");
    ensure!(Path::new(program).is_absolute(), "转换程序必须使用绝对路径");
    #[cfg(windows)]
    ensure!(ext(program) == "exe", "Windows 转换程序必须是 .exe");
    let mut data = tempfile::tempfile()?;
    let mut child = Command::new(program)
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::from(data.try_clone()?))
        .spawn()
        .context("无法启动文本转换程序")?;
    match child.wait_timeout(Duration::from_secs(60)) {
        Ok(Some(status)) if status.success() => {}
        Ok(Some(status)) => anyhow::bail!("文本转换失败 · {status}"),
        result => {
            let _ = child.kill();
            let _ = child.wait();
            result?;
            anyhow::bail!("文本转换超时");
        }
    }
    data.rewind()?;
    let limit = crate::encoding::env_max_bytes();
    let mut bytes = Vec::new();
    if limit == 0 {
        data.read_to_end(&mut bytes)?;
    } else {
        data.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= limit, "转换结果超过文本大小上限");
    }
    let mut source = engine::Source::decode(&bytes);
    ensure!(!source.file.is_binary, "转换程序返回了非文本内容");
    source.writable = false;
    Ok(source)
}

pub(super) fn anchors(text: &[String; 2], patterns: [&str; 2]) -> Result<Vec<[usize; 2]>> {
    if patterns.iter().all(|pattern| pattern.is_empty()) {
        return Ok(Vec::new());
    }
    let indexes = |side: usize| -> Result<HashMap<&str, Option<usize>>> {
        let pattern = if patterns[side].is_empty() {
            patterns[1 - side]
        } else {
            patterns[side]
        };
        let rule = regex::Regex::new(pattern)?;
        let mut rows = HashMap::new();
        for (index, line) in text[side]
            .lines()
            .enumerate()
            .filter(|(_, line)| rule.is_match(line))
        {
            rows.entry(line.trim())
                .and_modify(|row| *row = None)
                .or_insert(Some(index));
        }
        Ok(rows)
    };
    let (left, right) = (indexes(0)?, indexes(1)?);
    let mut pairs = left
        .into_iter()
        .filter_map(|(line, l)| Some([l?, (*right.get(line)?)?]))
        .collect::<Vec<_>>();
    pairs.sort_unstable();
    let mut ordered = Vec::<[usize; 2]>::new();
    for pair in pairs {
        if ordered.last().is_none_or(|previous| previous[1] < pair[1]) {
            ordered.push(pair);
        }
    }
    Ok(ordered)
}

#[cfg(test)]
mod tests {
    use super::{anchors, matching, FileFormat};
    use crate::gui::{settings, Kind, Spec};

    #[test]
    fn format_rules_choose_the_viewer_grammar_and_ordered_unique_anchors() {
        let rule = FileFormat {
            viewer: "text".into(),
            syntax: "rs".into(),
            anchor: "^section ".into(),
            ..Default::default()
        };
        rule.validate("*.custom").unwrap();
        let mut settings = settings::Settings::default();
        settings.file_formats.insert("*.custom".into(), rule);
        let mut spec = Spec::pair("one.CUSTOM".into(), "two.custom".into());
        spec.kind = Kind::Hex;
        settings.apply_file_viewer(&mut spec);
        assert_eq!(spec.kind, Kind::Diff);
        let rule = matching(&settings.file_formats, "dir/one.CUSTOM").unwrap();
        assert_eq!(rule.grammar("dir/one.CUSTOM"), "input.rs");
        let contents = [
            "start\nsection a\nsection duplicate\nsection duplicate\nsection b\n".into(),
            "section a\nstart\nsection duplicate\nsection b\n".into(),
        ];
        assert_eq!(
            anchors(&contents, [&rule.anchor, &rule.anchor]).unwrap(),
            [[1, 0], [4, 3]]
        );
    }

    #[cfg(unix)]
    #[test]
    fn conversion_reads_stdout_without_editing_the_original_file() {
        let root = tempfile::tempdir().unwrap();
        let input = root.path().join("input with spaces.custom");
        std::fs::write(&input, "example\n").unwrap();
        let source = super::convert(input.to_str().unwrap(), "/bin/cat").unwrap();
        assert_eq!(source.file.text, "example\n");
        assert!(!source.writable);
        assert_eq!(std::fs::read_to_string(input).unwrap(), "example\n");
    }
}
