//! Line alignment, byte ranges and edits are independent of the GPUI display map.
use super::importance::{self, Importance};
use crate::{
    diff::normalize_line,
    encoding::{self, TextFile},
    sideview::ViewOptions,
};
use anyhow::{ensure, Result};
pub use similar::DiffTag as Tag;
use std::{ops::Range, path::Path};

#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub left: Option<usize>,
    pub right: Option<usize>,
}
#[derive(Debug)]
pub struct Block {
    pub row: usize,
    pub lines: [Range<usize>; 2],
    pub bytes: [Range<usize>; 2],
}
pub struct Model {
    pub text: [String; 2],
    pub pairs: Vec<Pair>,
    pub tags: [Vec<Tag>; 2],
    pub changes: Vec<Block>,
    pub counts: [usize; 3],
    pub highlights: [Vec<Range<usize>>; 2],
    pub unimportant: [Vec<bool>; 2],
    pub unimportant_highlights: [Vec<Range<usize>>; 2],
    pub hide_unimportant: bool,
}

#[cfg(test)]
pub fn compare(text: [String; 2], opts: &ViewOptions) -> Result<Model> {
    compare_aligned(text, opts, &[], &[], &Importance::default(), [""; 2])
}

pub fn compare_aligned(
    text: [String; 2],
    opts: &ViewOptions,
    anchors: &[[usize; 2]],
    replacements: &[[String; 2]],
    importance: &Importance,
    paths: [&str; 2],
) -> Result<Model> {
    let patterns = opts
        .ignore_lines
        .iter()
        .map(|s| regex::Regex::new(s))
        .collect::<Result<Vec<_>, _>>()?;
    let lines = text
        .each_ref()
        .map(|s| s.split_inclusive('\n').collect::<Vec<_>>());
    let [left, right] = importance.format_patterns.each_ref().map(|format| {
        format
            .iter()
            .chain([&importance.pattern])
            .filter(|pattern| !pattern.is_empty())
            .map(|pattern| regex::Regex::new(pattern))
            .collect::<Result<Vec<_>, _>>()
    });
    let patterns_by_side = [left?, right?];
    let projected =
        (importance.comments || patterns_by_side.iter().any(|p| !p.is_empty())).then(|| {
            [0, 1].map(|side| {
                importance::project(
                    &lines[side],
                    paths[side],
                    importance.comments,
                    &patterns_by_side[side],
                )
            })
        });
    let comparison_line = |side: usize, row: usize| {
        let text = lines[side][row];
        projected.as_ref().map_or_else(
            || text.strip_suffix('\n').unwrap_or(text),
            |p| p[side][row].comparison.as_ref(),
        )
    };
    let keys = [0, 1].map(|side| {
        lines[side]
            .iter()
            .enumerate()
            .map(|(row, v)| {
                let mut comparison = std::borrow::Cow::Borrowed(comparison_line(side, row));
                if side == 0 {
                    for [from, to] in replacements {
                        if !from.is_empty() && comparison.contains(from.as_str()) {
                            comparison =
                                std::borrow::Cow::Owned(comparison.replace(from.as_str(), to));
                        }
                    }
                }
                (
                    normalize_line(
                        &comparison,
                        opts.ignore_whitespace,
                        opts.ignore_trailing,
                        opts.ignore_case,
                        opts.ignore_crlf,
                        &patterns,
                    ),
                    v.ends_with('\n'),
                )
            })
            .collect::<Vec<_>>()
    });
    let offsets = lines.each_ref().map(|ls| {
        let mut bytes = vec![0];
        for line in ls {
            bytes.push(bytes.last().unwrap() + line.len());
        }
        bytes
    });
    let mut tags = lines.each_ref().map(|ls| vec![Tag::Equal; ls.len()]);
    let mut unimportant = lines.each_ref().map(|ls| vec![false; ls.len()]);
    let mut unimportant_highlights: [Vec<Range<usize>>; 2] = Default::default();
    let mut highlights: [Vec<Range<usize>>; 2] = Default::default();
    let mut counts = [0; 3];
    let mut pairs = vec![];
    let mut changes = vec![];
    let mut ops = Vec::new();
    let mut start = [0, 0];
    for end in anchors
        .iter()
        .copied()
        .chain(std::iter::once([keys[0].len(), keys[1].len()]))
    {
        if end
            .iter()
            .enumerate()
            .any(|(i, &end)| end < start[i] || end > keys[i].len())
        {
            continue;
        }
        for op in similar::capture_diff_slices(
            similar::Algorithm::Patience,
            &keys[0][start[0]..end[0]],
            &keys[1][start[1]..end[1]],
        ) {
            let shift = |r: Range<usize>, i: usize| r.start + start[i]..r.end + start[i];
            ops.push((
                op.tag(),
                [shift(op.old_range(), 0), shift(op.new_range(), 1)],
            ));
        }
        if end[0] < keys[0].len() && end[1] < keys[1].len() {
            let tag = if keys[0][end[0]] == keys[1][end[1]] {
                Tag::Equal
            } else {
                Tag::Replace
            };
            ops.push((tag, [end[0]..end[0] + 1, end[1]..end[1] + 1]));
        }
        start = end.map(|i| i.saturating_add(1));
    }
    for (tag, ranges) in ops {
        if tag != Tag::Equal {
            let bytes = [0, 1].map(|s| offsets[s][ranges[s].start]..offsets[s][ranges[s].end]);
            changes.push(Block {
                row: pairs.len(),
                lines: ranges.clone(),
                bytes,
            });
        }
        for s in 0..2 {
            tags[s][ranges[s].clone()].fill(tag);
        }
        for i in 0..ranges[0].len().max(ranges[1].len()) {
            let [left, right] = ranges
                .each_ref()
                .map(|r| (i < r.len()).then_some(r.start + i));
            pairs.push(Pair { left, right });
            if let (Some(projection), Some(l), Some(r)) = (&projected, left, right) {
                let [left_ranges, right_ranges] = [
                    projection[0][l].ignored_ranges(),
                    projection[1][r].ignored_ranges(),
                ];
                let left_ignored = left_ranges.iter().map(|range| &lines[0][l][range.clone()]);
                let right_ignored = right_ranges.iter().map(|range| &lines[1][r][range.clone()]);
                if left_ignored.ne(right_ignored) {
                    for (side, line, ranges) in [(0, l, left_ranges), (1, r, right_ranges)] {
                        unimportant[side][line] = true;
                        let start = offsets[side][line];
                        unimportant_highlights[side].extend(
                            ranges
                                .iter()
                                .map(|range| start + range.start..start + range.end),
                        );
                    }
                }
            }
            if tag == Tag::Equal {
                continue;
            }
            match (left, right) {
                (Some(l), None) => {
                    counts[0] += 1;
                    tags[0][l] = Tag::Delete
                }
                (None, Some(r)) => {
                    counts[1] += 1;
                    tags[1][r] = Tag::Insert
                }
                _ => counts[2] += 1,
            }
            if tag != Tag::Replace {
                continue;
            }
            if let (Some(l), Some(r)) = (left, right) {
                let a = comparison_line(0, l).trim_end_matches('\r');
                let b = comparison_line(1, r).trim_end_matches('\r');
                // Bound character diff work for minified and generated files.
                if a.len() + b.len() > 4096 {
                    continue;
                }
                let (x, y) = crate::render::intra_line(a, b);
                for (side, line, segments) in [(0, l, x), (1, r, y)] {
                    let mut pos = 0;
                    let start = offsets[side][line];
                    for (segment, changed) in segments {
                        let end = pos + segment.len();
                        if changed {
                            let mut add = |range: Range<usize>| {
                                let range = start + range.start..start + range.end;
                                let spans = &mut highlights[side];
                                if let Some(last) =
                                    spans.last_mut().filter(|v| v.end == range.start)
                                {
                                    last.end = range.end;
                                } else {
                                    spans.push(range);
                                }
                            };
                            if let Some(projected) = &projected {
                                projected[side][line].source_ranges(pos..end).for_each(add);
                            } else {
                                add(pos..end);
                            }
                        }
                        pos = end;
                    }
                }
            }
        }
    }
    Ok(Model {
        text,
        pairs,
        counts,
        tags,
        changes,
        highlights,
        unimportant,
        unimportant_highlights,
        hide_unimportant: importance.hide,
    })
}

impl Model {
    /// A context row between edits must never resolve to the previous edit.
    pub fn block_at(&self, row: usize) -> Option<usize> {
        let i = self
            .changes
            .partition_point(|b| b.row <= row)
            .checked_sub(1)?;
        let b = &self.changes[i];
        (row - b.row < b.lines[0].len().max(b.lines[1].len())).then_some(i)
    }

    /// Expand both ends of each change, clipping and coalescing overlapping ranges.
    pub fn changed_rows(&self, context: usize) -> Vec<usize> {
        let mut rows = Vec::new();
        let mut end = 0;
        for b in &self.changes {
            let start = b.row.saturating_sub(context).max(end);
            end = (b.row + b.lines[0].len().max(b.lines[1].len()))
                .saturating_add(context)
                .min(self.pairs.len());
            rows.extend(start..end);
        }
        rows
    }

    pub fn transfer(&self, index: usize, to: usize) -> (Range<usize>, String) {
        let block = &self.changes[index];
        let from = 1 - to;
        let range = block.bytes[to].clone();
        // Copy the exact source range so a change consisting only of CR/LF
        // can be resolved too, without rewriting unrelated destination bytes.
        let replacement = self.text[from][block.bytes[from].clone()].to_owned();
        (range, replacement)
    }
}

pub struct Source {
    pub file: TextFile,
    pub digest: Option<blake3::Hash>,
    pub writable: bool,
    pub conversion: Option<Box<super::file_formats::FileFormat>>,
}
impl Source {
    pub fn read(path: &str) -> Result<Self> {
        if path.is_empty() {
            return Ok(Self::blank());
        }
        encoding::check_size(path)?;
        let data = std::fs::read(path)?;
        Ok(Self::decode(&data))
    }
    pub fn decode(data: &[u8]) -> Self {
        let file = encoding::decode(data);
        let writable = !file.is_binary && encoding::encode_back(&file, &file.text) == data;
        Self {
            file,
            digest: Some(blake3::hash(data)),
            writable,
            conversion: None,
        }
    }
    pub fn blank() -> Self {
        Self {
            file: encoding::decode(&[]),
            digest: None,
            writable: true,
            conversion: None,
        }
    }
    pub fn save(
        &mut self,
        path: &Path,
        text: String,
        original: bool,
        protection: &crate::vfs::Protection,
    ) -> Result<()> {
        if original {
            ensure!(self.writable, "源文件不能无损回写，请另存为");
            ensure!(
                Some(blake3::hash(&std::fs::read(path)?)) == self.digest,
                "磁盘文件已改变，请另存为"
            );
        }
        let bytes = self.encode(&text)?;
        protection.backup(path)?;
        std::fs::write(path, &bytes)?;
        self.file.text = text;
        self.digest = Some(blake3::hash(&bytes));
        self.writable = true;
        self.conversion = None;
        Ok(())
    }
    pub fn encode(&self, text: &str) -> Result<Vec<u8>> {
        if let encoding::EncodingKind::Other(enc) = self.file.encoding {
            ensure!(!enc.encode(text).2, "当前编码无法表示修改后的字符");
        }
        Ok(encoding::encode_back(&self.file, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transfer_both_directions() {
        for (a, b) in [
            ("a\nb\nc\n", "a\nc\n"),
            ("", "中文🦀"),
            ("abc", "abc\n"),
            ("a\nb\n", "a\r\nb\r\n"),
            ("a\n", "a\nb"),
            ("一\n二\n", "三\n"),
        ] {
            let m = compare([a.into(), b.into()], &Default::default()).unwrap();
            for to in 0..2 {
                let mut dest = m.text[to].clone();
                let (r, v) = m.transfer(0, to);
                dest.replace_range(r, &v);
                assert_eq!(dest, m.text[1 - to]);
            }
        }
    }
    #[test]
    fn rules_and_bytes() {
        let mut opts = ViewOptions {
            ignore_case: true,
            ignore_crlf: true,
            ..Default::default()
        };
        let m = compare(["A\r\n文甲".into(), "a\n文乙".into()], &opts).unwrap();
        assert_eq!(m.changes.len(), 1);
        assert_eq!(&m.text[0][m.highlights[0][0].clone()], "甲");
        opts.ignore_lines.push("[".into());
        assert!(compare(m.text, &opts).is_err());
    }
    #[test]
    fn save_rejects_external_edits() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f");
        std::fs::write(&p, b"\xef\xbb\xbfabc").unwrap();
        let mut src = Source::read(p.to_str().unwrap()).unwrap();
        src.save(&p, "def".into(), true, &Default::default())
            .unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"\xef\xbb\xbfdef");
        std::fs::write(&p, "external").unwrap();
        assert!(src
            .save(&p, "oops".into(), true, &Default::default())
            .is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"external");
    }
}
