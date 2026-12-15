//! The editor view: keyboard, mouse, IME and painting on top of `notedd_editor::Core`.

#[path = "format_bar.rs"]
mod format_bar;
use crate::layout::{self, Layout, ShapeCache, Theme};
use crate::theme::AppTheme;
use crate::pictures::Pictures;
use crate::sessions::{Session, Sessions};
use gpui::prelude::FluentBuilder;
use gpui::*;
use notedd_editor::model::{Block, Doc, Kind, Pos, BOLD, CODE, HIGHLIGHT, ITALIC, STRIKE};
use notedd_editor::{Core, LineEdit};
use notedd_editor::core::PairAction;

const LINE_CLIPBOARD: &str = "notedd.line.v1";
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use crate::scroll::{Glide, reveal_offset};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    editor,
    [
        MoveLineUp, MoveLineDown, DuplicateUp, DuplicateDown, DeleteLines,
        Backspace, Delete, Enter, ShiftEnter, CtrlEnter, Left, Right, Up, Down, SelectLeft, SelectRight, SelectUp, SelectDown,
        WordLeft, WordRight, SelectWordLeft, SelectWordRight, Home, End, SelectHome, SelectEnd, DocStart, DocEnd,
        SelectDocStart, SelectDocEnd, SelectAll, Copy, Cut, Paste, Undo, Redo, Bold, Italic, Strike, Highlight, Code,
        DeleteWordBack, DeleteWordForward, DeleteLineBack, Cancel, PageUp, PageDown, SelectPageUp, SelectPageDown, Indent, Outdent,
    ]
);

pub fn bind_keys(cx: &mut App) {
    let c = Some("Editor");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("enter", Enter, c),
        KeyBinding::new("shift-enter", ShiftEnter, c),
        KeyBinding::new("secondary-enter", CtrlEnter, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new("ctrl-left", WordLeft, c),
        KeyBinding::new("ctrl-right", WordRight, c),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, c),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new("shift-home", SelectHome, c),
        KeyBinding::new("shift-end", SelectEnd, c),
        KeyBinding::new("ctrl-home", DocStart, c),
        KeyBinding::new("ctrl-end", DocEnd, c),
        KeyBinding::new("ctrl-shift-home", SelectDocStart, c),
        KeyBinding::new("ctrl-shift-end", SelectDocEnd, c),
        KeyBinding::new("alt-up", MoveLineUp, c),
        KeyBinding::new("alt-down", MoveLineDown, c),
        KeyBinding::new("alt-shift-up", DuplicateUp, c),
        KeyBinding::new("alt-shift-down", DuplicateDown, c),
        KeyBinding::new("secondary-d", DuplicateDown, c),
        KeyBinding::new("secondary-shift-k", DeleteLines, c),
        KeyBinding::new("secondary-a", SelectAll, c),
        KeyBinding::new("secondary-c", Copy, c),
        KeyBinding::new("ctrl-insert", Copy, c),
        KeyBinding::new("secondary-x", Cut, c),
        KeyBinding::new("shift-delete", Cut, c),
        KeyBinding::new("secondary-v", Paste, c),
        KeyBinding::new("shift-insert", Paste, c),
        KeyBinding::new("secondary-z", Undo, c),
        KeyBinding::new("ctrl-y", Redo, c),
        KeyBinding::new("secondary-shift-z", Redo, c),
        KeyBinding::new("secondary-b", Bold, c),
        KeyBinding::new("secondary-i", Italic, c),
        KeyBinding::new("secondary-shift-s", Strike, c),
        KeyBinding::new("secondary-shift-x", Strike, c),
        KeyBinding::new("secondary-e", Code, c),
        KeyBinding::new("ctrl-backspace", DeleteWordBack, c),
        KeyBinding::new("ctrl-delete", DeleteWordForward, c),
        KeyBinding::new("tab", Indent, c),
        KeyBinding::new("shift-tab", Outdent, c),
        KeyBinding::new("pageup", PageUp, c),
        KeyBinding::new("pagedown", PageDown, c),
        KeyBinding::new("shift-pageup", SelectPageUp, c),
        KeyBinding::new("shift-pagedown", SelectPageDown, c),
        KeyBinding::new("escape", Cancel, c),
    ]);
    // the Mac moves by word with Option and to the line or document edge with Cmd
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("alt-left", WordLeft, c),
        KeyBinding::new("alt-right", WordRight, c),
        KeyBinding::new("alt-shift-left", SelectWordLeft, c),
        KeyBinding::new("alt-shift-right", SelectWordRight, c),
        KeyBinding::new("cmd-left", Home, c),
        KeyBinding::new("cmd-right", End, c),
        KeyBinding::new("cmd-shift-left", SelectHome, c),
        KeyBinding::new("cmd-shift-right", SelectEnd, c),
        KeyBinding::new("cmd-up", DocStart, c),
        KeyBinding::new("cmd-down", DocEnd, c),
        KeyBinding::new("cmd-shift-up", SelectDocStart, c),
        KeyBinding::new("cmd-shift-down", SelectDocEnd, c),
        KeyBinding::new("alt-backspace", DeleteWordBack, c),
        KeyBinding::new("alt-delete", DeleteWordForward, c),
        KeyBinding::new("cmd-backspace", DeleteLineBack, c),
    ]);
}

/// With NOTEDD_DEBUG set, key presses and paste results go to notedd-debug.txt in the temp folder.
pub fn debug_log(line: &str) {
    if std::env::var_os("NOTEDD_DEBUG").is_none() { return; }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("notedd-debug.txt")) { let _ = writeln!(f, "{line}"); }
}

fn al_(mut c: Hsla, o: f32) -> Hsla { c.a *= o; c }

/// What stands beside each list item: a bullet that changes with the level, or the item's number.
fn list_markers(blocks: &[Block]) -> Vec<Option<String>> {
    const BULLETS: [&str; 4] = ["•", "◦", "▪", "•"];
    let (levels, numbers) = (notedd_editor::model::levels(blocks), notedd_editor::model::numbering(blocks));
    blocks.iter().enumerate().map(|(i, b)| match b.kind {
        Kind::Bullet => Some(BULLETS[(levels[i] as usize).min(BULLETS.len() - 1)].to_string()),
        Kind::Number => Some(format!("{}.", numbers[i])),
        _ => None,
    }).collect()
}

fn floor(text: &str, mut byte: usize) -> usize {
    byte = byte.min(text.len());
    while !text.is_char_boundary(byte) { byte -= 1; }
    byte
}
fn to16(text: &str, byte: usize) -> usize { text[..floor(text, byte)].encode_utf16().count() }
fn from16(text: &str, u: usize) -> usize {
    let mut n = 0;
    for (i, c) in text.char_indices() {
        if n >= u { return i; }
        n += c.len_utf16();
    }
    text.len()
}

/// The link target written around byte `off` of a Markdown line: `[text](url)`, `![](path)`, `<url>` or a bare URL.
fn raw_url_at(text: &str, off: usize) -> Option<String> {
    let off = floor(text, off);
    let start = text[..off].rfind(char::is_whitespace).map_or(0, |i| i + 1);
    let end = text[off..].find(char::is_whitespace).map_or(text.len(), |i| off + i);
    let word = &text[start..end];
    if let Some(i) = word.find("](") {
        let rest = &word[i + 2..];
        let url = rest.split(|c| c == ')' || c == ' ').next()?;
        return (!url.is_empty()).then(|| url.to_string());
    }
    let url = word.trim_matches(|c: char| matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | ',' | '.' | ';' | '!' | '?'));
    let lower = url.to_ascii_lowercase();
    ["http://", "https://", "www.", "mailto:"].iter().any(|p| lower.starts_with(p)).then(|| url.to_string())
}

#[derive(Clone, Copy)]
struct FindOrigin {
    anchor: Pos,
    head: Pos,
    scroll: Point<Pixels>,
    downstream: bool,
}

fn logical_line(text: &str, off: usize) -> Range<usize> {
    let start = text[..off].rfind('\n').map_or(0, |i| i + 1);
    let end = text[off..].find('\n').map_or(text.len(), |n| off + n);
    start..end
}

// Home alternates between the first non-space and the actual left edge.
// Wrapped continuations already have a visual edge of their own.
fn home_offset(text: &str, start: usize, head: usize) -> usize {
    if start > 0 && !text[..start].ends_with('\n') { return start; }
    let line = &text[logical_line(text, start)];
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    if indent == line.len() || head == start + indent { start } else { start + indent }
}

pub struct Editor {
    core: Core,
    pub sessions: Sessions,
    focus: FocusHandle,
    scroll: ScrollHandle,
    glide: Option<Glide>,
    check_pulse: Option<(usize, Instant)>,
    cache: ShapeCache,
    pics: Pictures,
    folds: crate::folds::Folds,
    layout: Rc<Layout>,
    /// Origin of the document in window coordinates (captured while painting).
    origin: Point<Pixels>,
    goal_x: Option<f32>,
    downstream: bool,
    marked: Option<(usize, Range<usize>)>,
    selecting: bool,
    show_format: bool,
    /// double/triple click held: the word or line first picked, and the click count; a drag grows by that unit
    sel_unit: Option<(Pos, Pos, usize)>,
    /// dragging a picture's corner: block, pointer x, width and height at the start, changed yet
    img_drag: Option<(usize, f32, f32, f32, bool)>,
    hover_img: Option<usize>,
    reveal: bool,
    caret_visible: bool,
    blink: Option<Task<()>>,
    pub single: bool,
    /// Markdown mode: the note's source, one plain paragraph per line, markup shown as typed.
    pub raw: bool,
    pub app: AppTheme,
    pub scale: f32,
    pub pad: f32,
    pub pad_top: f32,
    /// the width the shell gives this editor, so a resize does not wait for last frame's bounds
    pub avail: Option<f32>,
    pub find: String,
    find_origin: Option<FindOrigin>,
    pub placeholder: SharedString,
    pub autofocus: bool,
}

#[derive(Clone, Debug)]
pub enum EditorEvent { OpenMarkdown(PathBuf), Changed, Submit { backwards: bool }, Cancel, Nav(i32), UndoEmpty }
impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle { self.focus.clone() }
}

pub(crate) struct PaintData {
    layout: Rc<Layout>,
    pulse: Option<(usize, f32)>,
    th: Theme,
    sel: (Pos, Pos),
    collapsed: bool,
    head: Pos,
    downstream: bool,
    caret: bool,
    /// the editor has the keyboard (the caret may be in its off phase)
    focused: bool,
    markers: Vec<Option<String>>,
    kinds: Vec<Kind>,
    width: f32,
    scale: f32,
    finds: Vec<(usize, usize, usize)>,
    hover_img: Option<usize>,
    /// the find match the selection sits on: its index in `finds` and its text
    cur: Option<(usize, String)>,
    placeholder: Option<ShapedLine>,
    /// blocks starting below this (document y) are not drawn: they are out of sight
    vis_bottom: f32,
}

impl Editor {
    pub fn new(single: bool, app: AppTheme, cx: &mut Context<Self>) -> Editor {
        Editor {
            sessions: Sessions::default(),
            core: if single { Core::new(Doc { blocks: vec![Block::para("")] }) } else { Core::from_markdown("") },
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            glide: None, check_pulse: None,
            cache: ShapeCache::default(),
            pics: Pictures::new(PathBuf::new()),
            folds: Default::default(),
            layout: Rc::new(Layout::default()),
            origin: Point::default(),
            goal_x: None,
            downstream: false,
            marked: None,
            show_format: false, selecting: false, sel_unit: None, img_drag: None, hover_img: None,
            reveal: false,
            caret_visible: true,
            blink: None,
            single,
            raw: false,
            app,
            scale: 1.,
            pad: 0.,
            pad_top: 0.,
            avail: None,
            find: String::new(),
            find_origin: None,
            placeholder: SharedString::default(),
            autofocus: false,
        }
    }

    pub fn open_note(&mut self, path: PathBuf, src: &str, raw: bool) {
        let dir = path.parent().map(PathBuf::from).unwrap_or_default();
        let leaving = Session {
            folds: std::mem::take(&mut self.folds),
            core: std::mem::replace(&mut self.core, Core::from_markdown("")),
            scroll: self.scroll.offset(),
            downstream: self.downstream,
        };
        self.glide = None;
        self.check_pulse = None;
        self.show_format = false;
        self.raw = raw;
        self.find.clear();
        self.find_origin = None;
        self.selecting = false;
        self.sel_unit = None;
        self.img_drag = None;
        self.hover_img = None;
        self.marked = None;
        self.goal_x = None;
        self.reveal = false;
        self.layout = Rc::new(Layout::default());
        if let Some(saved) = self.sessions.switch(path, src, raw, leaving) {
            self.core = saved.core;
            self.folds = saved.folds;
            // Typing after a note switch starts a separate undo step.
            self.core.set_selection(self.core.anchor, self.core.head);
            self.downstream = saved.downstream;
            self.scroll.set_offset(saved.scroll);
            self.pics = Pictures::new(dir);
        } else {
            self.set_markdown(src, dir);
        }
    }

    pub fn set_markdown(&mut self, src: &str, dir: PathBuf) {
        self.glide = None;
        self.check_pulse = None;
        self.show_format = false;
        self.folds = Default::default();
        self.core = if self.single { Core::new(Doc { blocks: vec![Block::para(src)] }) }
            else if self.raw { Core::new(Doc { blocks: src.replace("\r\n", "\n").split('\n').map(Block::para).collect() }) }
            else { Core::from_markdown(src) };
        self.pics = Pictures::new(dir);
        self.marked = None;
        self.goal_x = None; self.downstream = false;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
    pub fn markdown(&self) -> String {
        if self.single { self.core.doc.blocks[0].text() }
        else if self.raw { self.core.doc.blocks.iter().map(|b| b.text()).collect::<Vec<_>>().join("\n") }
        else { self.core.markdown() }
    }

    /// Text typed or pasted in Markdown mode: no shortcuts, newlines split lines.
    fn type_raw(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if text.contains('\n') {
            self.core.insert_blocks(text.split('\n').map(Block::para).collect());
        } else {
            self.core.insert_raw(&text);
        }
    }

    fn mark(&mut self, bit: u8, window: &mut Window, cx: &mut Context<Self>) {
        if self.single { return; }
        if self.raw {
            if !self.core.format_source(bit) { return; }
        } else { self.core.toggle_mark(bit); }
        self.changed(window, cx);
    }

    /// Ctrl+Enter in Markdown mode: the line's task box ticks or unticks.
    fn toggle_task_raw(&mut self) {
        let b = self.core.head.block;
        let t = self.core.doc.blocks[b].text();
        let lead = t.len() - t.trim_start().len();
        let rest = &t[lead..];
        let (from, to) = if rest.starts_with("- [ ] ") { ("- [ ] ", "- [x] ") }
            else if rest.starts_with("- [x] ") || rest.starts_with("- [X] ") { ("- [x] ", "- [ ] ") }
            else { return };
        let head = self.core.head;
        self.core.set_selection(Pos::new(b, lead), Pos::new(b, lead + from.len()));
        self.core.insert_raw(to);
        self.core.set_selection(head, head);
    }

    /// The link (or picture) under a document position, ready to open.
    fn link_at(&self, p: Pos) -> Option<String> {
        let b = self.core.doc.blocks.get(p.block)?;
        let link: String = if let Kind::Image(path) = &b.kind {
            notedd_editor::model::image_parts(path).0.to_string()
        } else if self.raw {
            raw_url_at(&b.text(), p.off)?
        } else {
            let m = b.marks_of(p.off).filter(|m| m.link.is_some()).or_else(|| p.off.checked_sub(1).and_then(|o| b.marks_of(o)))?;
            m.link.as_deref()?.to_string()
        };
        let lower = link.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") { return Some(link); }
        if lower.starts_with("www.") { return Some(format!("https://{link}")); }
        self.pics.resolve(&link).map(|f| f.to_string_lossy().to_string())
    }
    pub fn text(&self) -> String { self.core.doc.blocks[0].text() }
    pub fn is_empty(&self) -> bool { self.core.doc.blocks.iter().all(|b| b.is_empty() && !b.kind.is_image()) }
    pub fn focus(&self, window: &mut Window) { window.focus(&self.focus); }
    pub fn select_all_text(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.core.select_all(); self.moved(window, cx); }
    pub fn go_to_end(&mut self, window: &mut Window, cx: &mut Context<Self>) { let e = self.core.doc.end(); self.core.set_selection(e, e); self.moved(window, cx); }
    pub fn is_focused(&self, window: &Window) -> bool { self.focus.is_focused(window) }
    pub fn request_focus(&mut self, cx: &mut Context<Self>) { self.autofocus = true; cx.notify(); }
    fn handle_enter(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.single {
            cx.emit(EditorEvent::Submit { backwards });
            return;
        }
        self.marked = None;
        self.core.enter();
        self.changed(window, cx);
    }

    pub fn begin_find(&mut self) -> Option<String> {
        self.glide = None;
        self.find_origin = Some(FindOrigin {
            anchor: self.core.anchor, head: self.core.head,
            scroll: self.scroll.offset(), downstream: self.downstream,
        });
        let (a, b) = self.core.sel();
        if a == b || a.block != b.block { return None; }
        let text = self.head_text();
        let selected = &text[a.off..b.off];
        (!selected.contains('\n') && !selected.trim().is_empty()).then(|| selected.to_string())
    }

    pub fn set_find(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.find = query;
        if self.find_origin.is_none() { self.begin_find(); }
        let origin = self.find_origin.unwrap();
        let start = origin.anchor.min(origin.head);
        let hits = self.matches();
        let hit = hits.iter().find(|&&(b, a, _)| Pos::new(b, a) >= start).or(hits.first());
        if let Some(&(b, a, z)) = hit {
            self.core.set_selection(Pos::new(b, a), Pos::new(b, z));
            self.moved(window, cx);
        } else {
            self.core.set_selection(origin.anchor, origin.head);
            self.downstream = origin.downstream;
            self.reveal = false;
            self.scroll.set_offset(origin.scroll);
            cx.notify();
        }
    }

    pub fn end_find(&mut self) {
        self.find.clear();
        self.find_origin = None;
    }
    pub fn core(&self) -> &Core { &self.core }
    pub fn word_count(&self) -> usize { self.core.doc.blocks.iter().map(|b| b.text().split_whitespace().count()).sum() }
    pub fn do_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.marked = None; self.core.undo(); self.changed(window, cx); }
    pub fn do_redo(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.marked = None; self.core.redo(); self.changed(window, cx); }
    pub fn do_mark(&mut self, bit: u8, window: &mut Window, cx: &mut Context<Self>) { self.core.toggle_mark(bit); self.changed(window, cx); }
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) { self.core.insert_raw(text); self.changed(window, cx); }

    /// Matches of the find text: (block, start, end), in document order.
    pub fn matches(&self) -> Vec<(usize, usize, usize)> {
        let q = self.find.to_lowercase();
        let mut out = Vec::new();
        if q.is_empty() { return out; }
        for (i, b) in self.core.doc.blocks.iter().enumerate() {
            if b.kind.is_image() { continue; }
            let t = b.text();
            let l = t.to_lowercase();
            if l.len() != t.len() { continue; }
            let mut from = 0;
            while let Some(k) = l[from..].find(&q) {
                let a = from + k;
                out.push((i, a, a + q.len()));
                from = a + q.len().max(1);
            }
        }
        out
    }

    /// Select the next (or previous) match after the caret.
    pub fn find_step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let m = self.matches();
        if m.is_empty() { return; }
        let (s, e) = self.core.sel();
        let hit = if back {
            m.iter().rev().find(|(b, a, _)| Pos::new(*b, *a) < s).or(m.last())
        } else {
            m.iter().find(|(b, a, _)| (*b, *a) >= (e.block, e.off)).or(m.first())
        };
        if let Some(&(b, a, z)) = hit { self.core.set_selection(Pos::new(b, a), Pos::new(b, z)); self.moved(window, cx); }
    }

    // ---- bookkeeping ------------------------------------------------------------

    fn restart_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self.blink = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(530)).await;
                let ok = this.update_in(cx, |e, window, cx| {
                    if e.focus.is_focused(window) { e.caret_visible = !e.caret_visible; cx.notify(); }
                });
                if ok.is_err() { break; }
            }
        }));
    }

    /// The document changed: repaint, keep the caret visible, save soon.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_origin = None;
        self.check_pulse = None;
        self.folds.invalidate();
        self.moved(window, cx);
        cx.emit(EditorEvent::Changed);
    }

    /// Only the selection changed.
    fn moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.downstream = false;
        self.glide = None;
        self.show_format = false;
        self.reveal = true;
        self.restart_blink(window, cx);
        cx.notify();
    }

    fn head_text(&self) -> String { self.core.doc.blocks[self.core.head.block].text() }

    fn caret_xy(&self) -> (f32, f32, f32) { self.layout.caret_point(self.core.head, self.downstream) }

    /// The layout of the last frame still matches the document (events can arrive between a change and the next frame).
    fn fresh(&self) -> bool { self.layout.blocks.len() == self.core.doc.blocks.len() }

    fn to_doc(&self, p: Point<Pixels>) -> (f32, f32) { (f32::from(p.x - self.origin.x), f32::from(p.y - self.origin.y)) }

    // ---- movement ---------------------------------------------------------------

    fn set_head(&mut self, p: Pos, extend: bool, keep_goal: bool, window: &mut Window, cx: &mut Context<Self>) {
        let p = if !extend && self.folds.hidden_at(p.block) {
            let back = p.block < self.core.head.block;
            let mut i = p.block;
            while i > 0 && self.folds.hidden_at(i) { i -= 1; }
            let next = (p.block+1..self.core.doc.blocks.len()).find(|&j| !self.folds.hidden_at(j));
            if let Some(j) = next.filter(|_| !back) { Pos::new(j,0) }
            else { Pos::new(i, self.core.doc.blocks[i].len()) }
        } else { p };
        let goal = (self.goal_x, self.downstream);
        self.core.move_to(p, extend);
        self.moved(window, cx);
        if keep_goal { (self.goal_x, self.downstream) = goal; }
    }

    fn toggle_fold(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_some() || !self.fresh() || self.folds.marker(i).is_none() { return; }
        window.focus(&self.focus);
        self.folds.toggle(i);
        let (a,z) = self.core.sel();
        if self.folds.hidden_at(a.block) || self.folds.hidden_at(z.block) || (a.block <= i && z.block > i) {
            let p = Pos::new(i, self.core.doc.blocks[i].len());
            self.core.set_selection(p,p);
            self.moved(window,cx);
        }
        self.reveal = false;
        self.glide = None;
        cx.notify();
    }

    // At a fold boundary the first destructive keystroke exposes the target.
    fn expose_neighbor(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        if !self.core.collapsed() { return false; }
        let head = self.core.head;
        let p = if back { self.core.prev_pos(head) } else { self.core.next_pos(head) };
        if !self.folds.hidden_at(p.block) { return false; }
        self.folds.reveal((p,p));
        cx.notify();
        true
    }

    fn horizontal(&mut self, back: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (s, e) = self.core.sel();
        let p = if !extend && !self.core.collapsed() { if back { s } else { e } } else if back { self.core.prev_pos(self.core.head) } else { self.core.next_pos(self.core.head) };
        self.set_head(p, extend, false, window, cx);
    }

    fn word(&mut self, back: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let p = if back { self.core.word_left(self.core.head) } else { self.core.word_right(self.core.head) };
        self.set_head(p, extend, false, window, cx);
    }

    fn vertical(&mut self, up: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.single { cx.emit(EditorEvent::Nav(if up { -1 } else { 1 })); return; }
        self.vertical_by(up, extend, false, window, cx);
    }

    /// Tab / Shift+Tab: nest the list items under the caret one level deeper or shallower. In the
    /// Markdown view they indent the line by four spaces; anywhere else the key goes on to the window.
    fn tab(&mut self, deeper: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.single { cx.propagate(); return; }
        self.marked = None;
        if self.raw {
            if deeper && self.core.collapsed() {
                self.type_raw("    ");
                self.changed(window, cx);
            } else {
                self.edit_lines(if deeper { LineEdit::Indent } else { LineEdit::Outdent }, window, cx);
            }
        } else if self.core.change_indent(deeper) {
            self.changed(window, cx);
        } else {
            cx.propagate();
        }
    }

    /// PageUp / PageDown: the caret moves a view's height, keeping its column.
    fn page(&mut self, up: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.single { return; }
        self.vertical_by(up, extend, true, window, cx);
    }

    fn vertical_by(&mut self, up: bool, extend: bool, page: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.fresh() { return; }
        let head = self.core.head;
        let (x, y, lh) = self.caret_xy();
        let gx = *self.goal_x.get_or_insert(x);
        let target = if page {
            let step = (f32::from(self.scroll.bounds().size.height) - lh * 2.).max(lh);
            Some(y + if up { -step } else { step })
        } else {
            self.layout.adjacent_row(head.block, y, up)
        };
        self.downstream = false;
        let p = match target {
            Some(ty) if ty >= 0. => {
                let p = self.layout.pos_at(gx, ty);
                let (_, top, height) = self.layout.point_of(p);
                self.downstream = ty >= top + height;
                p
            }
            _ if up => Pos::new(0, 0),
            _ => self.core.doc.end(),
        };
        self.set_head(p, extend, true, window, cx);
    }

    fn line_edge(&mut self, end: bool, extend: bool, smart: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.fresh() { return; }
        let (_, y, lh) = self.caret_xy();
        let p = self.layout.pos_at(if end { 1e6 } else { -1e6 }, y + lh * 0.5);
        if p.block != self.core.head.block { return; }
        let p = if smart && !end && !self.single {
            let text = self.head_text();
            if !text.is_char_boundary(p.off) { return; }
            Pos::new(p.block, home_offset(&text, p.off, self.core.head.off))
        } else { p };
        self.set_head(p, extend, false, window, cx);
        self.downstream = !end && self.layout.point_of(p).1 < y - 0.5;
    }

    /// Select by word or logical line, including inside fenced code.
    fn unit_range(&self, p: Pos, clicks: usize) -> Option<(Pos, Pos)> {
        let b = &self.core.doc.blocks[p.block];
        if clicks >= 3 {
            let text = b.text();
            if !text.is_char_boundary(p.off) { return None; }
            let line = logical_line(&text, p.off);
            return Some((Pos::new(p.block, line.start), Pos::new(p.block, line.end)));
        }
        if b.kind.is_image() { return None; }
        let text = b.text();
        let (mut a, mut z) = (0, text.len());
        for (i, w) in text.split_word_bound_indices() {
            if p.off >= i && p.off <= i + w.len() { a = i; z = i + w.len(); if p.off < i + w.len() || w.chars().any(char::is_alphanumeric) { break; } }
        }
        Some((Pos::new(p.block, a), Pos::new(p.block, z)))
    }

    fn select_unit_at(&mut self, p: Pos, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((a, z)) = self.unit_range(p, clicks) else { return };
        self.core.set_selection(a, z);
        self.sel_unit = Some((a, z, clicks));
        self.selecting = true;
        self.moved(window, cx);
    }

    // Leave precise deltas to the platform, including its inertia.
    pub fn wheel(&mut self, ev: &ScrollWheelEvent, cx: &mut Context<Self>) {
        if !self.scroll.bounds().contains(&ev.position) { return; }
        if self.show_format { self.show_format = false; cx.notify(); }
        let ScrollDelta::Lines(lines) = ev.delta else { self.glide = None; return; };
        cx.stop_propagation();
        if lines.y.abs() <= lines.x.abs() { return; }
        let current = f32::from(self.scroll.offset().y);
        let limit = f32::from(self.scroll.max_offset().height);
        self.glide = Some(Glide::wheel(current, self.glide.as_ref(), lines.y * 23. * self.scale, limit, Instant::now()));
        self.reveal = false;
        cx.notify();
    }

    // ---- mouse ------------------------------------------------------------------

    fn on_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        self.glide = None;
        if !self.fresh() { return; }
        let (x, y) = self.to_doc(ev.position);
        let p = self.layout.pos_at(x, y);
        for (i, bb) in self.layout.blocks.iter().enumerate() {
            if let Some((_, w, h)) = &bb.img {
                if x >= w - 24. && x <= *w && y >= bb.y + h - 24. && y <= bb.y + h {
                    self.img_drag = Some((i, f32::from(ev.position.x), *w, *h, false));
                    return;
                }
            }
        }
        // Ctrl+click opens a link or a picture
        if (ev.modifiers.control || (cfg!(target_os = "macos") && ev.modifiers.platform)) && ev.click_count == 1 && !self.single {
            if let Some(url) = self.link_at(p) { cx.open_url(&url); return; }
        }
        let b = &self.layout.blocks[p.block];
        if let Kind::Todo(_) = self.core.doc.blocks[p.block].kind {
            if x >= b.x - 26. * self.scale && x < b.x - 4. * self.scale && y >= b.y && y < b.y + b.m.lh {
                // Clicking a task must not reveal the old caret elsewhere in the note.
                self.selecting = false;
                self.core.toggle_todo(p.block);
                self.check_pulse = Some((p.block, Instant::now()));
                self.find_origin = None;
                self.reveal = false;
                cx.emit(EditorEvent::Changed);
                cx.notify();
                return;
            }
        }
        self.marked = None;
        self.sel_unit = None;
        match ev.click_count {
            1 => {
                self.selecting = true;
                if ev.modifiers.shift { self.set_head(p, true, false, window, cx); }
                else { self.core.set_selection(p, p); self.moved(window, cx); }
                let (_, top, height) = self.layout.point_of(p);
                self.downstream = y >= top + height;
            }
            n => self.select_unit_at(p, n.min(3), window, cx),
        }
        // Do not shift the text under the pointer between clicks of a double-click.
        self.reveal = false;
    }

    fn on_move(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((i, x0, w0, h0, moved)) = self.img_drag {
            if ev.pressed_button != Some(MouseButton::Left) { self.img_drag = None; return; }
            let max = (self.layout.width).max(120.).min(w0 * 450. / h0.max(1.));
            let nw = (w0 + f32::from(ev.position.x) - x0).clamp(60., max.max(60.));
            self.core.set_image_width(i, Some(nw), !moved);
            self.img_drag = Some((i, x0, w0, h0, true));
            self.changed(window, cx);
            return;
        }
        // a release outside the note never reached on_up: no button down means no drag-select
        if ev.pressed_button != Some(MouseButton::Left) { self.selecting = false; }
        if self.fresh() && !self.selecting {
            let (x, y) = self.to_doc(ev.position);
            let hv = self.layout.blocks.iter().position(|b| b.img.as_ref().is_some_and(|(_, w, h)| x >= 0. && x <= *w && y >= b.y && y <= b.y + *h));
            if hv != self.hover_img { self.hover_img = hv; cx.notify(); }
        }
        if !self.selecting || !self.fresh() || ev.pressed_button != Some(MouseButton::Left) { return; }
        let (x, y) = self.to_doc(ev.position);
        let p = self.layout.pos_at(x, y);
        if let Some((a, z, n)) = self.sel_unit {
            // grow by whole words (or lines) around the one first picked
            let Some((ua, uz)) = self.unit_range(p, n) else { return };
            let (anchor, head) = if p < a { (z, ua) } else if p > z { (a, uz) } else { (a, z) };
            if (anchor, head) != (self.core.anchor, self.core.head) {
                self.core.set_selection(anchor, head);
                self.moved(window, cx);
            }
            return;
        }
        let (_, top, height) = self.layout.point_of(p);
        let downstream = y >= top + height;
        if p != self.core.head || self.downstream != downstream {
            self.set_head(p, true, false, window, cx);
            self.downstream = downstream;
        }
    }

    fn on_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting && !self.single && !self.core.collapsed() {
            self.show_format = true;
            cx.notify();
        }
        self.selecting = false;
        self.sel_unit = None;
        self.img_drag = None;
    }

    // ---- clipboard --------------------------------------------------------------

    fn selection_text(&self) -> String {
        if self.raw || self.single {
            // the source as it stands: no escaping
            let (s, e) = self.core.sel();
            return (s.block..=e.block).map(|i| {
                let t = self.core.doc.blocks[i].text();
                let a = if i == s.block { s.off } else { 0 };
                let z = if i == e.block { e.off } else { t.len() };
                t[a.min(z)..z].to_string()
            }).collect::<Vec<_>>().join("\n");
        }
        self.core.selection_markdown()
    }

    fn edit_lines(&mut self, command: LineEdit, window: &mut Window, cx: &mut Context<Self>) {
        if self.single || self.marked.is_some() { cx.propagate(); return; }
        if self.core.edit_lines(command) { self.changed(window, cx); }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.core.collapsed() {
            if !self.single {
                cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
                    self.core.clipboard_line(self.raw), LINE_CLIPBOARD.into(),
                ));
            }
        } else {
            let text = self.selection_text();
            if !text.is_empty() { cx.write_to_clipboard(ClipboardItem::new_string(text)); }
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_some() { return; }
        self.copy(&Copy, window, cx);
        if self.core.collapsed() {
            if !self.single { self.edit_lines(LineEdit::Delete, window, cx); }
        } else if self.core.delete_selection() {
            self.changed(window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { debug_log("paste: clipboard unreadable"); return };
        debug_log(&format!("paste: {} entries", item.entries().len()));
        self.marked = None;
        if self.single {
            if let Some(t) = item.text() { self.core.insert_blocks(vec![Block::para(&t.replace("\r\n", " ").replace(['\r', '\n'], " "))]); self.changed(window, cx); }
            return;
        }
        if self.core.collapsed() && item.metadata().map(String::as_str) == Some(LINE_CLIPBOARD) {
            if let Some(text) = item.text() {
                self.core.paste_line(&text.replace("\r\n", "\n"), self.raw);
                self.changed(window, cx);
                return;
            }
        }
        // Copied files and screenshots become pictures of the note.
        let mut links: Vec<String> = Vec::new();
        for entry in item.entries() {
            if let ClipboardEntry::Image(img) = entry {
                let ext = match img.format { ImageFormat::Jpeg => "jpg", ImageFormat::Gif => "gif", ImageFormat::Webp => "webp", _ => "png" };
                let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                if let Some(l) = self.pics.import_bytes(&format!("image-{stamp}"), ext, &img.bytes) { links.push(l); }
            }
        }
        let text = item.text();
        if links.is_empty() {
            if let Some(t) = &text {
                let files: Vec<_> = t.lines().filter(|l| !l.trim().is_empty()).map(|l| PathBuf::from(l.trim())).collect();
                if !files.is_empty() {
                    links = files.iter().filter_map(|f| self.pics.import_file(f)).collect();
                    if links.len() != files.len() { links.clear(); }
                }
            }
        }
        if self.raw {
            let t = if !links.is_empty() { links.iter().map(|l| format!("![]({l})")).collect::<Vec<_>>().join("\n") } else if let Some(t) = text { t } else { return };
            // A paste is one undo step, separate from the preceding typing.
            let text = t.replace("\r\n", "\n").replace('\r', "\n");
            self.core.insert_blocks(text.split('\n').map(Block::para).collect());
        } else if !links.is_empty() {
            for l in &links { self.core.insert_image(l); }
        } else if let Some(t) = text {
            self.core.paste_markdown(&t);
        } else { return; }
        self.changed(window, cx);
    }

    fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        if self.single { return; }
        if let Some(path) = paths.paths().iter().find(|p| notedd_core::store::is_markdown(p)) {
            cx.emit(EditorEvent::OpenMarkdown(path.clone()));
            return;
        }
        let mut any = false;
        for p in paths.paths() {
            let Some(l) = self.pics.import_file(p) else { continue };
            if self.raw { self.type_raw(&format!("![]({l})\n")); } else { self.core.insert_image(&l); }
            any = true;
        }
        if any { self.changed(window, cx); }
    }

    // ---- painting ---------------------------------------------------------------

    pub(crate) fn paint_doc(d: &PaintData, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let o = bounds.origin;
        let th = &d.th;
        let at = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
        let (s, e) = d.sel;
        // Backgrounds, selection, markers.
        for (i, b) in d.layout.blocks.iter().enumerate() {
            if b.y > d.vis_bottom { break; }
            if b.h == 0. { continue; }
            let kind = &d.kinds[i];
            let full = |x: f32, w: f32| Bounds::new(at(x, b.y), size(px(w), px(b.h)));
            let pic_w = b.img.as_ref().map_or(d.width, |p| p.1);
            match kind {
                Kind::Code(_) => fill_r(window, full(0., d.width), 6., th.code_bg),
                Kind::Quote => fill_r(window, full(4., 3.), 1.5, th.line),
                _ => {}
            }
            if i >= s.block && i <= e.block && !d.collapsed {
                match kind {
                    Kind::Image(_) => {
                        // Selected when the range reaches past it.
                        if (i > s.block || s.off == 0) && i < e.block {
                            fill_r(window, full(0., pic_w), 6., th.selection);
                        }
                    }
                    _ => {
                        let len = b.lines.last().map_or(0, |l| l.start + l.shaped.len());
                        let a = if i == s.block { s.off } else { 0 };
                        let z = if i == e.block { e.off } else { len };
                        for (x, y, w, h) in d.layout.rects(i, a, z, i < e.block) {
                            let bh = (b.m.size * 1.3).min(h);
                            fill_r(window, Bounds::new(at(x, y + (h - bh) / 2.), size(px(w), px(bh))), 0., th.selection);
                        }
                    }
                }
            }
            if d.collapsed && d.head.block == i && kind.is_image() && d.focused {
                ring_r(window, full(0., pic_w), 6., 2., th.accent);
            }
            if let Kind::Image(path) = kind {
                let path = &notedd_editor::model::image_parts(path).0.to_string();
                match &b.img {
                    Some((p, w, h)) => {
                        let r = Bounds::new(at(0., b.y), size(px(*w), px(*h)));
                        let _ = window.paint_image(r, Corners::all(px(6.)), p.image.clone(), 0, false);
                        // the grip shows on the picked picture (steady, not with the caret's blink) and under the pointer
                        if (d.collapsed && d.head.block == i && d.focused) || d.hover_img == Some(i) {
                            let hd = Bounds::new(at(*w - 21., b.y + *h - 21.), size(px(18.), px(18.)));
                            window.paint_quad(fill(hd, al_(th.dark, 0.78)).corner_radii(px(5.)));
                            let mut pb = PathBuilder::stroke(px(1.4));
                            let q = |x: f32, y: f32| at(*w - 21. + x, b.y + *h - 21. + y);
                            pb.move_to(q(5., 5.)); pb.line_to(q(13., 13.));
                            pb.move_to(q(5., 9.)); pb.line_to(q(5., 5.)); pb.line_to(q(9., 5.));
                            pb.move_to(q(9., 13.)); pb.line_to(q(13., 13.)); pb.line_to(q(13., 9.));
                            if let Ok(pp) = pb.build() { window.paint_path(pp, th.on_dark); }
                        }
                    }
                    None => {
                        let r = Bounds::new(at(0., b.y + 2.), size(px(d.width), px(b.h - 4.)));
                        ring_r(window, r, 6., 1., th.line);
                        let run = TextRun { len: path.len(), font: layout::font(layout::BODY, false, false), color: th.dim, background_color: None, underline: None, strikethrough: None };
                        let line = window.text_system().shape_line(path.clone().into(), px(14.), &[run], None);
                        let _ = line.paint(at(14., b.y + b.h / 2. - 10.), px(20.), window, cx);
                    }
                }
            }
            // List markers.
            let mx = b.x - 21. * d.scale;
            let my = b.y + b.top;
            match (&d.markers[i], kind) {
                (Some(t), _) => {
                    let run = TextRun { len: t.len(), font: layout::font(layout::BODY, false, false), color: th.dim, background_color: None, underline: None, strikethrough: None };
                    let line = window.text_system().shape_line(t.clone().into(), px(b.m.size), &[run], None);
                    let _ = line.paint(at(mx, my), px(b.m.lh), window, cx);
                }
                (None, Kind::Todo(done)) => {
                    let bump = d.pulse.filter(|(id, _)| *id == i).map_or(0., |(_, v)| v);
                    let sz = (15. + bump) * d.scale;
                    let (x0, y0) = (f32::from(o.x) + mx - bump * d.scale / 2., f32::from(o.y) + my + (b.m.lh - sz) / 2.);
                    let k = d.scale;
                    if *done {
                        fill_r(window, Bounds::new(point(px(x0), px(y0)), size(px(sz), px(sz))), 4. * k, th.dark);
                        let mut pb = PathBuilder::stroke(px(1.7 * k));
                        let q = |fx: f32, fy: f32| turn(point(px(x0 + sz * fx), px(y0 + sz * fy)));
                        pb.move_to(q(0.26, 0.52));
                        pb.line_to(q(0.43, 0.69));
                        pb.line_to(q(0.75, 0.33));
                        if let Ok(p) = pb.build() { window.paint_path(p, th.on_dark); }
                    } else {
                        ring_r(window, Bounds::new(point(px(x0), px(y0)), size(px(sz), px(sz))), 3.5 * k + 0.75 * k, 1.5 * k, th.ink3);
                    }
                }
                _ => {}
            }
        }
        for (k, &(bi, a, z)) in d.finds.iter().enumerate() {
            if bi < d.layout.blocks.len() && !d.layout.blocks[bi].lines.is_empty() {
                // the current hit is painted over the text further down
                if d.cur.as_ref().is_some_and(|c| c.0 == k) { continue; }
                for (x, y, w, h) in d.layout.rects(bi, a, z, false) {
                    let bh = (d.layout.blocks[bi].m.size * 1.3).min(h);
                    let r = Bounds::new(at(x - 1.5, y + (h - bh) / 2.), size(px(w + 3.), px(bh)));
                    fill_r(window, r, 3., th.find);
                }
            }
        }
        // Text.
        for b in d.layout.blocks.iter() {
            if b.y > d.vis_bottom { break; }
            if b.h == 0. { continue; }
            for l in &b.lines {
                let origin = at(b.x, b.y + b.top + l.y);
                let lh = px(b.m.lh);
                let _ = l.shaped.paint_background(origin, lh, TextAlign::Left, None, window, cx);
                let _ = l.shaped.paint(origin, lh, TextAlign::Left, None, window, cx);
            }
        }
        if let Some((k, t)) = &d.cur {
            if let Some(&(bi, a, z)) = d.finds.get(*k) {
                if bi < d.layout.blocks.len() && !d.layout.blocks[bi].lines.is_empty() && z <= t.len() + a {
                    let bb = &d.layout.blocks[bi];
                    let rs = d.layout.rects(bi, a, z, false);
                    // a solid band over the text, so the dark-on-light glyphs underneath do not show
                    // through as a second, offset copy of the word
                    // (a hit wrapped over two lines gets no light copy: a see-through band keeps it readable)
                    let col = if rs.len() == 1 { th.dark } else { al_(th.dark, 0.3) };
                    for &(x, y, w, h) in &rs {
                        let bh = (bb.m.size * 1.3).min(h);
                        let r = Bounds::new(at(x - 1.5, y + (h - bh) / 2.), size(px(w + 3.), px(bh)));
                        fill_r(window, r, 3., col);
                    }
                    if rs.len() == 1 {
                        let run = TextRun { len: t.len(), font: layout::font(if bb.m.mono { layout::MONO } else { layout::BODY }, bb.m.bold, bb.m.italic), color: th.on_dark, background_color: None, underline: None, strikethrough: None };
                        let line = window.text_system().shape_line(t.clone().into(), px(bb.m.size), &[run], None);
                        let _ = line.paint(at(rs[0].0, rs[0].1), px(bb.m.lh), window, cx);
                    }
                }
            }
        }
        if let Some(pl) = &d.placeholder {
            let b = &d.layout.blocks[0];
            let _ = pl.paint(at(b.x, b.y + b.top), px(b.m.lh), window, cx);
        }
        // Caret, painted in the same pass as the text.
        if d.caret && d.collapsed && !d.kinds[d.head.block].is_image() {
            let (x, y, lh) = d.layout.caret_point(d.head, d.downstream);
            window.paint_quad(fill(Bounds::new(at(x, y + 3.), size(px(1.5), px(lh - 6.))), th.ink));
        }
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.autofocus {
            self.autofocus = false;
            window.focus(&self.focus);
            self.restart_blink(window, cx);
        }
        let th = Theme::from_app(&self.app);
        let salt = self.app.salt();
        let bw = f32::from(self.scroll.bounds().size.width);
        let avail = self.avail.unwrap_or(if bw > 0. { bw } else { f32::from(window.viewport_size().width) });
        let width = (avail - 2. * self.pad).max(120.);
        if !self.single {
            self.folds.rebuild(&self.core.doc.blocks, self.raw);
            self.folds.reveal(self.core.sel());
        }
        self.layout = Rc::new(self.cache.layout(&self.core.doc, &self.folds.hidden, width, &th, salt, self.scale, self.single, &mut self.pics, window));
        // Keep the caret in view after an edit or a caret move.
        if self.reveal {
            self.reveal = false;
            let vb = self.scroll.bounds();
            let vh = f32::from(vb.size.height);
            if vh > 0. {
                let (_, y, lh) = self.layout.caret_point(self.core.head, self.downstream);
                let off = f32::from(self.scroll.offset().y);
                let new = reveal_offset(off, vh, y + self.pad_top, lh);
                if new != off { self.scroll.set_offset(point(px(0.), px(new))); }
            }
        }
        if let Some(glide) = &mut self.glide {
            let (off, done) = glide.frame(f32::from(self.scroll.offset().y),
                f32::from(self.scroll.max_offset().height), Instant::now());
            self.scroll.set_offset(point(px(0.), px(off)));
            if done { self.glide = None; } else { window.request_animation_frame(); }
        }
        let pulse = self.check_pulse.and_then(|(i, start)| {
            let t = start.elapsed().as_secs_f32() / 0.16;
            if t >= 1. { return None; }
            window.request_animation_frame();
            Some((i, 2. * (t * std::f32::consts::PI).sin()))
        });
        if pulse.is_none() { self.check_pulse = None; }
        let markers = list_markers(&self.core.doc.blocks);
        let finds = self.matches();
        let cur = {
            let (s, z) = self.core.sel();
            finds.iter().position(|&(b, a, e)| s.block == b && z.block == b && s.off == a && z.off == e && !self.core.collapsed())
                .map(|k| (k, self.core.doc.blocks[finds[k].0].text()[finds[k].1..finds[k].2].to_string()))
        };
        let data = PaintData {
            layout: self.layout.clone(),
            pulse,
            th,
            sel: self.core.sel(),
            collapsed: self.core.collapsed(),
            head: self.core.head,
            downstream: self.downstream,
            caret: self.focus.is_focused(window) && self.caret_visible,
            focused: self.focus.is_focused(window),
            markers,
            kinds: self.core.doc.blocks.iter().map(|b| b.kind.clone()).collect(),
            width,
            scale: self.scale,
            finds: finds.clone(),
            hover_img: self.hover_img,
            cur,
            placeholder: if self.is_empty() && !self.placeholder.is_empty() && self.marked.is_none() {
                let run = TextRun { len: self.placeholder.len(), font: layout::font(layout::BODY, false, false), color: th.dim, background_color: None, underline: None, strikethrough: None };
                let m = self.layout.blocks[0].m;
                Some(window.text_system().shape_line(self.placeholder.clone(), px(m.size), &[run], None))
            } else { None },
            vis_bottom: f32::MAX,
        };
        let entity = cx.entity();
        let focus = self.focus.clone();
        let pad_top = self.pad_top;
        let single = self.single;
        let height = (if single { self.layout.blocks[0].h } else { self.layout.height }) + pad_top;
        let pics: Vec<(f32, f32, f32)> = self.layout.blocks.iter().filter_map(|b| b.img.as_ref().map(|(_, w, h)| (b.y, *w, *h))).collect();
        let tasks: Vec<_> = self.layout.blocks.iter().zip(&data.kinds)
            .filter(|(b, kind)| b.h > 0. && matches!(kind, Kind::Todo(_)))
            .map(|(b, _)| (b.x - 26. * self.scale, b.y, 22. * self.scale, b.m.lh)).collect();
        let mut arrows = Vec::new();
        for (i,b) in self.layout.blocks.iter().enumerate() {
            let Some(closed) = self.folds.marker(i) else { continue };
            let y = pad_top + b.y + b.top + b.m.lh / 2.;
            let color = if closed { th.accent } else { th.dim };
            arrows.push(div().id(("fold",i)).absolute().left(px(-28.)).top(px(y-11.))
                .size(px(22.)).rounded(px(6.)).cursor_pointer()
                .hover(move |d| d.bg(th.selection))
                .on_mouse_down(MouseButton::Left,cx.listener(move |e,_,w,cx| {
                    cx.stop_propagation();
                    e.toggle_fold(i,w,cx);
                }))
                .child(canvas(|_,_,_| (), move |bounds,_,w,_| {
                    let path = if closed { "M6 3L11 8L6 13" } else { "M3 6L8 11L13 6" };
                    crate::folder::glyph(w, path, f32::from(bounds.origin.x)+11., f32::from(bounds.origin.y)+11., 15., 1.6, color, false);
                }).size_full()));
        }
        let sizing_pic = self.img_drag.is_some();
        let format_bar = self.format_bar(window, cx);
        div()
            .id("editor")
            .size_full()
            .key_context("Editor")
            .track_focus(&self.focus)
            .on_action(cx.listener(|e, _: &Backspace, w, cx| { if e.expose_neighbor(true, cx) { return; } e.marked = None; e.core.backspace(); e.changed(w, cx); }))
            .on_action(cx.listener(|e, _: &Delete, w, cx| { if e.expose_neighbor(false, cx) { return; } e.core.delete_forward(); e.changed(w, cx); }))
            .on_action(cx.listener(|e, _: &DeleteWordBack, w, cx| { if e.expose_neighbor(true, cx) { return; } e.core.delete_word_back(); e.changed(w, cx); }))
            .on_action(cx.listener(|e, _: &DeleteWordForward, w, cx| { if e.expose_neighbor(false, cx) { return; } e.marked = None; e.core.delete_word_forward(); e.changed(w, cx); }))
            .on_action(cx.listener(|e, _: &Indent, w, cx| e.tab(true, w, cx)))
            .on_action(cx.listener(|e, _: &Outdent, w, cx| e.tab(false, w, cx)))
            .on_action(cx.listener(|e, _: &PageUp, w, cx| e.page(true, false, w, cx)))
            .on_action(cx.listener(|e, _: &PageDown, w, cx| e.page(false, false, w, cx)))
            .on_action(cx.listener(|e, _: &SelectPageUp, w, cx| e.page(true, true, w, cx)))
            .on_action(cx.listener(|e, _: &SelectPageDown, w, cx| e.page(false, true, w, cx)))
            .on_action(cx.listener(|e, _: &DeleteLineBack, w, cx| { if e.expose_neighbor(true, cx) { return; }
                if e.core.collapsed() {
                    if !e.fresh() { return; }
                    e.line_edge(false, true, false, w, cx);
                }
                e.marked = None;
                if !e.core.delete_selection() { e.core.backspace(); }
                e.changed(w, cx);
            }))
            .on_action(cx.listener(|e, _: &Enter, w, cx| e.handle_enter(false, w, cx)))
            .on_action(cx.listener(|e, _: &ShiftEnter, w, cx| e.handle_enter(true, w, cx)))
            .on_action(cx.listener(|e, _: &Cancel, _, cx| {
                if e.show_format { e.show_format = false; cx.notify(); }
                else { cx.emit(EditorEvent::Cancel); }
            }))
            .on_action(cx.listener(|e, _: &CtrlEnter, w, cx| {
                if e.single { cx.emit(EditorEvent::Submit { backwards: false }); return; }
                if e.raw { e.toggle_task_raw(); } else { e.core.ctrl_enter(); }
                e.changed(w, cx);
                if matches!(e.core.doc.blocks[e.core.head.block].kind, Kind::Todo(_)) {
                    e.check_pulse = Some((e.core.head.block, Instant::now()));
                }
            }))
            .on_action(cx.listener(|e, _: &Left, w, cx| e.horizontal(true, false, w, cx)))
            .on_action(cx.listener(|e, _: &Right, w, cx| e.horizontal(false, false, w, cx)))
            .on_action(cx.listener(|e, _: &SelectLeft, w, cx| e.horizontal(true, true, w, cx)))
            .on_action(cx.listener(|e, _: &SelectRight, w, cx| e.horizontal(false, true, w, cx)))
            .on_action(cx.listener(|e, _: &Up, w, cx| e.vertical(true, false, w, cx)))
            .on_action(cx.listener(|e, _: &Down, w, cx| e.vertical(false, false, w, cx)))
            .on_action(cx.listener(|e, _: &SelectUp, w, cx| e.vertical(true, true, w, cx)))
            .on_action(cx.listener(|e, _: &SelectDown, w, cx| e.vertical(false, true, w, cx)))
            .on_action(cx.listener(|e, _: &WordLeft, w, cx| e.word(true, false, w, cx)))
            .on_action(cx.listener(|e, _: &WordRight, w, cx| e.word(false, false, w, cx)))
            .on_action(cx.listener(|e, _: &SelectWordLeft, w, cx| e.word(true, true, w, cx)))
            .on_action(cx.listener(|e, _: &SelectWordRight, w, cx| e.word(false, true, w, cx)))
            .on_action(cx.listener(|e, _: &Home, w, cx| e.line_edge(false, false, true, w, cx)))
            .on_action(cx.listener(|e, _: &End, w, cx| e.line_edge(true, false, true, w, cx)))
            .on_action(cx.listener(|e, _: &SelectHome, w, cx| e.line_edge(false, true, true, w, cx)))
            .on_action(cx.listener(|e, _: &SelectEnd, w, cx| e.line_edge(true, true, true, w, cx)))
            .on_action(cx.listener(|e, _: &DocStart, w, cx| e.set_head(Pos::new(0, 0), false, false, w, cx)))
            .on_action(cx.listener(|e, _: &DocEnd, w, cx| { let p = e.core.doc.end(); e.set_head(p, false, false, w, cx) }))
            .on_action(cx.listener(|e, _: &SelectDocStart, w, cx| e.set_head(Pos::new(0, 0), true, false, w, cx)))
            .on_action(cx.listener(|e, _: &SelectDocEnd, w, cx| { let p = e.core.doc.end(); e.set_head(p, true, false, w, cx) }))
            .on_action(cx.listener(|e, _: &SelectAll, w, cx| { e.core.select_all(); e.moved(w, cx); }))
            .on_action(cx.listener(|e, _: &MoveLineUp, w, cx| e.edit_lines(LineEdit::MoveUp, w, cx)))
            .on_action(cx.listener(|e, _: &MoveLineDown, w, cx| e.edit_lines(LineEdit::MoveDown, w, cx)))
            .on_action(cx.listener(|e, _: &DuplicateUp, w, cx| e.edit_lines(LineEdit::CopyUp, w, cx)))
            .on_action(cx.listener(|e, _: &DuplicateDown, w, cx| e.edit_lines(LineEdit::CopyDown, w, cx)))
            .on_action(cx.listener(|e, _: &DeleteLines, w, cx| e.edit_lines(LineEdit::Delete, w, cx)))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(|e, _: &Undo, w, cx| { e.marked = None; if e.core.undo() { e.changed(w, cx); } else { cx.emit(EditorEvent::UndoEmpty); } }))
            .on_action(cx.listener(|e, _: &Redo, w, cx| { e.marked = None; if e.core.redo() { e.changed(w, cx); } }))
            .on_action(cx.listener(|e, _: &Bold, w, cx| e.mark(BOLD, w, cx)))
            .on_action(cx.listener(|e, _: &Italic, w, cx| e.mark(ITALIC, w, cx)))
            .on_action(cx.listener(|e, _: &Strike, w, cx| e.mark(STRIKE, w, cx)))
            .on_action(cx.listener(|e, _: &Highlight, w, cx| e.mark(HIGHLIGHT, w, cx)))
            .on_action(cx.listener(|e, _: &Code, w, cx| e.mark(CODE, w, cx)))
            .on_drop(cx.listener(Self::dropped))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_down))
            .on_mouse_move(cx.listener(Self::on_move))
            .on_hover(cx.listener(|e, h: &bool, _, cx| if !*h && e.hover_img.is_some() { e.hover_img = None; cx.notify(); }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_up))
            .child(
                div()
                    .id("scroll")
                    .size_full()
                    .when(!single, |d| d.overflow_y_scroll())
                    .track_scroll(&self.scroll)
                    .cursor_text()
                    .child(
                        div().relative().w(px(width)).mx_auto().pt(px(pad_top)).h(px(height)).child(
                            canvas(
                                move |bounds, window, _| {
                                    // pictures: an arrow over the picture, the sizing cursor over its corner grip
                                    let o = bounds.origin;
                                    let checks = tasks.iter().filter_map(|&(x,y,w,h)| {
                                        let rect = Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(w), px(h)));
                                        rect.intersects(&window.content_mask().bounds).then(|| window.insert_hitbox(rect, HitboxBehavior::Normal))
                                    }).collect::<Vec<_>>();
                                    let hits = pics.iter().map(|&(y, w, h)| {
                                        let pic = window.insert_hitbox(Bounds::new(point(o.x, o.y + px(y)), size(px(w), px(h))), HitboxBehavior::Normal);
                                        let grip = window.insert_hitbox(Bounds::new(point(o.x + px(w - 24.), o.y + px(y + h - 24.)), size(px(24.), px(24.))), HitboxBehavior::Normal);
                                        (pic, grip)
                                    }).collect::<Vec<_>>();
                                    (hits, checks)
                                },
                                move |bounds, (hits, checks), window, cx| {
                                    for check in &checks { window.set_cursor_style(CursorStyle::PointingHand, check); }
                                    window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
                                    entity.update(cx, |e, _| e.origin = bounds.origin);
                                    for (pic, grip) in &hits {
                                        window.set_cursor_style(CursorStyle::Arrow, pic);
                                        window.set_cursor_style(CursorStyle::ResizeUpLeftDownRight, grip);
                                    }
                                    if sizing_pic { window.set_window_cursor_style(CursorStyle::ResizeUpLeftDownRight); }
                                    Self::paint_doc(&data, bounds, window, cx);
                                },
                            )
                            .size_full(),
                        ).children(arrows),
                    ),
            )
            .children(format_bar)
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let t = self.head_text();
        let r = from16(&t, range.start)..from16(&t, range.end);
        actual.replace(to16(&t, r.start)..to16(&t, r.end));
        Some(t[r].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let t = self.head_text();
        let (a, h) = (self.core.anchor, self.core.head);
        let (x, y) = if a.block == h.block { (a.off, h.off) } else { (h.off, h.off) };
        let (s, e) = (x.min(y), x.max(y));
        Some(UTF16Selection { range: to16(&t, s)..to16(&t, e), reversed: x > y })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let (b, r) = self.marked.as_ref()?;
        if *b != self.core.head.block { return None; }
        let t = self.head_text();
        if r.end > t.len() { return None; }
        Some(to16(&t, r.start)..to16(&t, r.end))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) { self.marked = None; }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let head = self.core.head.block;
        let direct = self.marked.is_none() && range.is_none() && !self.single;
        if let Some((b, r)) = self.marked.take() {
            self.core.set_selection(Pos::new(b, r.start), Pos::new(b, r.end));
        } else if let Some(r16) = range {
            if !self.core.doc.blocks[head].kind.is_image() {
                let t = self.head_text();
                let r = from16(&t, r16.start)..from16(&t, r16.end);
                let (s, e) = self.core.sel();
                if s.block != head || e.block != head || (s.off..e.off) != r { self.core.set_selection(Pos::new(head, r.start), Pos::new(head, r.end)); }
            }
        }
        if direct {
            let mut chars = text.chars();
            if let (Some(key), None) = (chars.next(), chars.next()) {
                match self.core.type_pair(key) {
                    PairAction::Inserted => return self.changed(window, cx),
                    PairAction::SteppedOver => return self.moved(window, cx),
                    PairAction::Literal => {}
                }
            }
        }
        if self.single { self.core.insert_raw(&text.replace(['\r', '\n'], " ")); }
        else if self.raw { self.type_raw(text); }
        else { self.core.insert_text(text); }
        self.changed(window, cx);
    }

    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, new_text: &str, new_sel: Option<Range<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        let (s, e) = self.core.sel();
        if self.core.doc.blocks[self.core.head.block].kind.is_image() || s.block != e.block {
            if !self.core.collapsed() { self.core.delete_selection(); }
            self.marked = None;
        }
        let head = self.core.head.block;
        let t = self.head_text();
        let r = match (&self.marked, range) {
            (Some((b, r)), _) if *b == head => r.clone(),
            (_, Some(r16)) if !self.core.doc.blocks[head].kind.is_image() => from16(&t, r16.start)..from16(&t, r16.end),
            _ => { let (s, e) = self.core.sel(); if s.block == head && e.block == head { s.off..e.off } else { self.core.head.off..self.core.head.off } }
        };
        self.core.set_selection(Pos::new(head, r.start), Pos::new(head, r.end));
        self.core.insert_raw(new_text);
        self.marked = (!new_text.is_empty()).then(|| (head, r.start..r.start + new_text.len()));
        if let Some(sel) = new_sel {
            let a = r.start + from16(new_text, sel.start);
            let z = r.start + from16(new_text, sel.end);
            self.core.set_selection(Pos::new(head, a), Pos::new(head, z));
        }
        self.changed(window, cx);
    }

    fn bounds_for_range(&mut self, range: Range<usize>, element_bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        if !self.fresh() { return None; }
        let t = self.head_text();
        let p = Pos::new(self.core.head.block, from16(&t, range.start));
        let (x, y, lh) = self.layout.caret_point(p, self.downstream && p == self.core.head);
        Some(Bounds::new(element_bounds.origin + point(px(x), px(y)), size(px(2.), px(lh))))
    }

    fn character_index_for_point(&mut self, pt: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        if !self.fresh() { return None; }
        let (x, y) = self.to_doc(pt);
        let p = self.layout.pos_at(x, y);
        if p.block != self.core.head.block { return None; }
        Some(to16(&self.head_text(), p.off))
    }
}


/// A note drawn without an editor: the picture of a folder in the drawer.
pub struct Preview {
    cache: ShapeCache,
    pics: Pictures,
    dir: PathBuf,
    key: u64,
    doc: Doc,
}

impl Preview {
    pub fn new() -> Preview {
        Preview { cache: ShapeCache::default(), pics: Pictures::new(PathBuf::new()), dir: PathBuf::new(), key: u64::MAX, doc: Doc { blocks: vec![Block::para("")] } }
    }

    /// Draws `src` with its text box's top-left at `at`, `width` wide, text sized by `scale`, inside `clip`.
    pub fn paint(&mut self, src: &str, dir: &std::path::Path, query: &str, at: Point<Pixels>, width: f32, scale: f32, app: &AppTheme, alpha: f32, clip: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut h);
        if self.key != h.finish() { self.key = h.finish(); self.doc = Core::from_markdown(src).doc; }
        if self.dir != dir { self.dir = dir.to_path_buf(); self.pics = Pictures::new(dir.to_path_buf()); }
        let th = Theme::from_app(app);
        let layout = Rc::new(self.cache.layout(&self.doc, &[], width, &th, app.salt(), scale, false, &mut self.pics, window));
        let markers = list_markers(&self.doc.blocks);
        let mut finds = Vec::new();
        if !query.is_empty() {
            for (i, b) in self.doc.blocks.iter().enumerate() {
                if b.kind.is_image() { continue; }
                let t = b.text();
                let l = t.to_lowercase();
                if l.len() != t.len() { continue; }
                let mut from = 0;
                while let Some(k) = l[from..].find(query) { let a = from + k; finds.push((i, a, a + query.len())); from = a + query.len().max(1); }
            }
        }
        let data = PaintData {
            layout, pulse: None, th, sel: (Pos::new(0, 0), Pos::new(0, 0)), collapsed: true, head: Pos::new(0, 0), downstream: false, caret: false, focused: false, markers,
            kinds: self.doc.blocks.iter().map(|b| b.kind.clone()).collect(), width, scale, finds, hover_img: None, cur: None, placeholder: None,
            // what the clip leaves (with room for a leaning folder)
            vis_bottom: f32::from(clip.origin.y + clip.size.height - at.y) + 40.,
        };
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            window.with_element_opacity(Some(alpha), |window| {
                Editor::paint_doc(&data, Bounds::new(at, size(px(width), px(4000.))), window, cx);
            });
        });
    }
}

// ---- shapes that lean with the glyphs ---------------------------------------------
// A preview on a tilted folder in the stack is painted with `set_glyph_rotation` on: text and
// pictures turn on the GPU, these turn their own corner points. Without a lean they are plain quads.

/// a point turned by the current glyph lean
fn turn(p: Point<Pixels>) -> Point<Pixels> {
    let Some((a, cx, cy)) = gpui::glyph_rotation() else { return p };
    let (s, c) = a.sin_cos();
    let (dx, dy) = (f32::from(p.x) - cx, f32::from(p.y) - cy);
    point(px(cx + dx * c - dy * s), px(cy + dx * s + dy * c))
}

fn rrect_path(mut pb: PathBuilder, b: Bounds<Pixels>, r: f32) -> PathBuilder {
    let (l, t) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let (rt, bt) = (l + f32::from(b.size.width), t + f32::from(b.size.height));
    let r = r.min((rt - l) / 2.).min((bt - t) / 2.).max(0.);
    let p = |x: f32, y: f32| turn(point(px(x), px(y)));
    let rad = point(px(r), px(r));
    pb.move_to(p(l + r, t));
    pb.line_to(p(rt - r, t));
    if r > 0. { pb.arc_to(rad, px(0.), false, true, p(rt, t + r)); }
    pb.line_to(p(rt, bt - r));
    if r > 0. { pb.arc_to(rad, px(0.), false, true, p(rt - r, bt)); }
    pb.line_to(p(l + r, bt));
    if r > 0. { pb.arc_to(rad, px(0.), false, true, p(l, bt - r)); }
    pb.line_to(p(l, t + r));
    if r > 0. { pb.arc_to(rad, px(0.), false, true, p(l + r, t)); }
    pb.close();
    pb
}

fn fill_r(window: &mut Window, b: Bounds<Pixels>, r: f32, color: Hsla) {
    if gpui::glyph_rotation().is_none() { window.paint_quad(fill(b, color).corner_radii(px(r))); return; }
    if let Ok(p) = rrect_path(PathBuilder::fill(), b, r).build() { window.paint_path(p, color); }
}

/// an outline `w` wide inside `b`
fn ring_r(window: &mut Window, b: Bounds<Pixels>, r: f32, w: f32, color: Hsla) {
    if gpui::glyph_rotation().is_none() { window.paint_quad(quad(b, px(r), gpui::transparent_black(), px(w), color, BorderStyle::Solid)); return; }
    let h = px(w / 2.);
    let inner = Bounds::new(point(b.origin.x + h, b.origin.y + h), size(b.size.width - h * 2., b.size.height - h * 2.));
    if let Ok(p) = rrect_path(PathBuilder::stroke(px(w)), inner, (r - w / 2.).max(0.)).build() { window.paint_path(p, color); }
}

#[cfg(test)]
mod interaction_tests {
    use super::{home_offset, logical_line};

    #[test]
    fn triple_click_selects_one_code_line_without_newlines() {
        let code = "one\nдва\n\nlast";
        assert_eq!(&code[logical_line(code, 6)], "два");
        assert_eq!(logical_line(code, 11), 11..11);
        assert_eq!(&code[logical_line(code, code.len())], "last");
    }

    #[test]
    fn home_toggles_indent_and_respects_visual_continuations() {
        assert_eq!(home_offset("    abc", 0, 7), 4);
        assert_eq!(home_offset("    abc", 0, 4), 0);
        assert_eq!(home_offset("x\n\tword", 2, 7), 3);
        assert_eq!(home_offset("abc  def", 3, 8), 3);
        assert_eq!(home_offset("    ", 0, 4), 0);
    }
}
