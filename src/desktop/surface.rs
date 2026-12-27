use super::engine::{Model, Tag};
use gpui_kit::{
    component::{
        input::{EditorState, LineDecoration, LineDecorationProvider, Spacer, SpacerProvider},
        ActiveTheme,
    },
    *,
};
use std::{ops::Range, rc::Rc};

pub struct Colors {
    pub current: Option<usize>,
    pub model: Rc<Model>,
    pub side: usize,
}
impl LineDecorationProvider for Colors {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let dark = cx.theme().is_dark();
        let blue_orange = cx
            .try_global::<super::settings::Settings>()
            .is_some_and(|s| s.blue_orange);
        rows.filter_map(|row| {
            let tag = self.model.tags[self.side].get(row)?;
            let color = match (tag, dark) {
                (Tag::Equal, _)
                    if !self.model.hide_unimportant && self.model.unimportant[self.side][row] =>
                {
                    if dark {
                        0x273749
                    } else {
                        0xe5f0fb
                    }
                }
                (Tag::Equal, _) => return None,
                (Tag::Delete, false) if blue_orange => 0xffdfbc,
                (Tag::Delete, true) if blue_orange => 0x58381d,
                (Tag::Insert, false) if blue_orange => 0xcde9ff,
                (Tag::Insert, true) if blue_orange => 0x193f5f,
                (Tag::Delete, false) => 0xffe8e6,
                (Tag::Insert, false) => 0xe1f3e7,
                (Tag::Replace, false) => 0xfff2cf,
                (Tag::Delete, true) => 0x492c31,
                (Tag::Insert, true) => 0x223e34,
                (Tag::Replace, true) => 0x453d26,
            };
            let selected = self
                .current
                .and_then(|i| self.model.changes.get(i))
                .is_some_and(|b| b.lines[self.side].contains(&row));
            Some(
                LineDecoration::new(row).with_background(
                    rgb(if selected {
                        if dark {
                            0x405474
                        } else {
                            0xcfe5ff
                        }
                    } else {
                        color
                    })
                    .into(),
                ),
            )
        })
        .collect()
    }
}

/// Display-only spacers preserve original line numbers, source text and clipboard contents.
pub struct Alignment {
    pub model: Rc<Model>,
    pub side: usize,
    pub editors: [WeakEntity<EditorState>; 2],
}
impl SpacerProvider for Alignment {
    fn spacers(&self, lines: Range<usize>, cx: &App) -> Vec<Spacer> {
        let Some(left) = self.editors[0].upgrade() else {
            return vec![];
        };
        let Some(right) = self.editors[1].upgrade() else {
            return vec![];
        };
        let states = [left.read(cx), right.read(cx)];
        let height = |side: usize, line: usize| {
            states[side]
                .display_map()
                .visible_wrap_row_count_for_buffer_line(line)
                .max(1)
        };
        let mut out = Vec::new();
        let mut previous = None;
        let mut missing = 0;
        for pair in &self.model.pairs {
            let indices = [pair.left, pair.right];
            if let Some(line) = indices[self.side] {
                if missing > 0 && lines.contains(&line) {
                    out.push(
                        Spacer::above(line, missing)
                            .with_background(rgb(0x8894a8).opacity(0.10).into()),
                    );
                }
                missing = 0;
                if let Some(peer) = indices[1 - self.side] {
                    let extra = height(1 - self.side, peer).saturating_sub(height(self.side, line));
                    if extra > 0 && lines.contains(&line) {
                        out.push(Spacer::below(line, extra));
                    }
                }
                previous = Some(line);
            } else {
                missing += indices[1 - self.side].map_or(1, |line| height(1 - self.side, line));
            }
        }
        if missing > 0 {
            let line = previous.unwrap_or(0);
            if lines.contains(&line) {
                let spacer = if previous.is_some() {
                    Spacer::below(line, missing)
                } else {
                    Spacer::above(0, missing)
                };
                out.push(spacer.with_background(rgb(0x8894a8).opacity(0.10).into()));
            }
        }
        out
    }
}
