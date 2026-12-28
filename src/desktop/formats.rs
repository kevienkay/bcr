use super::{
    engine::{Source, Tag},
    grid::{image_asset, Row},
    *,
};
use crate::{
    csvcmp::{self, RowStatus, Table},
    hexview, imgcmp,
};
use anyhow::{ensure, Context as _, Result};
use std::{
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Sheet {
    pub indices: [Option<usize>; 2],
    pub label: String,
    pub changed: bool,
}

pub struct TableFiles {
    pub sheets: Vec<Sheet>,
    pub initial_parts: [usize; 2],
    pub sources: [Source; 2],
    pub tables: [Table; 2],
    pub aligned: Vec<csvcmp::AlignedRow>,
    pub delimiters: [char; 2],
    pub hide_equal_columns: bool,
    pub anchors: Vec<[usize; 2]>,
    columns: Vec<[Option<usize>; 2]>,
    header_changes: std::collections::BTreeSet<usize>,
    pub parts: [Vec<(String, Table)>; 2],
    saved: [blake3::Hash; 2],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct TableRules {
    pub by_name: bool,
    pub mapping: Vec<[String; 2]>,
    pub ignored: Vec<String>,
    pub tolerance: Option<f64>,
    pub date_tolerance_seconds: Option<u64>,
}

impl TableFiles {
    pub fn load(s: &Spec) -> Result<Self> {
        let [a, b] = s.paths().map(|path| match super::table_import::kind(path) {
            Some(kind) => Ok((Source::blank(), super::table_import::load(path, kind)?)),
            None => {
                let source = Source::read(path)?;
                ensure!(!source.file.is_binary, "非文本表格");
                Ok((source, Vec::new()))
            }
        });
        let [(a_source, a_parts), (b_source, b_parts)] = [a?, b?];
        let sources = [a_source, b_source];
        let parts = [a_parts, b_parts];
        let delimiters = s.paths().map(|v| if ext(v) == "tsv" { '\t' } else { ',' });
        let mut initial_parts = [0, 1].map(|side| {
            if s.table_parts[side] < parts[side].len() {
                s.table_parts[side]
            } else {
                0
            }
        });
        if !s.manual_parts && initial_parts == [0, 0] && !s.missing_part.contains(&true) {
            if let Some((name, _)) = parts[0].first() {
                initial_parts[1] = parts[1].iter().position(|(n, _)| n == name).unwrap_or(0);
            }
        }
        let tables = [0, 1].map(|side| {
            if s.missing_part[side] && !parts[side].is_empty() {
                return Table::new("", ',', false);
            }
            if let Some((_, part)) = parts[side]
                .get(initial_parts[side])
                .or_else(|| parts[side].first())
            {
                part.clone()
            } else {
                Table::new(&sources[side].file.text, delimiters[side], false)
            }
        });
        let saved = [0, 1].map(|side| {
            blake3::hash(csvcmp::serialize_csv(&tables[side], delimiters[side]).as_bytes())
        });
        Ok(Self {
            sheets: Vec::new(),
            initial_parts,
            sources,
            tables,
            aligned: vec![],
            delimiters,
            hide_equal_columns: false,
            anchors: vec![],
            columns: vec![],
            header_changes: Default::default(),
            parts,
            saved,
        })
    }

    pub fn read_only(&self) -> bool {
        self.parts.iter().any(|parts| !parts.is_empty())
    }

    pub fn select_part(&mut self, side: usize, index: usize) -> Result<()> {
        let Some((_, table)) = self.parts[side].get(index) else {
            anyhow::bail!("工作表或 HTML 表格不存在")
        };
        self.tables[side] = table.clone();
        self.anchors.clear();
        Ok(())
    }
    // Pair by name and occurrence, so reordered sheets and repeated HTML captions
    // never displace unrelated sheets.
    pub fn compare_sheets(&mut self, key: Option<&str>, rules: &TableRules) {
        use std::collections::{BTreeMap, VecDeque};
        if self.parts.iter().any(Vec::is_empty) {
            return;
        }
        let mut right = BTreeMap::<&str, VecDeque<usize>>::new();
        for (i, (name, _)) in self.parts[1].iter().enumerate() {
            right.entry(name).or_default().push_back(i);
        }
        let mut pairs = Vec::new();
        for (i, (name, _)) in self.parts[0].iter().enumerate() {
            let other = right.get_mut(name.as_str()).and_then(VecDeque::pop_front);
            pairs.push(([Some(i), other], name.clone()));
        }
        let mut extra = right.into_values().flatten().collect::<Vec<_>>();
        extra.sort_unstable();
        for i in extra {
            pairs.push(([None, Some(i)], self.parts[1][i].0.clone()));
        }
        self.sheets.clear();
        let anchors = std::mem::take(&mut self.anchors);
        for (indices, name) in pairs {
            let (changed, status) = match indices {
                [Some(l), Some(r)] => {
                    // Borrow the existing tables by swapping them into the active comparison.
                    std::mem::swap(&mut self.tables[0], &mut self.parts[0][l].1);
                    std::mem::swap(&mut self.tables[1], &mut self.parts[1][r].1);
                    let invalid_key = key.is_some() && !self.valid_keys(key, rules);
                    let stats = self.align(if invalid_key { None } else { key }, rules);
                    let different = stats.modified + stats.left_only + stats.right_only > 0
                        || !self.header_changes.is_empty();
                    std::mem::swap(&mut self.tables[0], &mut self.parts[0][l].1);
                    std::mem::swap(&mut self.tables[1], &mut self.parts[1][r].1);
                    if invalid_key {
                        (true, "主键无效")
                    } else if different {
                        (true, "有差异")
                    } else {
                        (false, "相同")
                    }
                }
                [Some(_), None] => (true, "仅左"),
                _ => (true, "仅右"),
            };
            self.sheets.push(Sheet {
                indices,
                label: format!("{name} · {status}"),
                changed,
            });
        }
        self.anchors = anchors;
    }

    pub(super) fn equivalent(&mut self, key: Option<&str>, rules: &TableRules) -> bool {
        if self.read_only() {
            if self.parts.iter().any(Vec::is_empty) {
                return false;
            }
            self.compare_sheets(key, rules);
            return !self.sheets.is_empty() && self.sheets.iter().all(|sheet| !sheet.changed);
        }
        if key.is_some() && !self.valid_keys(key, rules) {
            return false;
        }
        let stats = self.align(key, rules);
        stats.modified + stats.left_only + stats.right_only == 0 && self.header_changes.is_empty()
    }

    fn valid_keys(&self, key: Option<&str>, rules: &TableRules) -> bool {
        self.keys(key, rules).is_some_and(|keys| {
            self.tables
                .iter()
                .zip(keys)
                .enumerate()
                .all(|(side, (table, key))| {
                    let mut seen = std::collections::HashSet::new();
                    self.column_index(side, &key).is_some()
                        && table.rows.iter().all(|row| {
                            table
                                .key_of(row, &key)
                                .is_some_and(|value| !value.is_empty() && seen.insert(value))
                        })
                })
        })
    }

    fn align(&mut self, key: Option<&str>, rules: &TableRules) -> csvcmp::RowStats {
        let [a, b] = &self.tables;
        self.columns = self.column_pairs(rules);
        let keys = self.keys(key, rules);
        let (mut aligned, mut stats) = if self.anchors.is_empty() {
            csvcmp::align_tables_keys(
                a,
                b,
                keys.as_ref()
                    .map(|keys| keys.each_ref().map(String::as_str)),
            )
        } else {
            csvcmp::align_at_rows(
                a,
                b,
                keys.as_ref()
                    .map(|keys| keys.each_ref().map(String::as_str)),
                &self.anchors,
            )
        };
        let included = self
            .columns
            .iter()
            .map(|pair| {
                ![0, 1].into_iter().any(|side| {
                    pair[side]
                        .and_then(|i| self.tables[side].headers.get(i))
                        .is_some_and(|name| rules.ignored.contains(name))
                })
            })
            .collect::<Vec<_>>();
        let mapped = rules.by_name || !rules.mapping.is_empty();
        self.header_changes = self
            .columns
            .iter()
            .enumerate()
            .filter_map(|(i, pair)| {
                let [left, right] = [0, 1]
                    .map(|side| pair[side].and_then(|col| self.tables[side].headers.get(col)));
                let different = left != right && (!mapped || left.is_none() || right.is_none());
                (included[i] && different).then_some(i)
            })
            .collect();
        if rules.by_name
            || !rules.mapping.is_empty()
            || !rules.ignored.is_empty()
            || rules.tolerance.is_some()
            || rules.date_tolerance_seconds.is_some()
        {
            stats.modified = 0;
            stats.same = 0;
            for row in &mut aligned {
                if let (Some(l), Some(r)) = (row.a_no, row.b_no) {
                    row.changed_cols = self
                        .columns
                        .iter()
                        .enumerate()
                        .filter_map(|(i, pair)| {
                            let l = pair[0].and_then(|col| a.rows[l].get(col));
                            let r = pair[1].and_then(|col| b.rows[r].get(col));
                            (included[i] && !same_cell(l, r, rules)).then_some(i)
                        })
                        .collect();
                    row.status = if row.changed_cols.is_empty() {
                        stats.same += 1;
                        RowStatus::Same
                    } else {
                        stats.modified += 1;
                        RowStatus::Modified
                    };
                }
            }
        }
        self.aligned = aligned;
        stats
    }

    pub fn rows(&mut self, key: Option<&str>, rules: &TableRules) -> (Vec<Row>, String) {
        let fallback = self.read_only() && key.is_some() && !self.valid_keys(key, rules);
        let stats = self.align(if fallback { None } else { key }, rules);
        let [a, b] = &self.tables;
        let changed = self.visible_columns();
        let render = |side: usize, cells: &[String]| {
            self.columns
                .iter()
                .enumerate()
                .filter(|(i, _)| changed.as_ref().is_none_or(|set| set.contains(i)))
                .map(|(_, pair)| {
                    pair[side]
                        .and_then(|i| cells.get(i))
                        .map_or_else(String::new, |s| s.replace(['\r', '\n'], " ↵ "))
                })
                .collect::<Vec<_>>()
                .join("   │   ")
        };
        let mut rows = vec![Row::new(
            vec![render(0, &a.headers), render(1, &b.headers)],
            if self.header_changes.is_empty() {
                Tag::Equal
            } else {
                Tag::Replace
            },
        )];
        for r in &self.aligned {
            let tag = match r.status {
                RowStatus::Same => Tag::Equal,
                RowStatus::LeftOnly => Tag::Delete,
                RowStatus::RightOnly => Tag::Insert,
                RowStatus::Modified => Tag::Replace,
            };
            let indices = [r.a_no, r.b_no];
            let cells = [0, 1].map(|side| {
                indices[side]
                    .map(|row| render(side, &self.tables[side].rows[row]))
                    .unwrap_or_default()
            });
            rows.push(Row::new(cells.into(), tag));
        }
        (
            rows,
            format!(
                "{}修改 {}    仅左 {}    仅右 {}    相同 {}",
                if fallback {
                    "当前工作表主键无效，按行比较 · "
                } else {
                    ""
                },
                stats.modified,
                stats.left_only,
                stats.right_only,
                stats.same
            ),
        )
    }

    pub fn keys(&self, key: Option<&str>, rules: &TableRules) -> Option<[String; 2]> {
        let key = key?;
        if rules.by_name || !rules.mapping.is_empty() {
            let left = self.column_index(0, key)?;
            let right = self
                .column_pairs(rules)
                .into_iter()
                .find_map(|[l, r]| (l == Some(left)).then_some(r).flatten())?;
            Some([left.to_string(), right.to_string()])
        } else {
            Some([key.to_owned(), key.to_owned()])
        }
    }

    pub fn column_index(&self, side: usize, key: &str) -> Option<usize> {
        let headers = &self.tables[side].headers;
        key.parse::<usize>().map_or_else(
            |_| headers.iter().position(|h| h == key),
            |i| (i < headers.len()).then_some(i),
        )
    }

    fn column_pairs(&self, rules: &TableRules) -> Vec<[Option<usize>; 2]> {
        let widths = self.tables.each_ref().map(|table| {
            table
                .rows
                .iter()
                .map(Vec::len)
                .max()
                .unwrap_or(0)
                .max(table.headers.len())
        });
        if !rules.by_name && rules.mapping.is_empty() {
            return (0..widths[0].max(widths[1]))
                .map(|i| widths.map(|width| (i < width).then_some(i)))
                .collect();
        }
        let mut pairs = (0..widths[0]).map(|i| [Some(i), None]).collect::<Vec<_>>();
        let mut remaining = (0..widths[1]).collect::<std::collections::BTreeSet<_>>();
        for [left, right] in &rules.mapping {
            if let (Some(l), Some(r)) = (self.column_index(0, left), self.column_index(1, right)) {
                if pairs[l][1].is_none() && remaining.remove(&r) {
                    pairs[l][1] = Some(r);
                }
            }
        }
        for (i, pair) in pairs.iter_mut().enumerate() {
            if pair[1].is_some() {
                continue;
            }
            let header = self.tables[0].headers.get(i);
            let matching = remaining
                .iter()
                .copied()
                .find(|&r| header == self.tables[1].headers.get(r));
            if let Some(r) = matching {
                remaining.remove(&r);
                pair[1] = Some(r);
            }
        }
        // Explicit mappings and exact names always win. Do not guess when
        // whitespace/case folding would make a header ambiguous on either side.
        if rules.by_name && !remaining.is_empty() {
            let unique = self.tables.each_ref().map(|table| {
                let mut names = std::collections::BTreeMap::new();
                for (i, name) in table.headers.iter().enumerate() {
                    let normalized = name
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .flat_map(char::to_lowercase)
                        .collect::<String>();
                    if !normalized.is_empty() {
                        names
                            .entry(normalized)
                            .and_modify(|slot| *slot = None)
                            .or_insert(Some(i));
                    }
                }
                names
            });
            for (name, left) in &unique[0] {
                if let (Some(l), Some(Some(r))) = (left, unique[1].get(name)) {
                    if pairs[*l][1].is_none() && remaining.remove(r) {
                        pairs[*l][1] = Some(*r);
                    }
                }
            }
        }
        pairs.extend(remaining.into_iter().map(|r| [None, Some(r)]));
        pairs
    }

    pub fn display_columns(&self) -> &[[Option<usize>; 2]] {
        &self.columns
    }

    pub fn matching_column(&self, side: usize, physical: usize) -> Option<usize> {
        self.columns
            .iter()
            .find(|pair| pair[side] == Some(physical))?
            .get(1 - side)
            .copied()
            .flatten()
    }

    pub fn visible_columns(&self) -> Option<std::collections::BTreeSet<usize>> {
        if !self.hide_equal_columns {
            return None;
        }
        if self
            .aligned
            .iter()
            .any(|r| matches!(r.status, RowStatus::LeftOnly | RowStatus::RightOnly))
        {
            return Some((0..self.columns.len()).collect());
        }
        Some(
            self.aligned
                .iter()
                .flat_map(|r| r.changed_cols.iter().copied())
                .chain(self.header_changes.iter().copied())
                .collect(),
        )
    }
    pub fn cells(&self, side: usize, row: usize) -> Option<&[String]> {
        if row == 0 {
            Some(&self.tables[side].headers)
        } else {
            self.row_indices(row)[side].map(|i| self.tables[side].rows[i].as_slice())
        }
    }
    pub fn row_indices(&self, index: usize) -> [Option<usize>; 2] {
        index
            .checked_sub(1)
            .and_then(|i| self.aligned.get(i))
            .map_or([None, None], |r| [r.a_no, r.b_no])
    }
    fn digest(&self, side: usize) -> blake3::Hash {
        blake3::hash(csvcmp::serialize_csv(&self.tables[side], self.delimiters[side]).as_bytes())
    }
    pub fn mark_saved(&mut self, side: usize) {
        self.saved[side] = self.digest(side);
    }
    pub fn is_modified(&self, side: usize) -> bool {
        self.saved[side] != self.digest(side)
    }
    pub fn serialize(&self, side: usize) -> String {
        let mut text = csvcmp::serialize_csv(&self.tables[side], self.delimiters[side]);
        if self.sources[side].file.text.contains("\r\n")
            && !self.sources[side]
                .file
                .text
                .replace("\r\n", "")
                .contains('\n')
        {
            text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        }
        text
    }
}

fn same_cell(left: Option<&String>, right: Option<&String>, rules: &TableRules) -> bool {
    let [left, right] = [left, right].map(|value| value.map(String::as_str).unwrap_or_default());
    if left == right {
        return true;
    }
    rules.tolerance.is_some_and(|limit| {
        let (Ok(a), Ok(b)) = (left.trim().parse::<f64>(), right.trim().parse::<f64>()) else {
            return false;
        };
        a.is_finite() && b.is_finite() && (a - b).abs() <= limit
    }) || rules.date_tolerance_seconds.is_some_and(|seconds| {
        let Some(left) = date_millis(left.trim()) else {
            return false;
        };
        let Some(right) = date_millis(right.trim()) else {
            return false;
        };
        left.abs_diff(right) <= seconds.saturating_mul(1000)
    })
}

fn date_millis(value: &str) -> Option<i64> {
    use chrono::{DateTime, NaiveDate, NaiveDateTime};
    if let Ok(date) = DateTime::parse_from_rfc3339(value) {
        return Some(date.timestamp_millis());
    }
    ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"]
        .into_iter()
        .find_map(|format| NaiveDateTime::parse_from_str(value, format).ok())
        .or_else(|| {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
        })
        .map(|date| date.and_utc().timestamp_millis())
}

pub struct HexMatch {
    pub side: usize,
    pub offset: usize,
    pub query: Vec<u8>,
    pub resume: Option<usize>,
}

pub struct HexFiles {
    pub bytes: [Vec<u8>; 2],
    pub saved: [Option<blake3::Hash>; 2],
    alignment: Option<Vec<[Range<usize>; 2]>>,
    pub found: Option<HexMatch>,
    changed_rows: usize,
}
impl HexFiles {
    pub fn load(s: &Spec) -> Result<Self> {
        let [a, b] = [0, 1].map(|side| s.read_bytes(side));
        let bytes = [a?, b?];
        let saved =
            [0, 1].map(|side| (!s.paths()[side].is_empty()).then(|| blake3::hash(&bytes[side])));
        Ok(Self {
            bytes,
            saved,
            alignment: None,
            found: None,
            changed_rows: 0,
        })
    }
    pub fn rows(&mut self, s: &Spec) -> (Vec<Row>, String) {
        self.found = None;
        let sizes = self.bytes.each_ref().map(Vec::len);
        let mut limited = false;
        self.alignment = s.hex_align.then(|| {
            let (rows, partial) = aligned_hex_rows(&self.bytes[0], &self.bytes[1]);
            limited = partial;
            rows
        });
        let count = self
            .alignment
            .as_ref()
            .map_or_else(|| sizes[0].max(sizes[1]).div_ceil(16), Vec::len);
        let rows: Vec<_> = (0..count).map(|row| self.row(s, row)).collect();
        self.changed_rows = rows.iter().filter(|r| r.tag != Tag::Equal).count();
        (rows, self.summary(limited))
    }

    fn row(&self, s: &Spec, row: usize) -> Row {
        let bytes = [0, 1].map(|side| self.line(side, row));
        let different = bytes[0] != bytes[1];

        let cells = [0, 1].map(|side| {
            let bytes = bytes[side];
            if s.hex_align && bytes.is_empty() {
                return String::new();
            }
            format!(
                "{}   {:<50} {}",
                hexview::format_offset(self.range(side, row).start, !s.hex_decimal),
                hexview::hex_values_text(bytes, s.hex_mode),
                bytes
                    .iter()
                    .copied()
                    .map(hexview::ascii_byte)
                    .collect::<String>()
            )
        });
        Row::new(
            cells.into(),
            if different { Tag::Replace } else { Tag::Equal },
        )
    }

    // A fixed-width byte overwrite cannot move any row in offset alignment.
    pub fn update_row(&mut self, s: &Spec, index: usize, row: &mut Row) -> String {
        self.found = None;
        self.changed_rows -= usize::from(row.tag != Tag::Equal);
        *row = self.row(s, index);
        self.changed_rows += usize::from(row.tag != Tag::Equal);
        self.summary(false)
    }

    fn summary(&self, limited: bool) -> String {
        let sizes = self.bytes.each_ref().map(Vec::len);
        let changed = self.changed_rows;
        let mut summary = format!(
            "左 {} 字节    右 {} 字节    {changed} 个差异行",
            sizes[0], sizes[1]
        );
        if limited {
            summary.push_str(" · 内容对齐未覆盖全部差异");
        }
        summary
    }
    pub fn replace_line(&mut self, side: usize, line: usize, value: &[u8]) -> Result<()> {
        let range = self.range(side, line);
        let bytes = &mut self.bytes[side];
        ensure!(
            range.start <= bytes.len(),
            "目标未到达此偏移，请先复制前面的字节"
        );
        bytes.splice(range, value.iter().copied());
        Ok(())
    }
    pub fn is_modified(&self, side: usize) -> bool {
        self.saved[side].map_or_else(
            || !self.bytes[side].is_empty(),
            |saved| saved != blake3::hash(&self.bytes[side]),
        )
    }
    pub fn line(&self, side: usize, line: usize) -> &[u8] {
        let bytes = &self.bytes[side];
        let range = self.range(side, line);
        &bytes[range.start.min(bytes.len())..range.end.min(bytes.len())]
    }
    pub fn range(&self, side: usize, line: usize) -> Range<usize> {
        if let Some(alignment) = &self.alignment {
            let end = self.bytes[side].len();
            return alignment
                .get(line)
                .map_or(end..end, |pair| pair[side].clone());
        }
        let start = line * 16;
        start..(start + 16).min(self.bytes[side].len()).max(start)
    }
}

fn aligned_hex_rows(left: &[u8], right: &[u8]) -> (Vec<[Range<usize>; 2]>, bool) {
    let prefix = left.iter().zip(right).take_while(|(l, r)| l == r).count();
    let suffix = left[prefix..]
        .iter()
        .rev()
        .zip(right[prefix..].iter().rev())
        .take_while(|(l, r)| l == r)
        .count();
    let ends = [left.len() - suffix, right.len() - suffix];
    let [a, b] = [&left[prefix..ends[0]], &right[prefix..ends[1]]];
    let mut rows = Vec::new();
    let mut push = |ranges: [Range<usize>; 2]| {
        for offset in (0..ranges[0].len().max(ranges[1].len())).step_by(16) {
            rows.push(
                ranges
                    .each_ref()
                    .map(|r| (r.start + offset).min(r.end)..(r.start + offset + 16).min(r.end)),
            );
        }
    };
    push([0..prefix, 0..prefix]);
    // Bound the extra work for very different large files. Common ends are
    // still aligned, and the middle can always be inspected by offset.
    let limited = if a.is_empty() || b.is_empty() || a.len() + b.len() > 2 * 1024 * 1024 {
        push([prefix..ends[0], prefix..ends[1]]);
        !a.is_empty() && !b.is_empty()
    } else {
        let deadline = Instant::now() + Duration::from_millis(120);
        for op in
            similar::capture_diff_slices_deadline(similar::Algorithm::Myers, a, b, Some(deadline))
        {
            push([op.old_range(), op.new_range()].map(|r| prefix + r.start..prefix + r.end));
        }
        Instant::now() >= deadline
    };
    push([ends[0]..left.len(), ends[1]..right.len()]);
    (rows, limited)
}

pub fn parse_hex(value: &str) -> Result<Vec<u8>> {
    let bytes = parse_hex_selection(value)?;
    ensure!(bytes.len() <= 16, "请输入最多 16 个完整的十六进制字节");
    Ok(bytes)
}

pub fn parse_hex_selection(value: &str) -> Result<Vec<u8>> {
    let digits: Vec<_> = value.split_whitespace().flat_map(str::bytes).collect();
    ensure!(digits.len().is_multiple_of(2), "请输入完整的十六进制字节");
    digits
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Ok(u8::from_str_radix(std::str::from_utf8(pair)?, 16)?))
        .collect()
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageOptions {
    pub frame: usize,
    pub angle: [u32; 2],
    pub mirror_x: [bool; 2],
    pub mirror_y: [bool; 2],
    pub mode: imgcmp::DiffMode,
    pub tolerance: u8,
    pub area: u32,
    pub offset: [i32; 2],
    pub zoom: u16,
}
pub struct Picture {
    frames: [Vec<image::RgbaImage>; 2],
    formats: [String; 2],
}
impl Picture {
    pub fn load(s: &Spec) -> Result<Self> {
        let [left, right] = s.paths();
        let load = |p: &str| imgcmp::load_frames(&std::fs::read(p)?, p).map_err(anyhow::Error::msg);
        let frames = [load(left)?, load(right)?];
        ensure!(frames.iter().all(|f| !f.is_empty()), "图片没有可显示帧");
        Ok(Self {
            frames,
            formats: [left, right].map(imgcmp::image_format_name),
        })
    }
    pub fn count(&self) -> usize {
        self.frames[0].len().max(self.frames[1].len())
    }
    pub fn render(&self, opts: &ImageOptions) -> Result<(Vec<Arc<Image>>, String)> {
        let frame = opts.frame.min(self.count() - 1);
        let [left, right] = [0, 1].map(|side| {
            let frames = &self.frames[side];
            let mut img =
                imgcmp::rotate_image(&frames[frame.min(frames.len() - 1)], opts.angle[side]);
            if opts.mirror_x[side] {
                img = imgcmp::flip_image(&img, true);
            }
            if opts.mirror_y[side] {
                img = imgcmp::flip_image(&img, false);
            }
            img
        });
        let [dx, dy] = opts.offset;
        let pair = if [dx, dy] == [0, 0] {
            imgcmp::compare_images_opt(
                left,
                right,
                imgcmp::CompareOptions {
                    mode: opts.mode,
                    tolerance: opts.tolerance,
                    min_diff_area: opts.area,
                },
            )
        } else {
            let dimensions = [left.dimensions(), right.dimensions()];
            let width =
                (dimensions[0].0 + dx.unsigned_abs()).max(dimensions[1].0 + dx.unsigned_abs());
            let height =
                (dimensions[0].1 + dy.unsigned_abs()).max(dimensions[1].1 + dy.unsigned_abs());
            ensure!(
                u64::from(width) * u64::from(height) <= 64_000_000,
                "偏移后的图片过大"
            );
            let mut a = image::RgbaImage::new(width, height);
            let mut b = image::RgbaImage::new(width, height);
            image::imageops::replace(
                &mut a,
                &left,
                i64::from((-dx).max(0)),
                i64::from((-dy).max(0)),
            );
            image::imageops::replace(&mut b, &right, i64::from(dx.max(0)), i64::from(dy.max(0)));
            imgcmp::compare_images_opt(
                a,
                b,
                imgcmp::CompareOptions {
                    mode: opts.mode,
                    tolerance: opts.tolerance,
                    min_diff_area: opts.area,
                },
            )
        };
        let st = pair.stats;
        let bounds = st
            .bounds
            .map(|(x, y, w, h)| format!("    区域 {x},{y}  {w} × {h}"))
            .unwrap_or_default();
        let summary = format!(
            "第 {} / {} 帧    {} {}×{} ⇄ {} {}×{}    {} 个差异像素{bounds}",
            frame + 1,
            self.count(),
            self.formats[0],
            st.left_w,
            st.left_h,
            self.formats[1],
            st.right_w,
            st.right_h,
            st.diff_pixels
        );
        Ok((
            vec![
                image_asset(pair.left)?,
                image_asset(pair.right)?,
                image_asset(pair.overlay)?,
            ],
            summary,
        ))
    }
}

pub fn write_hex(
    hex: &mut HexFiles,
    side: usize,
    path: &Path,
    original: bool,
    protection: &crate::vfs::Protection,
) -> Result<()> {
    if original {
        let on_disk = std::fs::read(path).context("读取原文件失败")?;
        ensure!(
            Some(blake3::hash(&on_disk)) == hex.saved[side],
            "磁盘文件已改变，请另存为"
        );
    }
    protection.backup(path)?;
    std::fs::write(path, &hex.bytes[side])?;
    hex.saved[side] = Some(blake3::hash(&hex.bytes[side]));
    Ok(())
}
