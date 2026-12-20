//! Bridge to bcr's existing diff.v1 contract. No second diff algorithm lives here.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tag {
    Equal,
    Delete,
    Insert,
    Replace,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Op {
    pub tag: Tag,
    pub old_range: [usize; 2],
    pub new_range: [usize; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub left: Option<usize>,
    pub right: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub left: String,
    pub right: String,
    pub pairs: Vec<Pair>,
    pub tags: [Vec<Tag>; 2],
    pub changes: Vec<usize>,
    pub engine_ms: f64,
    pub adapter_ms: f64,
}

#[derive(Deserialize)]
struct Envelope {
    schema: String,
    ok: bool,
    result: Option<DiffResult>,
    error: Option<String>,
}
#[derive(Deserialize)]
struct DiffResult {
    ops: Vec<Op>,
}

pub fn default_binary() -> PathBuf {
    std::env::var_os("BCR_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/release/bcr"))
}

pub fn compare(left: String, right: String, binary: &Path) -> Result<Model> {
    let temp = tempfile::tempdir()?;
    let l = temp.path().join("left.txt");
    let r = temp.path().join("right.txt");
    std::fs::write(&l, &left)?;
    std::fs::write(&r, &right)?;
    let start = Instant::now();
    let output = Command::new(binary)
        .args(["diff", "--json", "--color", "never"])
        .arg(l)
        .arg(r)
        .output()
        .with_context(|| format!("启动 bcr 引擎失败：{}", binary.display()))?;
    let engine_ms = start.elapsed().as_secs_f64() * 1000.;
    if !matches!(output.status.code(), Some(0 | 1)) {
        bail!("bcr 引擎失败：{}", String::from_utf8_lossy(&output.stderr));
    }
    let envelope: Envelope = serde_json::from_slice(&output.stdout)?;
    ensure!(
        envelope.schema == "diff.v1" && envelope.ok,
        "无效 JSON 契约：{:?}",
        envelope.error
    );
    let ops = envelope.result.context("缺少 diff 结果")?.ops;
    let start = Instant::now();
    let mut model = from_ops(left, right, &ops)?;
    model.engine_ms = engine_ms;
    model.adapter_ms = start.elapsed().as_secs_f64() * 1000.;
    Ok(model)
}

pub fn from_ops(left: String, right: String, ops: &[Op]) -> Result<Model> {
    let counts = [left.lines().count(), right.lines().count()];
    let mut tags = [vec![Tag::Equal; counts[0]], vec![Tag::Equal; counts[1]]];
    let mut pairs = Vec::with_capacity(counts[0].max(counts[1]));
    let mut changes = Vec::new();
    let mut consumed = [0, 0];
    for op in ops {
        let [ls, le] = op.old_range;
        let [rs, re] = op.new_range;
        ensure!(
            ls == consumed[0]
                && rs == consumed[1]
                && ls <= le
                && rs <= re
                && le <= counts[0]
                && re <= counts[1],
            "diff 行区间不连续或越界"
        );
        ensure!(
            op.tag != Tag::Equal || le - ls == re - rs,
            "相同行区间长度不一致"
        );
        ensure!(op.tag != Tag::Delete || rs == re, "删除区间右侧应为空");
        ensure!(op.tag != Tag::Insert || ls == le, "插入区间左侧应为空");
        if op.tag != Tag::Equal {
            changes.push(pairs.len());
        }
        tags[0][ls..le].fill(op.tag);
        tags[1][rs..re].fill(op.tag);
        for offset in 0..(le - ls).max(re - rs) {
            pairs.push(Pair {
                left: (ls + offset < le).then_some(ls + offset),
                right: (rs + offset < re).then_some(rs + offset),
            });
        }
        consumed = [le, re];
    }
    ensure!(consumed == counts, "diff 未覆盖原文全部行");
    Ok(Model {
        left,
        right,
        pairs,
        tags,
        changes,
        engine_ms: 0.,
        adapter_ms: 0.,
    })
}

/// Deterministic fixtures: CJK/emoji, unequal inserts/deletes, dense changes, long lines.
pub fn fixture(lines: usize) -> (String, String) {
    use std::fmt::Write;
    let mut left = String::with_capacity(lines * 70);
    let mut right = String::with_capacity(lines * 70);
    for i in 0..lines {
        let body = format!("let row_{i:06} = \"中文对比 🦀 café e\u{301} / value {i:06}\";\n");
        left.push_str(&body);
        if i % 97 == 13 {
            continue;
        }
        if i % 101 == 17 {
            writeln!(right, "// 仅右侧新增 {i}").unwrap();
        }
        if i % 43 == 7 {
            right.push_str(&body.replace("value", "CHANGED"));
        } else {
            right.push_str(&body);
        }
        if i == lines / 2 && lines > 10 {
            writeln!(left, "// 超长行 {}", "左侧 LongLine ".repeat(600)).unwrap();
            writeln!(right, "// 超长行 {}", "右侧 LongLine ".repeat(900)).unwrap();
        }
    }
    (left, right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unequal_replacement_aligns_without_inserting_text() {
        let m = from_ops(
            "甲\n乙\n".into(),
            "丙\n".into(),
            &[Op {
                tag: Tag::Replace,
                old_range: [0, 2],
                new_range: [0, 1],
            }],
        )
        .unwrap();
        assert_eq!(m.pairs.len(), 2);
        assert_eq!(m.pairs[1].right, None);
        assert_eq!(m.right, "丙\n");
    }

    #[test]
    fn malformed_contract_is_rejected() {
        assert!(
            from_ops(
                "甲".into(),
                "乙".into(),
                &[Op {
                    tag: Tag::Replace,
                    old_range: [1, 2],
                    new_range: [0, 1],
                }]
            )
            .is_err()
        );
    }

    #[test]
    fn real_bcr_contract_covers_both_sources() {
        let (left, right) = fixture(1000);
        let m = compare(left.clone(), right.clone(), &default_binary()).unwrap();
        assert_eq!(
            m.pairs.iter().filter(|p| p.left.is_some()).count(),
            left.lines().count()
        );
        assert_eq!(
            m.pairs.iter().filter(|p| p.right.is_some()).count(),
            right.lines().count()
        );
        assert!(m.pairs.iter().any(|p| p.left.is_none()));
        assert!(m.pairs.iter().any(|p| p.right.is_none()));
    }
}
