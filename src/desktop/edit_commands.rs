use super::operations::EditGrid;
use super::*;
use edit_menu::{Command, Command::*};
use gpui_kit::component::WindowExt;

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
}

pub(super) enum Change {
    Table(usize, crate::csvcmp::Table),
    Bytes(usize, Vec<ByteChange>),
}

pub(super) struct ByteChange {
    pub offset: usize,
    pub old: Vec<u8>,
    pub new_len: usize,
}

impl History {
    pub(super) fn record(&mut self, change: Change) {
        self.undo.push(change);
        if self.undo.len() > 32 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
}

impl Page {
    pub(super) fn focused_input<'a>(&self, w: &Window, cx: &'a App) -> Option<&'a InputState> {
        [
            &self.search,
            &self.replacement,
            &self.line,
            &self.option,
            &self.patterns[0],
            &self.patterns[1],
            &self.importance_pattern,
        ]
        .into_iter()
        .chain(self.folder_fields.iter())
        .chain(self.path_inputs.iter())
        .map(|input| input.read(cx))
        .find(|s| s.focus_handle(cx).is_focused(w))
    }

    pub(in crate::gui) fn edit_enabled(&self, cmd: Command, w: &Window, cx: &App) -> bool {
        if let Some(input) = self.focused_input(w, cx) {
            return match cmd {
                Undo | Redo | Paste => true,
                Cut | Copy | Delete => input.is_copyable(),
                SelectAll => input.text().len() != 0,
                _ => false,
            };
        }
        if self.busy || self.loading {
            return false;
        }
        let row = self
            .grid
            .cursor
            .and_then(|i| self.grid.visible.get(i))
            .copied();
        let editor = &self.editors[self.side.min(1)];
        let has_text = self.text() && self.model.is_some() && self.filter == 0;
        let writes = has_text && self.editable() && !self.locked;
        let has_selection = if has_text {
            editor.read(cx).is_copyable()
        } else {
            !self.grid.selected.is_empty()
        };
        let table = self.grid.data.table.as_ref();
        let changes_grid = (self.spec.kind == Kind::Hex
            || self.spec.member.iter().all(String::is_empty))
            && !table.is_some_and(|table| table.read_only());
        let valid_cell = self.selected_cell.is_some_and(|(i, side, col)| {
            row == Some(i)
                && side == self.side
                && table
                    .and_then(|t| t.cells(side, i))
                    .is_some_and(|r| col < r.len())
        });
        let hex_row = row.is_some_and(|i| {
            self.grid
                .data
                .hex
                .as_ref()
                .is_some_and(|h| !h.line(self.side.min(1), i).is_empty())
        });
        let output_focused =
            self.spec.kind == Kind::Merge && self.output.read(cx).focus_handle(cx).is_focused(w);
        match cmd {
            Undo | Redo if output_focused => true,
            Undo | Redo if self.spec.kind == Kind::Merge => {
                !self.manual_output(cx) && self.grid.can_restore_merge(cmd == Redo)
            }
            Undo | Redo if self.spec.kind == Kind::Diff => {
                self.editable() && !self.locked && self.text_history.can_replay(cmd == Redo)
            }
            RestoreOutput => self.manual_output(cx),
            Undo => writes || !self.edit_history.undo.is_empty(),
            Redo => writes || !self.edit_history.redo.is_empty(),
            Copy | Cut | Delete if output_focused => self.output.read(cx).is_copyable(),
            Paste if output_focused => true,
            Copy => has_selection || self.spec.kind == Kind::Image && self.grid.overlay_selected,
            Cut | Delete => (writes && has_selection) || changes_grid && (valid_cell || hex_row),
            Paste => {
                writes
                    || changes_grid
                        && (valid_cell
                            || hex_row
                            || row.is_some_and(|i| {
                                self.grid.data.hex.as_ref().is_some_and(|h| {
                                    self.spec.hex_align
                                        || h.range(self.side, i).start == h.bytes[self.side].len()
                                })
                            }))
            }
            SelectAll => {
                has_text
                    || !self.grid.visible.is_empty()
                    || !self.grid.data.images.is_empty()
                    || output_focused
            }
            ReplaceRule => self.spec.kind == Kind::Diff && self.model.is_some() && !self.stale,
            ClearReplaceRules => !self.spec.replacements.is_empty(),
            Convert(_) | Indent | Outdent | Replace => writes,
            CopyBlock(to) => {
                self.can_copy()
                    || self.spec.kind == Kind::Diff
                        && self.side != to
                        && writes
                        && has_selection
                        && !self.stale
            }
            CopyLine(to) => {
                writes && self.side != to && self.spec.kind == Kind::Diff && !self.stale
            }
            SelectSelection if self.spec.kind == Kind::Merge => {
                self.grid.current_merge_change().is_some()
            }
            SelectSelection if self.text() => {
                self.model.as_ref().is_some_and(|m| !m.changes.is_empty())
                    && !self.stale
                    && self.filter != 2
            }
            SelectSelection | CompareClipboard => {
                has_selection && matches!(self.spec.kind, Kind::Diff | Kind::Merge | Kind::Patch)
            }
            Align => match self.spec.kind {
                Kind::Diff => has_text && !self.stale,
                Kind::Csv | Kind::Merge => {
                    row.is_some()
                        && (self.spec.kind != Kind::Merge
                            || !self.dirty() && !self.grid.has_merge_history())
                }
                _ => false,
            },
            ClearAlignment
                if self.spec.kind == Kind::Merge
                    && (self.dirty() || self.grid.has_merge_history()) =>
            {
                false
            }
            ClearAlignment => {
                !self.anchors.is_empty()
                    || self.anchor_start.is_some()
                    || self.merge_anchor.is_some()
                    || table.is_some_and(|t| !t.anchors.is_empty())
            }
            Isolate => match self.spec.kind {
                Kind::Diff => !self.stale && (has_selection || self.current.is_some()),
                Kind::Merge => has_selection,
                _ => false,
            },
            Resolve(Resolution::Base, _) if self.spec.base.is_empty() => false,
            Resolve(_, _) | ToggleConflict => {
                !self.manual_output(cx) && self.grid.current_merge_change().is_some()
            }
            GoToConflict => self.grid.data.merge.as_ref().is_some_and(|v| {
                v.blocks
                    .iter()
                    .any(|b| b.forced_conflict || b.kind == crate::mergeview::BlockKind::Conflict)
            }),
            Expand => !self.grid.collapsed.is_empty(),
            Collapse => self
                .grid
                .data
                .rows
                .iter()
                .filter_map(|r| r.group.as_ref())
                .any(|g| !self.grid.collapsed.contains(g)),
            Newer(_) | Orphans(_) => self
                .grid
                .visible
                .iter()
                .any(|&i| self.grid.data.rows[i].file.is_some()),
            Files | Invert => !self.grid.visible.is_empty(),
            Refresh | FullRefresh => !self.spec.paths().contains(&""),
            CellCopy(to) => {
                changes_grid
                    && valid_cell
                    && self.selected_cell.is_some_and(|(r, side, col)| {
                        table.is_some_and(|t| {
                            let Some(other) = t.matching_column(side, col) else {
                                return false;
                            };
                            let [src, dst] = if side == to {
                                [other, col]
                            } else {
                                [col, other]
                            };
                            t.cells(1 - to, r).is_some_and(|cells| src < cells.len())
                                && t.cells(to, r).is_some()
                                && dst < t.tables[to].headers.len()
                        })
                    })
            }
            DeleteColumn => {
                changes_grid
                    && valid_cell
                    && table.is_some_and(|t| t.tables[self.side].headers.len() > 1)
            }
            Modify | InsertColumn(_) | Sort => changes_grid && valid_cell,
            DeleteRow => {
                changes_grid
                    && row.is_some_and(|i| {
                        table.is_some_and(|t| t.row_indices(i)[self.side].is_some())
                    })
            }
            InsertRow(_) => changes_grid && table.is_some() && row.is_some(),
        }
    }

    pub(super) fn edit_context(&self) -> &'static str {
        match self.spec.kind {
            Kind::Diff => "TextDiff",
            Kind::Edit => "TextEdit",
            Kind::Merge => "TextMerge",
            Kind::Csv => "Table",
            Kind::Hex => "Hex",
            Kind::Dir | Kind::Sync | Kind::FolderMerge => "FileGrid",
            _ => "BcrView",
        }
    }

    pub(in crate::gui) fn run_basic(
        &mut self,
        cmd: Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(cmd, Undo | Redo) && self.focused_input(w, cx).is_some() {
            return;
        }
        if matches!(cmd, Undo | Redo) && self.spec.kind == Kind::Diff {
            self.restore_text_history(cmd == Redo, w, cx);
            return;
        }
        if self.output.read(cx).focus_handle(cx).is_focused(w) {
            if matches!(cmd, Undo | Redo) && !self.manual_output(cx) {
                self.restore_merge(cmd == Redo, w, cx);
            }
        } else if self.text() && self.filter == 0 {
            let e = self.editors[self.side].clone();
            if !e.read(cx).focus_handle(cx).is_focused(w) && self.edit_enabled(cmd, w, cx) {
                e.update(cx, |s, cx| s.focus(w, cx));
                if let Some(action) = edit_menu::input_action(cmd) {
                    w.dispatch_action(action, cx);
                }
            }
        } else {
            self.run_edit(cmd, w, cx);
        }
    }

    pub(in crate::gui) fn run_edit(
        &mut self,
        cmd: Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.edit_enabled(cmd, w, cx) {
            return;
        }
        let editor = self.editors[self.side.min(1)].clone();
        match cmd {
            Undo | Redo if self.spec.kind == Kind::Diff => self.run_basic(cmd, w, cx),
            Undo | Redo if self.spec.kind == Kind::Merge => self.restore_merge(cmd == Redo, w, cx),
            RestoreOutput => {
                let value = self.generated_output.clone();
                self.output.update(cx, |s, cx| {
                    s.replace_all(value, w, cx);
                    s.focus(w, cx);
                });
            }
            Undo | Redo if matches!(self.spec.kind, Kind::Csv | Kind::Hex) => {
                self.restore_grid(cmd == Redo, cx)
            }
            Copy if self.spec.kind == Kind::Image => {
                if let Some(img) = self.grid.data.images.get(if self.grid.overlay {
                    2
                } else {
                    self.side.min(1)
                }) {
                    cx.write_to_clipboard(ClipboardItem::new_image(img));
                }
            }
            Copy if !self.text() || self.filter != 0 => {
                let text = self.selection_text(cx);
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            Cut | Delete | Paste if self.spec.kind == Kind::Hex => {
                let clipboard = (cmd == Cut).then(|| self.selection_text(cx));
                let pasted = cx.read_from_clipboard().and_then(|item| item.text());
                let result = if cmd == Paste {
                    pasted.map(|value| {
                        formats::parse_hex_selection(&value).and_then(|bytes| {
                            self.edit_hex_selection(self.side, Some(bytes), false, cx)
                        })
                    })
                } else {
                    Some(self.edit_hex_selection(self.side, None, false, cx))
                };
                match result {
                    Some(Err(e)) => self.status = e.to_string(),
                    Some(Ok(())) => {
                        if let Some(text) = clipboard {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                    }
                    None => {}
                }
            }
            Cut | Delete | Paste if self.spec.kind == Kind::Csv => {
                let value = if cmd == Paste {
                    cx.read_from_clipboard().and_then(|item| item.text())
                } else {
                    Some(String::new())
                };
                let Some(value) = value else {
                    return;
                };
                let text = (cmd == Cut).then(|| self.selection_text(cx));
                self.option.update(cx, |s, cx| s.set_value(value, w, cx));
                self.cell = self.selected_cell;
                let result = self.apply_grid_edit(EditGrid::SetCell, cx);
                self.cell = None;
                if let Err(error) = result {
                    self.status = error.to_string();
                } else if let Some(text) = text {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            SelectAll if self.spec.kind == Kind::Image => self.grid.overlay_selected = true,
            SelectAll => {
                self.grid.byte_cursor = None;
                self.grid.selected = (0..self.grid.visible.len()).collect();
                self.grid.cursor = self
                    .grid
                    .cursor
                    .or_else(|| self.grid.selected.first().copied());
                self.grid.anchor = self.grid.cursor;
                if self.spec.kind == Kind::Csv {
                    self.selected_cell = None;
                }
            }
            Align if self.spec.kind == Kind::Diff => self.text_operation(16, w, cx),
            Align if self.spec.kind == Kind::Csv => self.align_table(w, cx),
            Align if self.spec.kind == Kind::Merge => self.align_merge(w, cx),
            ClearAlignment if self.spec.kind == Kind::Merge => self.clear_merge_alignment(w, cx),
            ClearAlignment if self.spec.kind == Kind::Csv => {
                self.anchor_start = None;
                if let Some(t) = self.grid.data.table.as_mut() {
                    t.anchors.clear();
                }
                self.rebuild_table(cx);
            }
            ClearAlignment => self.text_operation(17, w, cx),
            Isolate => self.isolate_selection(w, cx),
            Replace => self.show_search(w, cx),
            ReplaceRule => self.replacement_rule(w, cx),
            ClearReplaceRules => {
                self.spec.replacements.clear();
                self.recompare(false, w, cx);
            }
            CopyBlock(side) if self.spec.kind == Kind::Hex => {
                if let Err(e) = self.edit_hex_selection(side, None, true, cx) {
                    self.status = e.to_string();
                }
            }
            CopyBlock(side) => {
                if self.spec.kind == Kind::Diff
                    && self.filter == 0
                    && self.editors[self.side].read(cx).is_copyable()
                {
                    self.copy_text_rows(side, false, w, cx);
                } else {
                    self.transfer(side, w, cx);
                }
            }
            CopyLine(side) => self.copy_text_rows(side, true, w, cx),
            Indent | Outdent => {
                editor.update(cx, |s, cx| s.focus(w, cx));
                if let Some(action) = edit_menu::input_action(cmd) {
                    w.dispatch_action(action, cx);
                }
            }
            Convert(mode) => {
                let old = editor.read(cx).value();
                self.replace_document(&editor, crate::textops::convert_content(&old, mode), w, cx);
            }
            SelectSelection => self.expand_selection(w, cx),
            CompareClipboard => {
                let selected = self.selection_text(cx);
                if let Some(clipboard) = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .filter(|_| !selected.is_empty())
                {
                    cx.emit(Spec {
                        initial_text: Some([selected, clipboard]),
                        ..Default::default()
                    });
                }
            }
            Resolve(choice, line) => {
                if self.grid.resolve(choice, line) {
                    self.finish_merge_edit(w, cx);
                }
            }
            ToggleConflict => {
                if self.grid.toggle_conflict() {
                    self.finish_merge_edit(w, cx);
                }
            }
            GoToConflict => self.navigate(true, cx),
            Expand | Collapse => self.expand_folders(cmd == Expand, cx),
            Files | Newer(_) | Orphans(_) | Invert => self.select_items(cmd, cx),
            Refresh | FullRefresh => {
                let filter = self.filter;
                let folders = self.grid.collapsed.clone();
                self.spec.uncached = cmd == FullRefresh;
                self.refresh(w, cx);
                self.spec.uncached = false;
                self.filter = filter;
                self.grid.collapsed = folders;
            }
            Modify => self.edit_table_cell(w, cx),
            DeleteRow => self.grid_edit(EditGrid::DeleteRow, cx),
            DeleteColumn => self.grid_edit(EditGrid::DeleteColumn, cx),
            CellCopy(side) => self.grid_edit(EditGrid::CopyCell(side), cx),
            InsertRow(after) => self.grid_edit(EditGrid::InsertBlankRow(after), cx),
            InsertColumn(after) => {
                self.table_dialog(EditGrid::InsertNamedColumn(after), tr("列名"), "", w, cx)
            }
            Sort => {
                let col = self.selected_cell.map_or(1, |(_, _, col)| col + 1);
                self.table_dialog(
                    EditGrid::SortRows,
                    tr("排序列（负数为降序）"),
                    &col.to_string(),
                    w,
                    cx,
                )
            }
            _ => {}
        }
        cx.notify();
    }

    fn copy_text_rows(
        &mut self,
        to: usize,
        line_only: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        if self.stale || self.side == to {
            return;
        }
        let source = self.editors[self.side].read(cx);
        let selection = source.selected_range();
        let first = if line_only {
            source.cursor_position().line as usize
        } else {
            source.text().offset_to_point(selection.start).row
        };
        let last = if line_only {
            first
        } else {
            source
                .text()
                .offset_to_point(selection.end.saturating_sub(1).max(selection.start))
                .row
        };
        let line_of = |p: &engine::Pair| [p.left, p.right][self.side];
        let Some(start) = model.pairs.iter().position(|p| line_of(p) == Some(first)) else {
            return;
        };
        let Some(end) = model.pairs.iter().rposition(|p| line_of(p) == Some(last)) else {
            return;
        };
        let line_in_dest = |p: &engine::Pair| [p.left, p.right][to];
        let target = self.editors[to].read(cx).text();
        let before = model.pairs[..start]
            .iter()
            .rev()
            .find_map(line_in_dest)
            .map_or(0, |i| i + 1);
        let after = model.pairs[end + 1..]
            .iter()
            .find_map(line_in_dest)
            .unwrap_or(target.lines_len());
        let byte_at = |rope: &gpui_kit::component::input::Rope, line| {
            if line < rope.lines_len() {
                rope.line_start_offset(line)
            } else {
                rope.len()
            }
        };
        let mut replacement = model.text[self.side]
            [byte_at(source.text(), first)..byte_at(source.text(), last + 1)]
            .to_owned();
        let range = byte_at(target, before)..byte_at(target, after);
        if !replacement.is_empty()
            && range.start > 0
            && range.start == target.len()
            && !model.text[to].ends_with('\n')
        {
            replacement.insert(0, '\n');
        }
        self.editors[to].update(cx, |s, cx| {
            s.set_selected_range(range, cx);
            s.replace(replacement, w, cx);
            s.focus(w, cx);
        });
    }

    fn edit_hex_selection(
        &mut self,
        side: usize,
        paste: Option<Vec<u8>>,
        copy: bool,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        use anyhow::ensure;
        let Some(hex) = self.grid.data.hex.as_mut() else {
            return Ok(());
        };
        let size = hex.bytes[side].len();
        let selected = &self.grid.selected;
        let rows = if selected.is_empty() {
            self.grid.cursor.into_iter().collect::<Vec<_>>()
        } else {
            selected.iter().copied().collect::<Vec<_>>()
        };
        let mut rows = rows
            .into_iter()
            .filter_map(|i| self.grid.visible.get(i).copied())
            .collect::<Vec<_>>();
        rows.sort_unstable();
        let mut changes = Vec::new();
        let mut edits = Vec::new();
        for row in rows {
            let mut range = hex.range(side, row);
            if !copy {
                if let Some(byte) = self
                    .grid
                    .byte_cursor
                    .filter(|c| c.side == side && range.contains(&c.offset))
                {
                    range = byte.offset..byte.offset + 1;
                }
            }
            let start = range.start;
            if start > size {
                if copy && !hex.line(1 - side, row).is_empty() {
                    // Extend a selected range only when the preceding range reaches this offset.
                    let contiguous = edits
                        .last()
                        .is_some_and(|(a, _, b): &(usize, usize, Vec<u8>)| a + b.len() == start);
                    ensure!(contiguous, "目标侧此前存在未复制的字节");
                } else {
                    continue;
                }
            }
            if copy {
                edits.push((start, range.end, hex.line(1 - side, row).to_vec()));
            } else if !range.is_empty() || paste.is_some() && start <= size {
                edits.push((start, range.end, Vec::new()));
            }
        }
        if let Some(value) = paste {
            ensure!(
                edits.windows(2).all(|pair| pair[0].1 == pair[1].0),
                "粘贴时请选择连续的字节行"
            );
            if let Some((start, _, _)) = edits.first() {
                edits = vec![(*start, edits.last().unwrap().1, value)];
            }
        }
        // Collapse adjacent replacements into a single range before recording original offsets.
        let mut ranges: Vec<(usize, usize, Vec<u8>)> = Vec::new();
        for (start, end, mut value) in edits {
            if let Some((_, previous_end, previous_value)) = ranges
                .last_mut()
                .filter(|(_, end, _)| *end == start || start > size)
            {
                *previous_end = end.min(size);
                previous_value.append(&mut value);
            } else {
                ranges.push((start, end, value));
            }
        }
        for (offset, end, value) in ranges.into_iter().rev() {
            let old = &hex.bytes[side][offset..end];
            if old != value {
                changes.push(ByteChange {
                    offset,
                    old: old.to_vec(),
                    new_len: value.len(),
                });
                hex.bytes[side].splice(offset..end, value);
            }
        }
        if changes.is_empty() {
            return Ok(());
        }
        changes.reverse();
        self.edit_history.record(Change::Bytes(side, changes));
        (self.grid.data.rows, self.grid.data.summary) = hex.rows(&self.spec);
        self.modified[side] = hex.is_modified(side);
        self.apply_filter(cx);
        self.status.clear();
        Ok(())
    }

    fn selection_text(&self, cx: &App) -> String {
        if self.text() && self.filter == 0 {
            return self.editors[self.side]
                .read(cx)
                .selected_value()
                .to_string();
        }
        if let Some(cursor) = self.grid.byte_cursor.filter(|c| c.side == self.side) {
            if let Some(value) = self
                .grid
                .data
                .hex
                .as_ref()
                .and_then(|h| h.bytes[self.side].get(cursor.offset))
            {
                return format!("{value:02X}");
            }
        }
        let mut selection = self.grid.selected.clone();
        if selection.is_empty() {
            selection.extend(self.grid.cursor);
        }
        let mut lines = Vec::new();
        for i in selection {
            let Some(&row) = self.grid.visible.get(i) else {
                continue;
            };
            if self.text() {
                let Some(pair) = self.model.as_ref().and_then(|m| m.pairs.get(row)) else {
                    continue;
                };
                if let Some(line) = [pair.left, pair.right][self.side] {
                    lines.push(
                        self.editors[self.side]
                            .read(cx)
                            .text()
                            .slice_line(line)
                            .to_string(),
                    );
                }
            } else if let Some(hex) = &self.grid.data.hex {
                lines.push(
                    crate::hexview::hex_values_text(hex.line(self.side, row), Default::default())
                        .trim()
                        .into(),
                );
            } else if let Some(table) = &self.grid.data.table {
                if let Some(cells) = table.cells(self.side, row) {
                    let selected = self
                        .selected_cell
                        .filter(|&(r, s, _)| r == row && s == self.side);
                    lines.push(
                        selected
                            .and_then(|(_, _, col)| cells.get(col))
                            .cloned()
                            .unwrap_or_else(|| cells.join("\t")),
                    );
                }
            } else if let Some(path) = self.grid.data.rows[row].plan_path.as_ref() {
                lines.push(path.clone());
            } else if let Some(cell) = self.grid.data.rows[row].cells.get(self.side) {
                lines.push(cell.clone());
            }
        }
        lines.join("\n")
    }

    fn expand_selection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.spec.kind == Kind::Merge {
            let Some((block, _)) = self.grid.current_merge_change() else {
                return;
            };
            let Some(view) = self.grid.data.merge.as_ref() else {
                return;
            };
            let Some(i) = view.diff_block_indices.iter().position(|&i| i == block) else {
                return;
            };
            let b = &view.blocks[block];
            let start = view.diff_rows[i];
            let end = start + b.left.len().max(b.base.len()).max(b.right.len());
            self.grid.selected = self
                .grid
                .visible
                .iter()
                .enumerate()
                .filter(|&(_, r)| (start..end).contains(r))
                .map(|(i, _)| i)
                .collect();
            return;
        }
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let Some(block) = model.changes.get(self.current.unwrap_or(0)) else {
            return;
        };
        if self.filter != 0 {
            let start = block.row;
            let end = start + block.lines[0].len().max(block.lines[1].len());
            self.grid.selected = self
                .grid
                .visible
                .iter()
                .enumerate()
                .filter(|&(_, r)| (start..end).contains(r))
                .map(|(i, _)| i)
                .collect();
        } else {
            let side = if block.bytes[self.side].is_empty() {
                1 - self.side
            } else {
                self.side
            };
            let range = block.bytes[side].clone();
            self.editors[side].update(cx, |s, cx| {
                s.set_selected_range(range, cx);
                s.focus(w, cx);
            });
        }
    }

    fn isolate_selection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.spec.kind == Kind::Merge {
            let Some(merge) = self.grid.data.merge.as_ref() else {
                return;
            };
            let left_right = [0, 2].map(|side| {
                self.grid
                    .selected
                    .iter()
                    .filter_map(|&i| self.grid.visible.get(i))
                    .filter_map(|&row| merge.rows.get(row))
                    .filter_map(|row| {
                        if side == 0 {
                            row.left.as_ref()
                        } else {
                            row.right.as_ref()
                        }
                    })
                    .map(|cell| cell.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            cx.emit(Spec {
                initial_text: Some(left_right),
                ..Default::default()
            });
            return;
        }
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let bounds = if self.filter != 0 && !self.grid.selected.is_empty() {
            self.grid
                .selected
                .first()
                .and_then(|&i| self.grid.visible.get(i))
                .copied()
                .zip(
                    self.grid
                        .selected
                        .last()
                        .and_then(|&i| self.grid.visible.get(i))
                        .copied(),
                )
        } else {
            let editor = self.editors[self.side].read(cx);
            let range = editor.selected_range();
            if range.is_empty() {
                None
            } else {
                let first = editor.text().offset_to_point(range.start).row;
                let last = editor
                    .text()
                    .offset_to_point(range.end.saturating_sub(1))
                    .row;
                let line_on_side = |pair: &engine::Pair| [pair.left, pair.right][self.side];
                model
                    .pairs
                    .iter()
                    .position(|p| line_on_side(p) == Some(first))
                    .zip(
                        model
                            .pairs
                            .iter()
                            .rposition(|p| line_on_side(p) == Some(last)),
                    )
            }
        };
        let edges = if let Some((first, last)) = bounds {
            [first, last + 1].map(|edge| {
                [0, 1].map(|side| {
                    model.pairs[..edge]
                        .iter()
                        .filter(|pair| [pair.left, pair.right][side].is_some())
                        .count()
                })
            })
        } else {
            let Some(block) = self.current.and_then(|i| model.changes.get(i)) else {
                return;
            };
            [
                block.lines.each_ref().map(|r| r.start),
                block.lines.each_ref().map(|r| r.end),
            ]
        };
        let mut anchors = self.anchors.clone();
        anchors.extend(edges);
        anchors.sort_unstable();
        anchors.dedup();
        if anchors.windows(2).any(|pair| pair[0][1] > pair[1][1]) {
            self.status = tr("对齐行超出范围或与已有对齐交叉").into();
            return;
        }
        self.anchors = anchors;
        self.recompare(false, w, cx);
    }

    pub(super) fn finish_merge_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.modified[0] = self.grid.merge_dirty();
        self.update_merge_preview(w, cx);
        self.status.clear();
        cx.notify();
    }

    fn expand_folders(&mut self, expand: bool, cx: &mut Context<Self>) {
        self.grid.collapsed = if expand {
            Default::default()
        } else {
            self.grid
                .data
                .rows
                .iter()
                .filter_map(|row| row.group.clone())
                .collect()
        };
        self.apply_filter(cx);
    }

    fn select_items(&mut self, cmd: Command, cx: &mut Context<Self>) {
        self.grid.selected = self
            .grid
            .visible
            .iter()
            .enumerate()
            .filter(|&(i, &row)| {
                let item = &self.grid.data.rows[row];
                let matches_side =
                    |actual, expected: Option<usize>| expected.is_none_or(|s| s == actual);
                match cmd {
                    Invert => !self.grid.selected.contains(&i),
                    Files => item.group.is_none(),
                    Orphans(side) => {
                        item.file
                            .as_ref()
                            .is_some_and(|f| match (&f.left, &f.right) {
                                (Some(_), None) => matches_side(0, side),
                                (None, Some(_)) => matches_side(1, side),
                                _ => false,
                            })
                    }
                    Newer(side) => item
                        .file
                        .as_ref()
                        .is_some_and(|f| match (&f.left, &f.right) {
                            (Some(l), Some(r)) if l.mtime > r.mtime => matches_side(0, side),
                            (Some(l), Some(r)) if r.mtime > l.mtime => matches_side(1, side),
                            _ => false,
                        }),
                    _ => false,
                }
            })
            .map(|(i, _)| i)
            .collect();
        self.grid.cursor = self.grid.selected.first().copied();
        self.grid.anchor = self.grid.cursor;
        if let Some(i) = self.grid.cursor {
            self.grid.scroll.scroll_to_item(i, ScrollStrategy::Center);
        }
        cx.notify();
    }

    fn rebuild_table(&mut self, cx: &mut Context<Self>) {
        let Some(table) = self.grid.data.table.as_mut() else {
            return;
        };
        (self.grid.data.rows, self.grid.data.summary) =
            table.rows(self.spec.csv_key.as_deref(), &self.spec.table_rules);
        self.grid.data.table_columns = table.visible_columns();
        self.selected_cell = None;
        self.cell = None;
        self.apply_filter(cx);
    }

    pub(super) fn align_table(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .grid
            .cursor
            .and_then(|i| self.grid.visible.get(i))
            .copied()
        else {
            return;
        };
        let Some(table) = self.grid.data.table.as_mut() else {
            return;
        };
        let Some(line) = table.row_indices(row)[self.side] else {
            self.status = tr("请选择数据行").into();
            return;
        };
        if let Some((side, first)) = self.anchor_start.filter(|(side, _)| *side != self.side) {
            let pair = if side == 0 {
                [first, line]
            } else {
                [line, first]
            };
            if table
                .anchors
                .iter()
                .any(|a| !(a[0] < pair[0] && a[1] < pair[1] || a[0] > pair[0] && a[1] > pair[1]))
            {
                self.status = tr("对齐行超出范围或与已有对齐交叉").into();
                return;
            }
            table.anchors.push(pair);
            table.anchors.sort_unstable();
            self.anchor_start = None;
            self.rebuild_table(cx);
            self.status.clear();
        } else {
            self.anchor_start = Some((self.side, line));
            self.status = tr("请选择另一侧的对齐行").into();
        }
    }

    pub(super) fn align_merge(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .grid
            .cursor
            .and_then(|i| self.grid.visible.get(i))
            .copied()
        else {
            return;
        };
        let Some(view) = &self.grid.data.merge else {
            return;
        };
        let mut at = [0; 3];
        for row in &view.rows[..row] {
            for (side, cell) in [&row.left, &row.base, &row.right].into_iter().enumerate() {
                at[side] += usize::from(cell.is_some());
            }
        }
        let current = &view.rows[row];
        if [&current.left, &current.base, &current.right][self.side].is_none() {
            self.status = tr("请选择数据行").into();
            return;
        }
        if let Some((first_side, first_line)) =
            self.anchor_start.filter(|(side, _)| *side != self.side)
        {
            at[first_side] = first_line;
            let anchor = [at[1], at[0], at[2]];
            if self.install_merge_alignment(Some(anchor), w, cx) {
                self.anchor_start = None;
            }
        } else {
            self.anchor_start = Some((self.side, at[self.side]));
            self.status = tr("请选择另一侧的对齐行").into();
        }
    }

    fn clear_merge_alignment(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.anchor_start = None;
        if self.merge_anchor.is_some() {
            self.install_merge_alignment(None, w, cx);
        }
    }

    fn install_merge_alignment(
        &mut self,
        anchor: Option<[usize; 3]>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(merge) = self.grid.data.merge.as_ref() else {
            return false;
        };
        let lines = [0, 1, 2].map(|side| {
            merge
                .blocks
                .iter()
                .flat_map(|b| {
                    [&b.base, &b.left, &b.right][side]
                        .iter()
                        .map(String::as_str)
                })
                .collect::<Vec<_>>()
        });
        let has_base = !self.spec.base.is_empty();
        if anchor.is_some_and(|a| (0..3).any(|i| (i != 0 || has_base) && a[i] >= lines[i].len())) {
            self.status = tr("对齐行超出范围或与已有对齐交叉").into();
            return false;
        }
        let view = if has_base {
            crate::mergeview::aligned_merge(lines.each_ref().map(Vec::as_slice), anchor)
        } else {
            crate::mergeview::aligned_two_way(&lines[1], &lines[2], anchor.map(|a| [a[1], a[2]]))
        };
        self.grid.data.set_merge(view);
        self.merge_anchor = anchor;
        self.apply_filter(cx);
        self.update_merge_preview(w, cx);
        self.status.clear();
        true
    }

    fn edit_table_cell(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((row, side, col)) = self.selected_cell else {
            return;
        };
        let Some(value) = self
            .grid
            .data
            .table
            .as_ref()
            .and_then(|t| t.cells(side, row))
            .and_then(|cells| cells.get(col))
            .cloned()
        else {
            return;
        };
        self.cell = self.selected_cell;
        self.operations = true;
        self.option.update(cx, |s, cx| {
            s.set_value(value, w, cx);
            s.focus(w, cx);
            s.select_all(w, cx);
        });
    }

    fn replacement_rule(&self, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx) {
            return;
        }
        let values = self
            .model
            .as_ref()
            .and_then(|m| {
                let block = m.changes.get(self.current?)?;
                Some([0, 1].map(|side| {
                    let text =
                        m.text[side][block.bytes[side].clone()].trim_end_matches(['\r', '\n']);
                    if text.contains(['\r', '\n']) {
                        String::new()
                    } else {
                        text.to_owned()
                    }
                }))
            })
            .unwrap_or_default();
        let fields = values.map(|value| {
            cx.new(|cx| {
                let mut input = InputState::new(w, cx);
                input.set_value(value, w, cx);
                input
            })
        });
        let current = fields[0].clone();
        w.on_next_frame(move |w, cx| {
            current.update(cx, |s, cx| {
                s.focus(w, cx);
                s.select_all(w, cx);
            })
        });
        let page = cx.entity().downgrade();
        w.open_alert_dialog(cx, move |dialog, _, _| {
            let page = page.clone();
            let [left, right] = fields.clone();
            dialog
                .centered()
                .title(tr("添加替换规则…"))
                .confirm()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(tr("替换只用于比较，不会修改文件"))
                        .child(tr("左侧"))
                        .child(Input::new(&left))
                        .child(tr("右侧"))
                        .child(Input::new(&right)),
                )
                .on_ok(move |_, w, cx| {
                    let pair = [&left, &right].map(|field| field.read(cx).value().to_string());
                    if pair[0].is_empty() {
                        return false;
                    }
                    page.update(cx, |p, cx| {
                        if let Some(rule) = p
                            .spec
                            .replacements
                            .iter_mut()
                            .find(|rule| rule[0] == pair[0])
                        {
                            *rule = pair;
                        } else {
                            p.spec.replacements.push(pair);
                        }
                        p.recompare(false, w, cx);
                    })
                    .is_ok()
                })
        });
    }

    fn table_dialog(
        &self,
        op: EditGrid,
        title: &'static str,
        default: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx) {
            return;
        }
        let value = cx.new(|cx| {
            let mut state = InputState::new(w, cx);
            state.set_value(default, w, cx);
            state
        });
        let focus = value.clone();
        w.on_next_frame(move |w, cx| {
            focus.update(cx, |s, cx| {
                s.focus(w, cx);
                s.select_all(w, cx);
            })
        });
        let page = cx.entity().downgrade();
        let cell = self.selected_cell;
        w.open_alert_dialog(cx, move |dialog, _, _| {
            let field = value.clone();
            let page = page.clone();
            dialog
                .centered()
                .title(title)
                .child(Input::new(&value))
                .confirm()
                .on_ok(move |_, w, cx| {
                    let value = field.read(cx).value();
                    page.update(cx, |p, cx| {
                        if p.selected_cell != cell {
                            return true;
                        }
                        p.option.update(cx, |s, cx| s.set_value(value, w, cx));
                        match p.apply_grid_edit(op, cx) {
                            Ok(()) => true,
                            Err(e) => {
                                p.status = e.to_string();
                                cx.notify();
                                false
                            }
                        }
                    })
                    .unwrap_or(true)
                })
        });
    }

    pub(super) fn restore_grid(&mut self, redo: bool, cx: &mut Context<Self>) {
        let history = &mut self.edit_history;
        let stack = if redo {
            &mut history.redo
        } else {
            &mut history.undo
        };
        let Some(change) = stack.pop() else {
            return;
        };
        let inverse = match change {
            Change::Table(side, mut snapshot) => {
                let Some(t) = self.grid.data.table.as_mut() else {
                    return;
                };
                std::mem::swap(&mut snapshot, &mut t.tables[side]);
                t.anchors.clear();
                (self.grid.data.rows, self.grid.data.summary) =
                    t.rows(self.spec.csv_key.as_deref(), &self.spec.table_rules);
                self.grid.data.table_columns = t.visible_columns();
                self.modified[side] = t.is_modified(side);
                Change::Table(side, snapshot)
            }
            Change::Bytes(side, changes) => {
                let Some(hex) = self.grid.data.hex.as_mut() else {
                    return;
                };
                let mut inverse = Vec::with_capacity(changes.len());
                for ByteChange {
                    offset,
                    old,
                    new_len,
                } in changes
                {
                    let old_len = old.len();
                    let current = hex.bytes[side]
                        .splice(offset..offset + new_len, old)
                        .collect();
                    inverse.push(ByteChange {
                        offset,
                        old: current,
                        new_len: old_len,
                    });
                }
                inverse.reverse();
                (self.grid.data.rows, self.grid.data.summary) = hex.rows(&self.spec);
                self.modified[side] = hex.is_modified(side);
                Change::Bytes(side, inverse)
            }
        };
        (if redo {
            &mut history.undo
        } else {
            &mut history.redo
        })
        .push(inverse);
        self.selected_cell = None;
        self.cell = None;
        self.apply_filter(cx);
    }
}
