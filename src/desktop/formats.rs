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
use std::sync::Arc;

pub struct TableFiles {
    pub sources: [Source; 2],
    pub tables: [Table; 2],
    pub aligned: Vec<csvcmp::AlignedRow>,
    pub delimiters: [char; 2],
    pub hide_equal_columns: bool,
    pub anchors: Vec<[usize; 2]>,
    saved: [blake3::Hash; 2],
}
impl TableFiles {
    pub fn load(s: &Spec) -> Result<Self> {
        let [a, b] = s.paths().map(Source::read);
        let sources = [a?, b?];
        ensure!(sources.iter().all(|src| !src.file.is_binary), "非文本表格");
        let delimiters = s.paths().map(|v| if ext(v) == "tsv" { '\t' } else { ',' });
        let tables =
            [0, 1].map(|side| Table::new(&sources[side].file.text, delimiters[side], false));
        let saved = [0, 1].map(|side| {
            blake3::hash(csvcmp::serialize_csv(&tables[side], delimiters[side]).as_bytes())
        });
        Ok(Self {
            sources,
            tables,
            aligned: vec![],
            delimiters,
            hide_equal_columns: false,
            anchors: vec![],
            saved,
        })
    }
    pub fn rows(&mut self, key: Option<&str>) -> (Vec<Row>, String) {
        let [a, b] = &self.tables;
        let (aligned, stats) = if self.anchors.is_empty() {
            csvcmp::align_tables(a, b, key)
        } else {
            csvcmp::align_at_rows(a, b, key, &self.anchors)
        };
        self.aligned = aligned;
        let changed = self.visible_columns();
        let render = |cells: &[String]| {
            cells
                .iter()
                .enumerate()
                .filter(|(i, _)| changed.as_ref().is_none_or(|set| set.contains(i)))
                .map(|(_, s)| s.replace(['\r', '\n'], " ↵ "))
                .collect::<Vec<_>>()
                .join("   │   ")
        };
        let mut rows = vec![Row::new(
            vec![render(&a.headers), render(&b.headers)],
            if a.headers == b.headers {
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
            let cells = [r.a_no.map(|i| &a.rows[i]), r.b_no.map(|i| &b.rows[i])]
                .map(|v| v.map(|v| render(v)).unwrap_or_default());
            rows.push(Row::new(cells.into(), tag));
        }
        (
            rows,
            format!(
                "修改 {}    仅左 {}    仅右 {}    相同 {}",
                stats.modified, stats.left_only, stats.right_only, stats.same
            ),
        )
    }

    pub fn visible_columns(&self) -> Option<std::collections::BTreeSet<usize>> {
        if !self.hide_equal_columns {
            return None;
        }
        let [a, b] = &self.tables;
        let width = a.headers.len().max(b.headers.len());
        if self
            .aligned
            .iter()
            .any(|r| matches!(r.status, RowStatus::LeftOnly | RowStatus::RightOnly))
        {
            return Some((0..width).collect());
        }
        Some(
            self.aligned
                .iter()
                .flat_map(|r| r.changed_cols.iter().copied())
                .chain((0..width).filter(|&i| a.headers.get(i) != b.headers.get(i)))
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

pub struct HexFiles {
    pub bytes: [Vec<u8>; 2],
    pub saved: [Option<blake3::Hash>; 2],
}
impl HexFiles {
    pub fn load(s: &Spec) -> Result<Self> {
        let [a, b] = [0, 1].map(|side| s.read_bytes(side));
        let bytes = [a?, b?];
        let saved =
            [0, 1].map(|side| (!s.paths()[side].is_empty()).then(|| blake3::hash(&bytes[side])));
        Ok(Self { bytes, saved })
    }
    pub fn rows(&self, s: &Spec) -> (Vec<Row>, String) {
        let rows = hexview::build_hex_rows(&self.bytes[0], &self.bytes[1]);
        let changed = rows.iter().filter(|r| r.diff).count();
        let summary = format!(
            "左 {} 字节    右 {} 字节    {changed} 个差异行",
            self.bytes[0].len(),
            self.bytes[1].len()
        );
        (
            rows.into_iter()
                .map(|row| {
                    let cells = [row.left, row.right].map(|bytes| {
                        format!(
                            "{}   {:<50} {}",
                            hexview::format_offset(row.offset, !s.hex_decimal),
                            hexview::hex_values_text(&bytes, s.hex_mode),
                            bytes
                                .into_iter()
                                .map(hexview::ascii_byte)
                                .collect::<String>()
                        )
                    });
                    Row::new(
                        cells.into(),
                        if row.diff { Tag::Replace } else { Tag::Equal },
                    )
                })
                .collect(),
            summary,
        )
    }
    pub fn replace_line(&mut self, side: usize, line: usize, value: &[u8]) -> Result<()> {
        let start = line * 16;
        let bytes = &mut self.bytes[side];
        ensure!(start <= bytes.len(), "目标未到达此偏移，请先复制前面的字节");
        let end = (start + 16).min(bytes.len());
        bytes.splice(start..end, value.iter().copied());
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
        &bytes[(line * 16).min(bytes.len())..((line + 1) * 16).min(bytes.len())]
    }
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

pub fn write_hex(hex: &mut HexFiles, side: usize, path: &Path, original: bool) -> Result<()> {
    if original {
        let on_disk = std::fs::read(path).context("读取原文件失败")?;
        ensure!(
            Some(blake3::hash(&on_disk)) == hex.saved[side],
            "磁盘文件已改变，请另存为"
        );
    }
    std::fs::write(path, &hex.bytes[side])?;
    hex.saved[side] = Some(blake3::hash(&hex.bytes[side]));
    Ok(())
}
