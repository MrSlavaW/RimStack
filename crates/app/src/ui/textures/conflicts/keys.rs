//! The keys of the comparison: Up and Down change the texture, Left and Right the version.

use super::ConflictsView;
use gpui::{Context, KeyDownEvent, KeyUpEvent, Window};

impl ConflictsView {
    pub(crate) fn take_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    #[cfg(test)]
    pub(crate) fn type_in_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::Focusable;
        let field = self.filter.read(cx).focus_handle(cx);
        window.focus(&field, cx);
    }

    pub(super) fn step_entry(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.listed.len().saturating_sub(1);
        let to = self.chosen.saturating_add_signed(by).min(last);
        if to != self.chosen || self.done {
            self.look_at(to, cx);
        }
    }

    pub(super) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.filter.read(cx).is_focused(window) {
            return;
        }
        let stroke = &event.keystroke;
        if stroke.modifiers.control || stroke.modifiers.alt || stroke.modifiers.platform {
            return;
        }
        let again = event.is_held;
        match stroke.key.as_str() {
            "up" => self.step_entry(-1, cx),
            "down" => self.step_entry(1, cx),
            "left" => self.step_version(-1, cx),
            "right" => self.step_version(1, cx),
            "space" if !again => self.keep_current(cx),
            "enter" if !again => self.set_full(true, cx),
            "escape" if self.full => self.set_full(false, cx),
            "escape" if self.overview => self.toggle_overview(cx),
            "g" if !again && !self.full => self.toggle_overview(cx),
            "f" => {
                if !self.blink {
                    self.blink = true;
                    cx.notify();
                }
            }
            digit if !again && digit.len() == 1 && ("1"..="9").contains(&digit) => {
                let at = digit.parse::<usize>().unwrap_or(1) - 1;
                if self.has_version(at) {
                    self.focus_version(at, cx);
                    self.use_focused(cx);
                }
            }
            "space" | "enter" => {}
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "f" && self.blink {
            self.blink = false;
            cx.notify();
        }
    }

    fn has_version(&self, at: usize) -> bool {
        let Some((entry, list)) = &self.survey.of else {
            return false;
        };
        let first = list.entries[*entry].item.members[0];
        at < list.textures[first].texture.versions.len()
    }

    fn set_full(&mut self, full: bool, cx: &mut Context<Self>) {
        if self.survey.of.is_none() && full {
            return;
        }
        self.full = full;
        self.full_zoom = None;
        cx.notify();
    }

    pub fn full_screen_once_drawn(&mut self, cx: &mut Context<Self>) {
        match self.survey.drawn.is_some() {
            true => self.set_full(true, cx),
            false => self.full_once_drawn = true,
        }
    }

    pub fn full_screen(&self) -> bool {
        self.full
    }
}
