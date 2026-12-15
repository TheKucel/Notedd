use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Stack {
    pub favorites: HashSet<String>,
    starred: bool,
    color: Option<usize>,
    pub menu: bool,
    trash: Option<Vec<collection::Deleted>>,
    pub preview: bool,
    pub navigating: bool,
}

impl Stack {
    pub fn includes(&self, n: &Note) -> bool {
        (!self.starred || self.favorites.contains(&n.id)) && self.color.is_none_or(|c| n.color == c)
    }
    pub fn filtered(&self) -> bool {
        self.starred || self.color.is_some()
    }
    pub fn busy(&self) -> bool {
        self.menu || self.preview || self.trash.is_some()
    }
    pub fn dismiss(&mut self) -> bool {
        let active = self.busy();
        self.menu = false;
        self.trash = None;
        self.preview = false;
        active
    }
    pub fn reset_filters(&mut self) {
        self.starred = false;
        self.color = None;
    }
}

impl Shell {
    pub(super) fn refilter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stack.dismiss();
        self.update_search(cx);
        self.retarget(false, 0, w, cx);
        cx.notify();
    }

    pub(super) fn toggle_favorite(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.idx(id) else { return };
        let on = !self.stack.favorites.contains(id);
        if self.notes[i].external.is_none()
            && collection::favorite(&self.dir, &self.notes[i], on).is_err()
        {
            self.show_toast(ui::SAVE_FAILED.get(), w, cx);
            return;
        }
        if on {
            self.stack.favorites.insert(id.into());
        } else {
            self.stack.favorites.remove(id);
        }
        self.refilter(w, cx);
    }

    pub(super) fn stack_key(
        &mut self,
        ev: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = ev.keystroke.key.as_str();
        let m = ev.keystroke.modifiers;
        let undo = if cfg!(target_os = "macos") {
            m.platform && !m.control
        } else {
            m.control && !m.platform
        };
        if undo
            && !m.alt
            && !m.shift
            && key == "z"
            && self.deleted.is_some()
            && self.search.read(cx).text().is_empty()
            && !self.stack.busy()
        {
            self.undo_delete(w, cx);
            return true;
        }
        if m.platform || m.control || m.alt || m.shift {
            return false;
        }
        if self.stack.busy() {
            if key == "escape" {
                self.stack.dismiss();
                cx.notify();
                return true;
            }
            if self.stack.preview {
                return key == "space";
            }
            if key == "enter" {
                return true;
            }
            self.stack.dismiss();
            cx.notify();
        }
        if self.palette {
            return false;
        }
        if key == "space"
            && (self.search.read(cx).text().is_empty() || self.stack.navigating)
            && self.shown(cx).get(self.sel).is_some()
        {
            dbg_log("stack preview opened");
            self.stack.preview = true;
            cx.notify();
            return true;
        }
        if !matches!(key, "up" | "down") {
            self.stack.navigating = false;
        }
        false
    }

    pub(super) fn stack_panel(
        &self,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.stack.busy() {
            return None;
        }
        let th = self.th;
        let mut panel = div()
            .id("collection-panel")
            .absolute()
            .top(px(48.))
            .left(px(36.))
            .bg(c(th.paper()))
            .rounded(px(14.))
            .border_1()
            .border_color(c(th.line))
            .shadow_lg()
            .p(px(8.))
            .text_size(px(14.))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.stack.dismiss();
                cx.notify();
            }));
        let row = |id: &'static str| {
            div()
                .id(id)
                .flex()
                .items_center()
                .px(px(12.))
                .h(px(36.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(move |s| s.bg(al(c(th.ink), 0.08)))
        };
        if self.stack.preview {
            let n = &self.notes[*self.shown(cx).get(self.sel)?];
            panel = panel
                .w(px(width - 72.))
                .max_h(px(height - 82.))
                .overflow_y_scroll()
                .bg(c(th.note(n.color)))
                .p(px(24.))
                .text_size(px(16.))
                .line_height(px(24.))
                .child(n.text.clone());
        } else if let Some(trash) = &self.stack.trash {
            panel = panel
                .w(px(width - 72.))
                .max_h(px(height - 82.))
                .overflow_y_scroll()
                .child(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if trash.is_empty() {
                            ui::EMPTY_TRASH.get()
                        } else {
                            ui::DELETED.get()
                        }),
                );
            for (i, item) in trash.iter().enumerate() {
                let title = if item.title.is_empty() {
                    ui::UNTITLED.get()
                } else {
                    &item.title
                };
                let entry = item.clone();
                panel = panel.child(
                    div()
                        .id(("restore-card", i))
                        .flex()
                        .justify_between()
                        .items_center()
                        .rounded(px(8.))
                        .px(px(12.))
                        .py(px(8.))
                        .gap(px(12.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(al(c(th.ink), 0.08)))
                        .child(
                            div()
                                .overflow_hidden()
                                .child(div().truncate().child(title.to_owned()))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(c(th.ink2))
                                        .child(when(item.time)),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(c(th.link))
                                .child(ui::RESTORE.get()),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| s.restore_card(&entry, w, cx)),
                        ),
                );
            }
        } else {
            let mut colors = div().flex().px(px(8.)).py(px(6.)).gap(px(5.));
            for i in 0..self.prefs.ncards {
                let selected = self.stack.color == Some(i);
                colors = colors.child(
                    div()
                        .id(("filter-color", i))
                        .size(px(27.))
                        .p(px(3.))
                        .rounded_full()
                        .border_1()
                        .border_color(if selected {
                            c(th.ink)
                        } else {
                            transparent_black()
                        })
                        .cursor_pointer()
                        .hover(move |s| s.border_color(c(th.ink2)))
                        .child(
                            div()
                                .size_full()
                                .rounded_full()
                                .border_1()
                                .border_color(c(th.line))
                                .bg(c(th.note(i))),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| {
                                s.stack.color = (!selected).then_some(i);
                                s.sel = 0;
                                s.refilter(w, cx);
                            }),
                        ),
                );
            }
            panel = panel
                .w(px((32. * self.prefs.ncards as f32 + 32.).max(248.)))
                .child(
                    row("all-cards")
                        .child(format!(
                            "{}  {}",
                            if self.stack.filtered() { "○" } else { "✓" },
                            ui::ALL_CARDS.get()
                        ))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, w, cx| {
                                s.stack.reset_filters();
                                s.sel = 0;
                                s.refilter(w, cx);
                            }),
                        ),
                )
                .child(
                    row("favorites")
                        .child(format!(
                            "{}  {}",
                            if self.stack.starred { "★" } else { "☆" },
                            ui::FAVORITES.get()
                        ))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, w, cx| {
                                s.stack.starred = !s.stack.starred;
                                s.sel = 0;
                                s.refilter(w, cx);
                            }),
                        ),
                )
                .child(colors)
                .child(
                    div()
                        .mx(px(10.))
                        .my(px(4.))
                        .h(px(1.))
                        .bg(al(c(th.ink), 0.14)),
                )
                .child(
                    row("trash")
                        .justify_between()
                        .child(ui::DELETED.get())
                        .child("›")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, w, cx| {
                                s.stack.menu = false;
                                match collection::deleted(&s.dir) {
                                    Ok(v) => s.stack.trash = Some(v),
                                    Err(_) => s.show_toast(ui::TRASH_ERROR.get(), w, cx),
                                }
                                cx.notify();
                            }),
                        ),
                );
        }
        Some(panel.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{Note, Stack};

    #[test]
    fn fallback_ignores_exact_hits_outside_combined_filters() {
        let mut stack = Stack {
            starred: true,
            color: Some(1),
            ..Default::default()
        };
        stack.favorites.extend(["a".to_string(), "b".to_string()]);
        let notes = [
            Note::new("a".into(), 1, "Привет".into(), 0),
            Note::new("b".into(), 0, "ghbdtn".into(), 0),
            Note::new("c".into(), 1, "ghbdtn".into(), 0),
        ];
        let hits = crate::search::filtered(notes.iter().filter(|n| stack.includes(n)), "ghbdtn");
        assert_eq!(hits["a"], "привет");
        stack.reset_filters();
        assert!(notes.iter().all(|n| stack.includes(n)));
    }
}
