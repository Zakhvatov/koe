use super::{Action, Config, Msg, Proxy};
use nsh_base::{input, select, SelectItem, SelectValue};
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub struct Ui {
    pub proxy: Stored<Proxy>,
    pub bg: u32,
    pub surface: u32,
    pub raised: u32,
    pub field: u32,
    pub track: u32,
    pub border: u32,
    pub line: u32,
    pub input: u32,
    pub fg: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent: u32,
    pub ok: u32,
    pub danger: u32,
    pub tint: u32,
    pub segmented: u32,
    pub thumb: u32,
}
pub fn row(gap: f32) -> View {
    view().flex_row().items_center().gap(px(gap))
}
pub fn col(gap: f32) -> View {
    view().flex_col().gap(px(gap))
}
pub fn label(s: impl Into<String>, size: f32, color: u32) -> Text {
    text(s.into())
        .font_family("Inter")
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(size))
        .line_height(px(size + 4.))
        .text_color(rgb(color))
}
pub fn mono(s: impl Into<String>, size: f32, color: u32) -> Text {
    label(s, size, color).font_family("JetBrains Mono")
}
pub fn dot(color: u32, size: f32) -> View {
    view().size(px(size)).rounded_full().bg(rgb(color))
}
impl Ui {
    pub fn new(proxy: Stored<Proxy>, dark: bool) -> Self {
        if dark {
            Self {
                proxy,
                bg: 0x0c0e12,
                surface: 0x13161c,
                raised: 0x1c2028,
                field: 0x0b0d11,
                track: 0x272c36,
                border: 0x252a34,
                line: 0x1d212a,
                input: 0x2e3440,
                fg: 0xf2f4f8,
                muted: 0x949cab,
                faint: 0x6c7384,
                accent: 0x7c6ef6,
                ok: 0x4ade80,
                danger: 0xfb7185,
                tint: 0x24213d,
                segmented: 0x0b0d11,
                thumb: 0x252a34,
            }
        } else {
            Self {
                proxy,
                bg: 0xf6f7f9,
                surface: 0xffffff,
                raised: 0xf1f3f6,
                field: 0xffffff,
                track: 0xdce0e6,
                border: 0xdce0e7,
                line: 0xeaedf2,
                input: 0xcfd5df,
                fg: 0x11141a,
                muted: 0x5a6272,
                faint: 0x788192,
                accent: 0x5b4ce0,
                ok: 0x15803d,
                danger: 0xdc2626,
                tint: 0xeeeaff,
                segmented: 0xebeef3,
                thumb: 0xffffff,
            }
        }
    }
    pub fn send(self, msg: Msg) {
        self.proxy.with(|proxy| {
            let _ = proxy.send_event(msg);
        });
    }
    pub fn action(self, a: Action) {
        self.send(Msg::Ui(a));
    }
    pub fn edit(self, edit: impl FnOnce(&mut Config) + Send + 'static) {
        self.action(Action::Edit {
            edit: Box::new(edit),
            refresh: true,
        });
    }
    pub fn live(self, edit: impl FnOnce(&mut Config) + Send + 'static) {
        self.action(Action::Edit {
            edit: Box::new(edit),
            refresh: false,
        });
    }
    pub fn title(self, s: impl Into<String>) -> Text {
        label(s, 12.5, self.fg)
    }
    pub fn sub(self, s: impl Into<String>) -> Text {
        label(s, 11., self.muted).font_weight(FontWeight::NORMAL)
    }
    pub fn legend(self, title: &str, sub: &str) -> View {
        col(1.)
            .flex_1()
            .min_w(px(0.))
            .child(self.title(title))
            .when(!sub.is_empty(), |v| v.child(self.sub(sub)))
    }
    pub fn card(self) -> View {
        col(0.)
            .flex_none()
            .bg(rgb(self.surface))
            .border_1()
            .border_color(rgb(self.border))
            .rounded(px(10.))
            .overflow_hidden()
    }
    pub fn section(self, name: &str, meta: &str, body: View) -> View {
        col(5.)
            .flex_none()
            .child(
                row(4.)
                    .justify_between()
                    .px(px(3.))
                    .child(label(name, 11.5, self.muted).font_weight(FontWeight::SEMIBOLD))
                    .when(!meta.is_empty(), |v| v.child(label(meta, 10.5, self.faint))),
            )
            .child(body)
    }
    pub fn line(self, separator: bool) -> View {
        row(8.)
            .flex_none()
            .justify_between()
            .min_h(px(40.))
            .px(px(12.))
            .py(px(9.))
            .when(separator, |r| r.border_t_1().border_color(rgb(self.line)))
    }
    pub fn block(self) -> View {
        col(7.)
            .flex_none()
            .px(px(12.))
            .py(px(9.))
            .border_t_1()
            .border_color(rgb(self.line))
    }
    pub fn badge(self, s: impl Into<String>, color: u32) -> View {
        row(4.)
            .h(px(20.))
            .px(px(7.))
            .bg(rgb(self.raised))
            .rounded_full()
            .child(label(s, 10.5, color).truncate())
    }
    pub fn button(self, name: &str, click: impl Fn() + 'static) -> View {
        row(4.)
            .flex_none()
            .h(px(26.))
            .px(px(9.))
            .justify_center()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(self.input))
            .bg(rgb(self.raised))
            .hover(move |s| s.border_color(rgb(self.accent)))
            .cursor_pointer()
            .child(label(name, 11.5, self.fg))
            .on_press(click)
    }
    pub fn small(self, name: &str, color: u32, click: impl Fn() + 'static) -> View {
        row(3.)
            .h(px(23.))
            .px(px(5.))
            .rounded(px(5.))
            .hover(move |s| s.bg(rgb(self.raised)))
            .cursor_pointer()
            .child(label(name, 11., color))
            .on_press(click)
    }
    pub fn primary(self, name: &str, click: impl Fn() + 'static) -> View {
        row(4.)
            .flex_none()
            .h(px(26.))
            .px(px(10.))
            .rounded(px(6.))
            .bg(rgb(self.accent))
            .hover(|s| s.opacity(0.85))
            .cursor_pointer()
            .child(label(name, 11.5, 0xffffff).font_weight(FontWeight::SEMIBOLD))
            .on_press(click)
    }
    pub fn switch(self, on: bool, set: fn(&mut Config, bool)) -> View {
        row(0.)
            .flex_none()
            .w(px(30.))
            .h(px(17.))
            .px(px(2.))
            .rounded_full()
            .bg(rgb(if on { self.accent } else { self.track }))
            .when(on, |v| v.justify_end())
            .cursor_pointer()
            .child(dot(0xffffff, 13.))
            .on_press(move || self.edit(move |c| set(c, !on)))
    }
    pub fn segments(
        self,
        names: &[&str],
        selected: usize,
        full: bool,
        click: impl Fn(usize) + Copy + 'static,
    ) -> View {
        row(2.)
            .p(px(2.))
            .border_1()
            .rounded(px(8.))
            .border_color(rgb(self.line))
            .bg(rgb(self.segmented))
            .when(full, |v| v.w_full())
            .children(names.iter().enumerate().map(|(i, name)| {
                let active = i == selected;
                row(4.)
                    .justify_center()
                    .h(px(if full { 26. } else { 21. }))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(full, |v| v.flex_1())
                    .when(!full, |v| v.px(px(7.)))
                    .when(active, |v| v.bg(rgb(self.thumb)))
                    .when(!active, |v| v.hover(move |s| s.bg(rgb(self.raised))))
                    .child(
                        label(
                            *name,
                            if full { 12. } else { 11. },
                            if active { self.fg } else { self.muted },
                        )
                        .truncate(),
                    )
                    .on_press(move || click(i))
            }))
    }
    pub fn pick(
        self,
        width: f32,
        names: &[&str],
        selected: usize,
        click: impl Fn(usize) + 'static,
    ) -> impl IntoElement {
        let items = names
            .iter()
            .enumerate()
            .map(|(i, name)| SelectItem::new(i.to_string(), name.to_string()))
            .collect::<Vec<_>>();
        let name = names.get(selected).copied().unwrap_or("Выбрать");
        let trigger = row(4.)
            .w(px(width))
            .h(px(26.))
            .px(px(8.))
            .border_1()
            .border_color(rgb(self.input))
            .rounded(px(6.))
            .bg(rgb(self.field))
            .hover(move |s| s.border_color(rgb(self.accent)))
            .cursor_pointer()
            .child(label(name, 11.5, self.fg).flex_1().truncate())
            .child(label("⌄", 12., self.muted));
        select()
            .items(items)
            .value(SelectValue::from(selected.to_string()))
            .trigger(trigger)
            .popup_style(move |s| {
                s.bg(rgb(self.surface))
                    .border_1()
                    .border_color(rgb(self.input))
                    .rounded(px(8.))
                    .p(px(4.))
            })
            .list_style(|s| s.max_h(px(200.)))
            .item_class("hover:bg-[#7c6ef633]")
            .item_style(move |s| {
                s.px(px(8.))
                    .py(px(6.))
                    .rounded(px(5.))
                    .text_color(rgb(self.fg))
                    .text_size(px(12.))
            })
            .on_change(move |v: &Option<SharedString>| {
                if let Some(i) = v.as_ref().and_then(|v| v.parse().ok()) {
                    click(i);
                }
            })
    }
    pub fn field(self, value: &str, hint: &str, change: impl Fn(&str) + 'static) -> Input {
        input()
            .default_value(value.to_string())
            .placeholder(hint.to_string())
            .placeholder_color(rgb(self.faint))
            .h(px(27.))
            .px(px(8.))
            .text_size(px(12.))
            .text_color(rgb(self.fg))
            .font_family("Inter")
            .bg(rgb(self.field))
            .border_1()
            .border_color(rgb(self.input))
            .rounded(px(7.))
            .focus(move |s| s.border_color(rgb(self.accent)))
            .on_change(change)
    }
}
