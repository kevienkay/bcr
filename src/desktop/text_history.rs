use super::*;
use gpui_kit::component::input::{InputEditsEvent, Redo, Rope, Undo};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct TextHistory {
    undo: VecDeque<usize>,
    redo: VecDeque<usize>,
    text: [Rope; 2],
    replay: Option<(usize, bool)>,
}

impl TextHistory {
    pub(super) fn reset(&mut self, text: [Rope; 2]) {
        *self = Self {
            text,
            ..Self::default()
        };
    }

    fn stack(&mut self, redo: bool) -> &mut VecDeque<usize> {
        if redo {
            &mut self.redo
        } else {
            &mut self.undo
        }
    }

    pub(super) fn can_replay(&self, redo: bool) -> bool {
        if redo {
            !self.redo.is_empty()
        } else {
            !self.undo.is_empty()
        }
    }

    pub(super) fn forget_pane(&mut self, side: usize) {
        self.undo.retain(|&pane| pane != side);
        self.redo.retain(|&pane| pane != side);
        if self.replay.is_some_and(|(pane, _)| pane == side) {
            self.replay = None;
        }
    }

    pub(super) fn record(&mut self, side: usize, event: &InputEditsEvent) {
        let mut before = &self.text[side];
        let mut changed = false;
        for (edit, after) in event.edits() {
            let start = edit.start_byte;
            changed = changed
                || edit.old_end_byte != edit.new_end_byte
                || before
                    .try_slice(start..edit.old_end_byte)
                    .ok()
                    .is_none_or(|old| old != after.slice(start..edit.new_end_byte));
            before = after;
        }
        self.text[side] = before.clone();
        if let Some((pane, redo)) = self.replay.filter(|&(pane, _)| pane == side) {
            self.replay = None;
            self.stack(redo).pop_back();
            self.stack(!redo).push_back(pane);
        } else if changed {
            // The editors retain the actual changes, including cursor history.
            // Track their order and stay within the editor's transaction limit.
            if self.undo.len() == 1000 {
                self.undo.pop_front();
            }
            self.undo.push_back(side);
            self.redo.clear();
        }
    }
}

impl Page {
    pub(super) fn capture_text_history(
        &mut self,
        redo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.spec.kind == Kind::Diff
            && self.text_history.replay.is_none()
            && self.focused_input(w, cx).is_none()
        {
            cx.stop_propagation();
            self.schedule_text_history(redo, w, cx);
        }
    }

    pub(super) fn restore_text_history(
        &mut self,
        redo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((side, _)) = self.text_history.replay.take() {
            // A native action only bubbles back when the editor had nothing
            // to replay, for example after its history was cleared by a lock.
            self.text_history.forget_pane(side);
        }
        self.schedule_text_history(redo, w, cx);
    }

    fn schedule_text_history(&self, redo: bool, w: &Window, cx: &mut Context<Self>) {
        // Record any edits already queued in this app update before choosing
        // the latest transaction. This includes committed IME input.
        cx.defer_in(w, move |p, w, cx| p.route_text_history(redo, w, cx));
    }

    fn route_text_history(&mut self, redo: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.spec.kind != Kind::Diff
            || self.busy
            || self.loading
            || self.locked
            || !self.editable()
            || self.editors.iter().any(|e| e.read(cx).is_composing())
        {
            return;
        }
        if self.text_history.replay.is_some() {
            self.schedule_text_history(redo, w, cx);
            return;
        }
        let Some(&side) = self.text_history.stack(redo).back() else {
            return;
        };
        let editor = self.editors[side].clone();
        let focus = editor.read(cx).focus_handle(cx);
        if self.filter != 0 {
            self.filter = 0;
            self.apply_filter(cx);
            // Next-frame callbacks run before drawing. Let the first frame
            // restore the editors and then dispatch to their rendered handles.
            cx.on_next_frame(w, move |_, w, cx| {
                cx.on_next_frame(w, move |p, w, cx| {
                    if p.spec.kind == Kind::Diff && p.focus.contains_focused(w, cx) {
                        p.schedule_text_history(redo, w, cx);
                    }
                });
            });
            return;
        }
        if !focus.is_rendered(w) {
            return;
        }
        self.text_history.replay = Some((side, redo));
        editor.update(cx, |s, cx| s.focus(w, cx));
        let action: Box<dyn Action> = if redo { Box::new(Redo) } else { Box::new(Undo) };
        let window = w.window_handle();
        let page = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| focus.dispatch_action(action.as_ref(), w, cx));
            cx.defer(move |cx| {
                let _ = page.update(cx, |p, _| {
                    // The target can disappear before dispatch if its tab closes.
                    if p.text_history.replay == Some((side, redo)) {
                        p.text_history.replay = None;
                    }
                });
            });
        });
    }
}
