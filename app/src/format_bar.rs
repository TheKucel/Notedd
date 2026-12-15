//! Contextual formatting for mouse selections. The editor keeps keyboard focus.
use super::*;

impl Editor {
    pub(super) fn format_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.show_format
            || self.selecting
            || self.single
            || self.marked.is_some()
            || !self.focus.is_focused(window)
            || self.core.collapsed()
        {
            return None;
        }
        let active = self.core.selection_style(self.raw)?;
        let (s, e) = self.core.sel();
        let (x, y, _) = self.layout.point_of(s);
        let (end_x, end_y, lh) = self.layout.point_of(e);
        let offset = self.pad_top + f32::from(self.scroll.offset().y);
        let size = self.scroll.bounds().size;
        let visible = f32::from(size.height);
        let (top, bottom) = (y + offset, end_y + lh + offset);
        if bottom < 0. || top > visible {
            return None;
        }
        let bar_y = if top >= 44. {
            top - 42.
        } else if bottom + 44. <= visible {
            bottom + 6.
        } else {
            return None;
        };
        let mid = if y == end_y { (x + end_x) * 0.5 } else { x };
        let bar_x = (self.pad + mid - 84.).clamp(8., (f32::from(size.width) - 176.).max(8.));
        let th = Theme::from_app(&self.app);
        let mut bar = div()
            .id("format-bar")
            .absolute()
            .left(px(bar_x))
            .top(px(bar_y))
            .flex()
            .items_center()
            .p(px(4.))
            .rounded(px(11.))
            .shadow_md()
            .occlude()
            .bg(th.dark)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            );
        for (i, bit) in [BOLD, ITALIC, STRIKE, CODE, HIGHLIGHT]
            .into_iter()
            .enumerate()
        {
            let selected = active & bit != 0;
            let icon = crate::folder::MENU_GLYPHS[i + 5];
            let ink = if selected { th.dark } else { th.on_dark };
            let button = div()
                .id(("format", i))
                .w(px(32.))
                .h(px(28.))
                .rounded(px(7.))
                .cursor_pointer()
                .when(selected, |b| b.bg(th.on_dark))
                .hover(move |b| b.bg(al_(th.on_dark, if selected { 0.85 } else { 0.16 })))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |e, _, w, cx| {
                        cx.stop_propagation();
                        e.mark(bit, w, cx);
                        e.show_format = true;
                        e.reveal = false;
                    }),
                )
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, _| {
                            crate::folder::glyph(
                                w,
                                icon,
                                f32::from(bounds.origin.x) + 16.,
                                f32::from(bounds.origin.y) + 14.,
                                16.,
                                1.45,
                                ink,
                                false,
                            );
                        },
                    )
                    .size_full(),
                );
            bar = bar.child(button);
        }
        Some(bar.into_any_element())
    }
}
