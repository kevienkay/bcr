use super::edit_commands::{ByteChange, Change};
use super::*;
use crate::gui::grid::ByteCursor;

impl Page {
    pub(super) fn select_byte(
        &mut self,
        index: usize,
        side: usize,
        offset: usize,
        cx: &mut Context<Self>,
    ) {
        self.side = side;
        self.grid.select(index, false, false);
        self.grid.byte_cursor = Some(ByteCursor {
            side,
            offset,
            high: None,
        });
        self.status = format!(
            "偏移 {} · 输入两位十六进制数覆盖字节，Esc 退出",
            hex_mode::format_offset(offset, !self.spec.hex_decimal)
        );
        cx.notify();
    }

    pub(super) fn hex_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(cursor) = self.grid.byte_cursor.filter(|c| c.side == self.side) else {
            return false;
        };
        let Some(hex) = self.grid.data.hex.as_mut() else {
            return false;
        };
        let ByteCursor { side, offset, high } = cursor;
        let Some(&old) = hex.bytes[side].get(offset) else {
            return false;
        };
        let next = match key {
            "escape" => {
                self.grid.byte_cursor = None;
                self.status.clear();
                cx.notify();
                return true;
            }
            "left" => offset.saturating_sub(1),
            "right" => offset + 1,
            "backspace" if high.is_some() => offset,
            _ => {
                if self.busy || self.loading || key.len() != 1 {
                    return false;
                }
                let Some(n) = key.chars().next().and_then(|c| c.to_digit(16)) else {
                    return false;
                };
                let Some(high) = high else {
                    self.grid.byte_cursor = Some(ByteCursor {
                        high: Some(n as u8),
                        ..cursor
                    });
                    cx.notify();
                    return true;
                };
                let value = (high << 4) | n as u8;
                if value != old {
                    hex.bytes[side][offset] = value;
                    self.edit_history.record(Change::Bytes(
                        side,
                        vec![ByteChange {
                            offset,
                            old: vec![old],
                            new_len: 1,
                        }],
                    ));
                    self.modified[side] = hex.is_modified(side);
                    if self.spec.hex_align {
                        (self.grid.data.rows, self.grid.data.summary) = hex.rows(&self.spec);
                    } else {
                        let index = offset / 16;
                        self.grid.data.summary =
                            hex.update_row(&self.spec, index, &mut self.grid.data.rows[index]);
                    }
                    if self.spec.hex_align || self.filter != 0 {
                        self.apply_filter(cx);
                    }
                }
                offset + 1
            }
        };
        let Some(hex) = &self.grid.data.hex else {
            return true;
        };
        let next = next.min(hex.bytes[side].len() - 1);
        let locate = |offset: usize| {
            if !self.spec.hex_align && !self.grid.reverse && self.filter == 0 {
                return Some(offset / 16);
            }
            self.grid
                .visible
                .iter()
                .position(|&row| hex.range(side, row).contains(&offset))
        };
        if let Some(i) = locate(next) {
            let scroll = self.grid.cursor != Some(i);
            self.select_byte(i, side, next, cx);
            if scroll {
                self.grid.scroll.scroll_to_item(i, ScrollStrategy::Center);
            }
        } else if let Some(i) = locate(offset) {
            self.select_byte(i, side, offset, cx);
        } else {
            self.status.clear();
            cx.notify();
        }
        true
    }
}
