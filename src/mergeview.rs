//! M5 三路合并视图模型。
//!
//! 基于 [`crate::merge::compute_blocks`] 把三路归并结果展开为可渲染的行序列：
//! 每一行同时描述 base / left / right 三栏的单元格（含行内高亮），
//! 并保留块级信息（冲突块、解决选择）供保存合并结果。

use crate::merge::{compute_blocks, MergeBlock};
use crate::render::intra_line;
use crate::sideview::Cell;
use similar::Algorithm;

/// 块类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// 公共区：三侧一致
    Context,
    /// 只有左侧改动
    LeftOnly,
    /// 只有右侧改动
    RightOnly,
    /// 两侧做了相同改动
    Same,
    /// 两侧改动不同 → 冲突
    Conflict,
}

/// 冲突解决选择（仅 Conflict 块有效）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// 未解决
    Auto,
    /// 取左侧
    Left,
    /// 取右侧
    Right,
    /// 取 base
    Base,
    /// 采用左边然后右边（顺序合并，P37-1）
    LeftThenRight,
    /// 采用右边然后左边（顺序合并，P37-1）
    RightThenLeft,
}

/// 三路合并视图的一行（三栏对齐）
#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "legacy-egui"), allow(dead_code))]
pub struct MergeRow {
    pub base: Option<Cell>,
    pub left: Option<Cell>,
    pub right: Option<Cell>,
    pub kind: BlockKind,
    /// base 行号（1-based）
    pub base_no: Option<usize>,
    /// 是否属于冲突块（整行高亮 + 导航）
    pub in_conflict: bool,
}

/// 块级信息（渲染 + 保存共用）
#[derive(Debug, Clone)]
pub struct BlockInfo {
    pub kind: BlockKind,
    pub base: Vec<String>,
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub resolution: Resolution,
    pub forced_conflict: bool,
    /// P45-1：行级采用覆盖（Conflict 块逐行；None = 跟随块 resolution）
    pub line_res: Vec<Option<Resolution>>,
}

/// 三路合并视图
#[derive(Debug, Default)]
pub struct MergeView {
    pub rows: Vec<MergeRow>,
    pub blocks: Vec<BlockInfo>,
    /// 冲突块数
    pub conflicts: usize,
    /// 每个冲突块起始行索引（rows 内）
    pub conflict_rows: Vec<usize>,
    /// 每个冲突块在 blocks 中的索引（与 conflict_rows 一一对应）
    pub conflict_block_indices: Vec<usize>,
    /// 每个非 Context 块（LeftOnly/RightOnly/Same/Conflict）起始行索引（rows 内，P37-1b）
    pub diff_rows: Vec<usize>,
    /// 每个非 Context 块在 blocks 中的索引（与 diff_rows 一一对应，P37-1b）
    pub diff_block_indices: Vec<usize>,
}

/// 构建三路合并视图
pub fn build_merge_view(base: &str, left: &str, right: &str) -> MergeView {
    let base_lines: Vec<&str> = base.lines().collect();
    let left_lines: Vec<&str> = left.lines().collect();
    let right_lines: Vec<&str> = right.lines().collect();
    let mut view = MergeView::default();
    append_merge(&mut view, [&base_lines, &left_lines, &right_lines], 0);
    view
}

fn append_merge(view: &mut MergeView, lines: [&[&str]; 3], base_offset: usize) {
    let [base_lines, left_lines, right_lines] = lines;
    let blocks = compute_blocks(base_lines, left_lines, right_lines, Algorithm::Patience);
    for blk in &blocks {
        push_block(
            view,
            blk,
            base_lines,
            classify(blk, base_lines),
            base_offset,
        );
    }
}

fn push_block(
    view: &mut MergeView,
    block: &MergeBlock<'_>,
    base: &[&str],
    kind: BlockKind,
    base_offset: usize,
) {
    let first = view.rows.len();
    let index = view.blocks.len();
    if kind == BlockKind::Conflict {
        view.conflicts += 1;
        view.conflict_rows.push(first);
        view.conflict_block_indices.push(index);
    }
    if kind != BlockKind::Context {
        view.diff_rows.push(first);
        view.diff_block_indices.push(index);
    }
    expand_block(block, base, kind, view);
    for row in &mut view.rows[first..] {
        if let Some(n) = row.base_no.as_mut() {
            *n += base_offset;
        }
    }
    view.blocks.push(BlockInfo {
        kind,
        base: base[block.base.clone()]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        left: block.left.iter().map(|s| s.to_string()).collect(),
        right: block.right.iter().map(|s| s.to_string()).collect(),
        resolution: Resolution::Auto,
        forced_conflict: false,
        line_res: Vec::new(),
    });
}

#[cfg(not(feature = "legacy-egui"))]
pub fn build_two_way_merge(left: &str, right: &str) -> MergeView {
    let left: Vec<_> = left.lines().collect();
    let right: Vec<_> = right.lines().collect();
    aligned_two_way(&left, &right, None)
}

#[cfg(not(feature = "legacy-egui"))]
pub fn aligned_two_way(left: &[&str], right: &[&str], anchor: Option<[usize; 2]>) -> MergeView {
    let mut view = MergeView::default();
    if let Some([l, r]) = anchor {
        append_two_way(&mut view, &left[..l], &right[..r]);
        append_two_way(&mut view, &left[l..l + 1], &right[r..r + 1]);
        append_two_way(&mut view, &left[l + 1..], &right[r + 1..]);
    } else {
        append_two_way(&mut view, left, right);
    }
    view
}

#[cfg(not(feature = "legacy-egui"))]
fn append_two_way(view: &mut MergeView, left: &[&str], right: &[&str]) {
    for op in similar::capture_diff_slices(Algorithm::Patience, left, right) {
        let equal = op.tag() == similar::DiffTag::Equal;
        let block = MergeBlock {
            base: 0..0,
            left: left[op.old_range()].to_vec(),
            right: right[op.new_range()].to_vec(),
            conflict: !equal,
        };
        push_block(
            view,
            &block,
            &[],
            if equal {
                BlockKind::Context
            } else {
                BlockKind::Conflict
            },
            0,
        );
    }
}

#[cfg(not(feature = "legacy-egui"))]
pub fn aligned_merge(lines: [&[&str]; 3], anchor: Option<[usize; 3]>) -> MergeView {
    let mut view = MergeView::default();
    let len = lines.map(<[&str]>::len);
    if let Some(at) = anchor.filter(|p| (0..3).all(|i| p[i] < len[i])) {
        append_merge(&mut view, [0, 1, 2].map(|i| &lines[i][..at[i]]), 0);
        append_merge(
            &mut view,
            [0, 1, 2].map(|i| &lines[i][at[i]..at[i] + 1]),
            at[0],
        );
        append_merge(
            &mut view,
            [0, 1, 2].map(|i| &lines[i][at[i] + 1..]),
            at[0] + 1,
        );
    } else {
        append_merge(&mut view, lines, 0);
    }
    view
}

/// 判定块类型
fn classify(blk: &MergeBlock<'_>, base: &[&str]) -> BlockKind {
    let base_slice: Vec<&str> = base[blk.base.clone()].to_vec();
    if blk.conflict {
        BlockKind::Conflict
    } else if blk.left == blk.right {
        if blk.left == base_slice {
            BlockKind::Context
        } else {
            BlockKind::Same
        }
    } else if blk.left == base_slice {
        BlockKind::RightOnly
    } else {
        BlockKind::LeftOnly
    }
}

/// 把块展开为对齐行（行数 = 三侧最大值，不足留空）
fn expand_block(blk: &MergeBlock<'_>, base: &[&str], kind: BlockKind, view: &mut MergeView) {
    let base_len = blk.base.end - blk.base.start;
    let n = base_len.max(blk.left.len()).max(blk.right.len());
    for i in 0..n {
        // 该行是否有 base 行（i 落在 base 区间内）
        let base_line = (i < base_len).then(|| base[blk.base.start + i]);
        let base_cell = base_line.map(|s| highlight_base(s, blk, i, kind));
        let left_cell = blk
            .left
            .get(i)
            .map(|s| highlight_left(s, base, blk, i, kind));
        let right_cell = blk
            .right
            .get(i)
            .map(|s| highlight_right(s, base, blk, i, kind));
        let base_no = base_line.map(|_| blk.base.start + i + 1);
        view.rows.push(MergeRow {
            base: base_cell,
            left: left_cell,
            right: right_cell,
            kind,
            base_no,
            in_conflict: kind == BlockKind::Conflict,
        });
    }
}

fn cell_with_segments(text: &str, segs: Option<Vec<(String, bool)>>) -> Cell {
    match segs {
        Some(s) => Cell {
            text: text.to_string(),
            segments: s,
        },
        None => Cell {
            text: text.to_string(),
            segments: vec![(text.to_string(), false)],
        },
    }
}

/// base 栏：上下文/单侧改动时无高亮；冲突时对 base 与两侧的交集不做标记
fn highlight_base(s: &str, blk: &MergeBlock<'_>, i: usize, kind: BlockKind) -> Cell {
    match kind {
        BlockKind::LeftOnly => cell_with_segments(s, None),
        BlockKind::RightOnly => cell_with_segments(s, None),
        BlockKind::Same => cell_with_segments(s, None),
        BlockKind::Context => cell_with_segments(s, None),
        BlockKind::Conflict => {
            // base 与 left、right 分别做字符级 diff，标记共同变更段
            let segs = match (blk.left.get(i), blk.right.get(i)) {
                (Some(l), Some(r)) => {
                    let (sl, _) = intra_line(s, l);
                    let (sr, _) = intra_line(s, r);
                    // 合并两侧标记：base 中任一侧变更即标记
                    let mut merged: Vec<(String, bool)> = Vec::new();
                    for (a, b) in sl.iter().zip(sr.iter()) {
                        merged.push((a.0.clone(), a.1 || b.1));
                    }
                    Some(merged)
                }
                _ => None,
            };
            cell_with_segments(s, segs)
        }
    }
}

fn highlight_left(s: &str, base: &[&str], blk: &MergeBlock<'_>, i: usize, kind: BlockKind) -> Cell {
    match kind {
        BlockKind::LeftOnly | BlockKind::Conflict => {
            let base_len = blk.base.end - blk.base.start;
            let segs = (i < base_len).then(|| intra_line(base[blk.base.start + i], s).1);
            cell_with_segments(s, segs)
        }
        _ => cell_with_segments(s, None),
    }
}

fn highlight_right(
    s: &str,
    base: &[&str],
    blk: &MergeBlock<'_>,
    i: usize,
    kind: BlockKind,
) -> Cell {
    match kind {
        BlockKind::RightOnly | BlockKind::Conflict => {
            let base_len = blk.base.end - blk.base.start;
            let segs = (i < base_len).then(|| intra_line(base[blk.base.start + i], s).1);
            cell_with_segments(s, segs)
        }
        _ => cell_with_segments(s, None),
    }
}

/// 按当前解决选择生成合并输出文本。
///
/// 未解决的冲突块输出 git 风格冲突标记（与 CLI merge 语义一致），
/// 标签由调用方提供（GUI 中为 BASE/LEFT/RIGHT 文件名）。
pub fn render_merged(view: &MergeView, label_l: &str, label_r: &str) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    let mut unresolved = 0usize;
    for blk in &view.blocks {
        let default = match if blk.forced_conflict {
            BlockKind::Conflict
        } else {
            blk.kind
        } {
            BlockKind::Context => Resolution::Base,
            BlockKind::LeftOnly | BlockKind::Same => Resolution::Left,
            BlockKind::RightOnly => Resolution::Right,
            BlockKind::Conflict => Resolution::Auto,
        };
        match blk.kind {
            kind if kind == BlockKind::Conflict
                || blk.forced_conflict
                || blk.resolution != Resolution::Auto
                || !blk.line_res.is_empty() =>
            {
                let selected = if blk.resolution == Resolution::Auto {
                    default
                } else {
                    blk.resolution
                };
                // P45-1：行级采用覆盖（逐行）；未设置行跟随块 resolution
                if blk.line_res.is_empty() {
                    match selected {
                        Resolution::Left => out.extend(blk.left.iter().cloned()),
                        Resolution::Right => out.extend(blk.right.iter().cloned()),
                        Resolution::Base => out.extend(blk.base.iter().cloned()),
                        Resolution::LeftThenRight => {
                            out.extend(blk.left.iter().cloned());
                            out.extend(blk.right.iter().cloned());
                        }
                        Resolution::RightThenLeft => {
                            out.extend(blk.right.iter().cloned());
                            out.extend(blk.left.iter().cloned());
                        }
                        Resolution::Auto => {
                            unresolved += 1;
                            out.push(format!("<<<<<<< {label_l}"));
                            out.extend(blk.left.iter().cloned());
                            out.push("=======".to_string());
                            out.extend(blk.right.iter().cloned());
                            out.push(format!(">>>>>>> {label_r}"));
                        }
                    }
                } else {
                    let count = blk.left.len().max(blk.right.len()).max(blk.base.len());
                    let resolution = |i| {
                        blk.line_res
                            .get(i)
                            .copied()
                            .flatten()
                            .filter(|r| *r != Resolution::Auto)
                            .unwrap_or(selected)
                    };
                    let mut i = 0;
                    let mut has_unresolved = false;
                    while i < count {
                        let res = resolution(i);
                        if res == Resolution::Auto {
                            has_unresolved = true;
                            let start = i;
                            while i < count && resolution(i) == Resolution::Auto {
                                i += 1;
                            }
                            out.push(format!("<<<<<<< {label_l}"));
                            out.extend(blk.left.iter().take(i).skip(start).cloned());
                            out.push("=======".into());
                            out.extend(blk.right.iter().take(i).skip(start).cloned());
                            out.push(format!(">>>>>>> {label_r}"));
                            continue;
                        }
                        let left = blk.left.get(i).cloned();
                        let right = blk.right.get(i).cloned();
                        match res {
                            Resolution::Left => out.extend(left),
                            Resolution::Right => out.extend(right),
                            Resolution::Base => out.extend(blk.base.get(i).cloned()),
                            Resolution::LeftThenRight => {
                                out.extend(left);
                                out.extend(right);
                            }
                            Resolution::RightThenLeft => {
                                out.extend(right);
                                out.extend(left);
                            }
                            Resolution::Auto => unreachable!(),
                        }
                        i += 1;
                    }
                    unresolved += usize::from(has_unresolved);
                }
            }
            BlockKind::LeftOnly | BlockKind::Same => out.extend(blk.left.iter().cloned()),
            BlockKind::RightOnly => out.extend(blk.right.iter().cloned()),
            BlockKind::Context => out.extend(blk.left.iter().cloned()),
            BlockKind::Conflict => unreachable!(),
        }
    }
    (out, unresolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_changes_all_context() {
        let v = build_merge_view("a\nb\nc\n", "a\nb\nc\n", "a\nb\nc\n");
        assert_eq!(v.conflicts, 0);
        assert_eq!(v.rows.len(), 3);
        assert!(v.rows.iter().all(|r| r.kind == BlockKind::Context));
        assert!(v.blocks.iter().all(|b| b.kind == BlockKind::Context));
    }

    #[test]
    fn single_side_changes_classified() {
        // 左侧改第 1 行，右侧改第 3 行 → LeftOnly + RightOnly
        let v = build_merge_view(
            "l1\nl2\nl3\nl4\nl5\n",
            "L1\nl2\nl3\nl4\nl5\n",
            "l1\nl2\nl3\nl4\nR5\n",
        );
        assert_eq!(v.conflicts, 0);
        let kinds: Vec<BlockKind> = v.blocks.iter().map(|b| b.kind).collect();
        assert!(kinds.contains(&BlockKind::LeftOnly));
        assert!(kinds.contains(&BlockKind::RightOnly));
        assert!(kinds.contains(&BlockKind::Context));
    }

    #[test]
    fn same_change_no_conflict() {
        let v = build_merge_view("l1\nX\nl3\n", "l1\nZ\nl3\n", "l1\nZ\nl3\n");
        assert_eq!(v.conflicts, 0);
        assert!(v.blocks.iter().any(|b| b.kind == BlockKind::Same));
    }

    #[test]
    fn conflicting_changes_detected() {
        let v = build_merge_view("l1\nX\nl3\n", "l1\nL\nl3\n", "l1\nR\nl3\n");
        assert_eq!(v.conflicts, 1);
        assert_eq!(v.conflict_rows, vec![1]); // 冲突块从第 2 行（索引 1）开始
        assert!(v.rows[1].in_conflict);
        assert_eq!(v.rows[1].base_no, Some(2));
        assert_eq!(v.rows[1].left.as_ref().unwrap().text, "L");
        assert_eq!(v.rows[1].right.as_ref().unwrap().text, "R");
        // base 栏无行号错位
        assert_eq!(v.rows[2].base_no, Some(3));
    }

    #[test]
    fn insert_only_block() {
        let v = build_merge_view("a\nb\n", "a\nIA\nb\n", "a\nb\n");
        assert_eq!(v.conflicts, 0);
        let kinds: Vec<BlockKind> = v.blocks.iter().map(|b| b.kind).collect();
        assert!(kinds.contains(&BlockKind::LeftOnly));
        // 插入行：base 为空、left 有内容
        let insert_row = v
            .rows
            .iter()
            .find(|r| r.left.is_some() && r.base.is_none())
            .unwrap();
        assert_eq!(insert_row.left.as_ref().unwrap().text, "IA");
        assert_eq!(insert_row.kind, BlockKind::LeftOnly);
    }

    #[test]
    fn line_numbers_track_base() {
        let v = build_merge_view(
            "l1\nl2\nl3\nl4\nl5\n",
            "l1\nX\nl3\nl4\nl5\n",
            "l1\nl2\nl3\nY\nl5\n",
        );
        let numbers: Vec<Option<usize>> = v.rows.iter().map(|r| r.base_no).collect();
        assert_eq!(numbers, vec![Some(1), Some(2), Some(3), Some(4), Some(5)]);
    }

    #[test]
    fn render_merged_unresolved_emits_markers() {
        let v = build_merge_view("l1\nX\nl3\n", "l1\nL\nl3\n", "l1\nR\nl3\n");
        let (out, unresolved) = render_merged(&v, "LEFT", "RIGHT");
        assert_eq!(unresolved, 1);
        assert_eq!(
            out,
            vec![
                "l1",
                "<<<<<<< LEFT",
                "L",
                "=======",
                "R",
                ">>>>>>> RIGHT",
                "l3"
            ]
        );
    }

    #[test]
    fn render_merged_resolved_take_left() {
        let mut v = build_merge_view("l1\nX\nl3\n", "l1\nL\nl3\n", "l1\nR\nl3\n");
        v.blocks[1].resolution = Resolution::Left;
        let (out, unresolved) = render_merged(&v, "LEFT", "RIGHT");
        assert_eq!(unresolved, 0);
        assert_eq!(out, vec!["l1", "L", "l3"]);
    }

    #[test]
    fn render_merged_resolved_take_right() {
        let mut v = build_merge_view("l1\nX\nl3\n", "l1\nL\nl3\n", "l1\nR\nl3\n");
        v.blocks[1].resolution = Resolution::Right;
        let (out, unresolved) = render_merged(&v, "LEFT", "RIGHT");
        assert_eq!(unresolved, 0);
        assert_eq!(out, vec!["l1", "R", "l3"]);
    }

    #[test]
    fn render_merged_resolved_take_base() {
        let mut v = build_merge_view("l1\nX\nl3\n", "l1\nL\nl3\n", "l1\nR\nl3\n");
        v.blocks[1].resolution = Resolution::Base;
        let (out, _) = render_merged(&v, "LEFT", "RIGHT");
        assert_eq!(out, vec!["l1", "X", "l3"]);
    }

    #[test]
    fn render_merged_resolved_take_left_then_right() {
        // 两侧都新增了行：顺序合并 = 左行在前、右行在后
        let mut v = build_merge_view("l1\nl3\n", "l1\nL2\nl3\n", "l1\nR2\nl3\n");
        v.blocks[1].resolution = Resolution::LeftThenRight;
        let (out, unresolved) = render_merged(&v, "LEFT", "RIGHT");
        assert_eq!(unresolved, 0);
        assert_eq!(out, vec!["l1", "L2", "R2", "l3"]);
    }

    #[test]
    fn render_merged_resolved_take_right_then_left() {
        let mut v = build_merge_view("l1\nl3\n", "l1\nL2\nl3\n", "l1\nR2\nl3\n");
        v.blocks[1].resolution = Resolution::RightThenLeft;
        let (out, unresolved) = render_merged(&v, "LEFT", "RIGHT");
        assert_eq!(unresolved, 0);
        assert_eq!(out, vec!["l1", "R2", "L2", "l3"]);
    }

    #[test]
    fn render_merged_mixed_blocks() {
        let v = build_merge_view(
            "l1\nl2\nl3\nl4\nl5\n",
            "L1\nl2\nl3\nl4\nl5\n",
            "l1\nl2\nl3\nl4\nR5\n",
        );
        let (out, unresolved) = render_merged(&v, "LEFT", "RIGHT");
        assert_eq!(unresolved, 0);
        assert_eq!(out, vec!["L1", "l2", "l3", "l4", "R5"]);
    }

    #[test]
    fn render_merged_unresolved_line_follows_block_resolution() {
        // 冲突块：第 1 行行级取右，第 2 行未解决；块 resolution=Right
        // → 未解决行应跟随块 resolution 取右（回归：此前恒取左）
        let mut v = build_merge_view("b1\nb2\n", "L1\nL2\n", "R1\nR2\n");
        assert_eq!(v.conflicts, 1);
        let bi = v.conflict_block_indices[0];
        v.blocks[bi].resolution = Resolution::Right;
        v.blocks[bi].line_res = vec![Some(Resolution::Right), None];
        let (out, unresolved) = render_merged(&v, "LEFT", "RIGHT");
        assert_eq!(unresolved, 0);
        assert_eq!(out, vec!["R1", "R2"], "未解决行应跟随块级取右");

        // 块 resolution=Base 时同样跟随
        let mut v2 = build_merge_view("b1\nb2\n", "L1\nL2\n", "R1\nR2\n");
        let bi2 = v2.conflict_block_indices[0];
        v2.blocks[bi2].resolution = Resolution::Base;
        v2.blocks[bi2].line_res = vec![Some(Resolution::Left), None];
        let (out2, _) = render_merged(&v2, "LEFT", "RIGHT");
        assert_eq!(out2, vec!["L1", "b2"], "未解决行应跟随块级取 base");
    }

    #[test]
    fn partial_resolution_keeps_unresolved_markers_and_unlisted_lines() {
        let mut view = build_merge_view("b1\nb2\nb3\n", "L1\nL2\nL3\n", "R1\nR2\nR3\n");
        let block = view.conflict_block_indices[0];
        view.blocks[block].line_res = vec![Some(Resolution::Right)];
        let (lines, unresolved) = render_merged(&view, "LEFT", "RIGHT");
        assert_eq!(unresolved, 1);
        assert_eq!(
            lines,
            [
                "R1",
                "<<<<<<< LEFT",
                "L2",
                "L3",
                "=======",
                "R2",
                "R3",
                ">>>>>>> RIGHT"
            ]
        );

        view.blocks[block].resolution = Resolution::LeftThenRight;
        assert_eq!(
            render_merged(&view, "LEFT", "RIGHT"),
            (
                vec!["R1", "L2", "R2", "L3", "R3"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                0
            )
        );
        view.blocks[block].line_res = vec![Some(Resolution::RightThenLeft)];
        assert_eq!(
            render_merged(&view, "LEFT", "RIGHT").0,
            ["R1", "L1", "L2", "R2", "L3", "R3"]
        );
    }

    #[test]
    fn conflict_rows_highlighted_cells_have_segments() {
        let v = build_merge_view("foo bar\n", "foo baz\n", "foo qux\n");
        assert_eq!(v.conflicts, 1);
        let row = &v.rows[0];
        // left/right 均有行内高亮分段
        let lj: String = row
            .left
            .as_ref()
            .unwrap()
            .segments
            .iter()
            .map(|(s, _)| s.as_str())
            .collect();
        let rj: String = row
            .right
            .as_ref()
            .unwrap()
            .segments
            .iter()
            .map(|(s, _)| s.as_str())
            .collect();
        assert_eq!(lj, "foo baz");
        assert_eq!(rj, "foo qux");
        assert!(row.left.as_ref().unwrap().segments.iter().any(|(_, c)| *c));
    }

    #[test]
    fn empty_files_no_rows() {
        let v = build_merge_view("", "", "");
        assert_eq!(v.conflicts, 0);
        assert!(v.rows.is_empty());
    }

    #[test]
    fn conflict_block_indices_match_rows() {
        // 构造两个冲突块 + 中间的公共区，验证 conflict_rows 与 blocks 下标一一对应
        let base = "l1\nX2\nl3\nl4\nX5\nl6\n";
        let left = "l1\nL2\nl3\nl4\nL5\nl6\n";
        let right = "l1\nR2\nl3\nl4\nR5\nl6\n";
        let v = build_merge_view(base, left, right);
        assert_eq!(v.conflicts, 2);
        assert_eq!(v.conflict_rows.len(), 2);
        assert_eq!(v.conflict_block_indices.len(), 2);
        // 每个 conflict_block_indices 指向 blocks 中 kind==Conflict 的块
        for &bi in &v.conflict_block_indices {
            assert_eq!(v.blocks[bi].kind, BlockKind::Conflict);
        }
        // 不同冲突块索引不重复
        assert_ne!(v.conflict_block_indices[0], v.conflict_block_indices[1]);
    }

    #[test]
    fn conflict_block_indices_resolve_blocks() {
        // 用 conflict_rows 找到的起始行必须落在对应冲突块的 rows 区间内
        let base = "a\nX\nb\n";
        let left = "a\nL\nb\n";
        let right = "a\nR\nb\n";
        let v = build_merge_view(base, left, right);
        assert_eq!(v.conflicts, 1);
        let row = v.conflict_rows[0];
        let bi = v.conflict_block_indices[0];
        // 该行属于冲突块（in_conflict 标记一致）
        assert!(v.rows[row].in_conflict);
        assert_eq!(v.blocks[bi].kind, BlockKind::Conflict);
    }

    #[test]
    fn diff_rows_cover_all_non_context_blocks() {
        // P37-1b：LeftOnly + RightOnly + Conflict 都应进入 diff_rows（间隔远避免块合并）
        let v = build_merge_view(
            "l1\nl2\nl3\nl4\nl5\nl6\n",
            "L1\nl2\nl3\nl4\nl5\nL6\n",
            "l1\nl2\nl3\nR4\nl5\nR6\n",
        );
        // 第 1 行左改 → LeftOnly；第 4 行右改 → RightOnly；第 6 行两侧不同改动 → Conflict
        assert!(
            v.diff_rows.len() >= 3,
            "应覆盖所有非 Context 块: {}",
            v.diff_rows.len()
        );
        for &bi in &v.diff_block_indices {
            assert_ne!(v.blocks[bi].kind, BlockKind::Context);
        }
        // diff_block_indices 与 diff_rows 一一对应，且均落在 rows 范围内
        for (&row, &bi) in v.diff_rows.iter().zip(v.diff_block_indices.iter()) {
            assert!(row < v.rows.len());
            assert!(bi < v.blocks.len());
        }
    }

    #[test]
    fn diff_rows_include_same_change() {
        // P37-1b：Same（两侧相同改动）也是差异，应进 diff_rows
        let v = build_merge_view("l1\nX\nl3\n", "l1\nZ\nl3\n", "l1\nZ\nl3\n");
        assert_eq!(v.conflicts, 0);
        assert!(
            v.blocks.iter().any(|b| b.kind == BlockKind::Same),
            "前置：应有 Same 块"
        );
        assert!(
            !v.diff_rows.is_empty(),
            "Same 块应计入 diff_rows: {}",
            v.diff_rows.len()
        );
        assert_eq!(
            v.blocks[v.diff_block_indices[0]].kind,
            BlockKind::Same,
            "第一个差异块应为 Same"
        );
    }
}
