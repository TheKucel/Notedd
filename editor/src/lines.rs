//! Logical line commands. Soft wrapping never splits a paragraph for editing.
use crate::{markdown, Block, Core, Doc, EditKind, Kind, Pos};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineEdit {
    MoveUp,
    MoveDown,
    CopyUp,
    CopyDown,
    Delete,
    Indent,
    Outdent,
}

impl Core {
    pub(crate) fn lines(&self) -> Range<usize> {
        let (a, b) = self.sel();
        // Ending at the next line's first column does not include that line.
        let extra = usize::from(a.block == b.block || b.off != 0);
        a.block..b.block + extra
    }

    pub fn clipboard_line(&self, raw: bool) -> String {
        let b = &self.doc.blocks[self.head.block];
        let mut text = if b.kind.is_code() {
            let text = b.text();
            let start = text[..self.head.off].rfind('\n').map_or(0, |at| at + 1);
            text[start..].split('\n').next().unwrap().to_owned()
        } else if raw {
            b.text()
        } else {
            markdown::write_blocks(std::slice::from_ref(b))
        };
        text.push('\n');
        text
    }

    pub fn paste_line(&mut self, line: &str, raw: bool) {
        self.checkpoint(EditKind::Other);
        let p = self.head;
        let b = &mut self.doc.blocks[p.block];
        let line = line.strip_suffix('\n').unwrap_or(line);
        let next = if b.kind.is_code() {
            let start = b.text()[..p.off].rfind('\n').map_or(0, |at| at + 1);
            b.replace(start, start, Block::para(&format!("{line}\n")).runs);
            Pos::new(p.block, p.off + line.len() + 1)
        } else {
            let mut blocks = if raw {
                line.split('\n').map(Block::para).collect()
            } else {
                markdown::parse_blocks(line)
            };
            if b.kind.is_list() && blocks[0].kind.is_list() {
                blocks[0].indent = b.indent;
            }
            let trailing = self.doc.blocks.len() - p.block;
            self.doc.blocks.splice(p.block..p.block, blocks);
            self.doc.fix();
            Pos::new(self.doc.blocks.len() - trailing, p.off)
        };
        self.set_selection(next, next);
    }

    pub fn edit_lines(&mut self, edit: LineEdit) -> bool {
        use LineEdit::*;
        let (a, z) = self.sel();
        if a.block == z.block && self.doc.blocks[a.block].kind.is_code() {
            return self.edit_code_lines(a.block, edit);
        }
        let range = self.lines();
        let (start, end) = (range.start, range.end);
        let blocks = &self.doc.blocks;
        match edit {
            MoveUp if start == 0 || (start == 1 && blocks[start].kind != Kind::Para) => {
                return false
            }
            MoveDown if end == blocks.len() || (start == 0 && blocks[end].kind != Kind::Para) => {
                return false
            }
            Delete if blocks.len() == 1 && blocks[0].is_empty() => return false,
            Outdent
                if !blocks[range.clone()]
                    .iter()
                    .any(|b| b.text().starts_with([' ', '\t'])) =>
            {
                return false
            }
            _ => {}
        }
        self.checkpoint(EditKind::Other);
        let blocks = &mut self.doc.blocks;
        let shift = match edit {
            MoveUp => {
                blocks[start - 1..end].rotate_left(1);
                -1
            }
            MoveDown => {
                blocks[start..=end].rotate_right(1);
                1
            }
            CopyUp | CopyDown => {
                let count = range.len();
                let copy = blocks[range].to_vec();
                blocks.splice(end..end, copy);
                if edit == CopyDown {
                    count as isize
                } else {
                    0
                }
            }
            Delete => {
                blocks.drain(range);
                self.doc.fix();
                let i = start.min(self.doc.blocks.len() - 1);
                let p = self.clamp(Pos::new(i, a.off));
                self.set_selection(p, p);
                return true;
            }
            Indent | Outdent => {
                for i in range {
                    let b = &mut blocks[i];
                    let remove = if edit == Indent {
                        0
                    } else {
                        let text = b.text();
                        if text.starts_with('\t') {
                            1
                        } else {
                            text.bytes().take(4).take_while(|&c| c == b' ').count()
                        }
                    };
                    let spaces = if edit == Indent { "    " } else { "" };
                    b.replace(0, remove, Block::para(spaces).runs);
                    for p in [&mut self.anchor, &mut self.head] {
                        if p.block == i {
                            p.off = p.off.saturating_sub(remove) + spaces.len();
                        }
                    }
                }
                0
            }
        };
        self.doc.fix();
        let shifted = |p: Pos| {
            let i = p.block.saturating_add_signed(shift);
            if i >= self.doc.blocks.len() {
                self.doc.end()
            } else {
                Pos::new(i, p.off)
            }
        };
        self.set_selection(shifted(self.anchor), shifted(self.head));
        true
    }

    // A fenced block stores its internal newlines in one run. Apply the same
    // commands to those lines without moving the fences or changing the language.
    fn edit_code_lines(&mut self, i: usize, edit: LineEdit) -> bool {
        let text = self.doc.blocks[i].text();
        let mut inner = Core::new(Doc {
            blocks: text.split('\n').map(Block::para).collect(),
        });
        let pos = |p: Pos| {
            let before = &text[..p.off];
            Pos::new(
                before.matches('\n').count(),
                before.rsplit('\n').next().unwrap().len(),
            )
        };
        inner.set_selection(pos(self.anchor), pos(self.head));
        if !inner.edit_lines(edit) {
            return false;
        }
        let outer = |p: Pos| {
            let start: usize = inner.doc.blocks[..p.block]
                .iter()
                .map(|b| b.len() + 1)
                .sum();
            Pos::new(i, start + p.off)
        };
        let updated = inner
            .doc
            .blocks
            .iter()
            .map(Block::text)
            .collect::<Vec<_>>()
            .join("\n");
        self.checkpoint(EditKind::Other);
        self.doc.blocks[i].runs = Block::para(&updated).runs;
        self.set_selection(outer(inner.anchor), outer(inner.head));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Core, LineEdit::*, Pos};

    #[test]
    fn backwards_selection_excludes_next_line_and_undo_restores_it() {
        let mut c = Core::from_markdown("Title\na\n**б**\nчетыре");
        c.set_selection(Pos::new(3, 0), Pos::new(1, 0));
        assert!(c.edit_lines(MoveDown));
        assert_eq!(c.markdown(), "Title\nчетыре\na\n**б**");
        assert_eq!(c.anchor, c.doc.end());
        assert_eq!(c.head, Pos::new(2, 0));
        assert!(c.undo());
        assert_eq!(c.anchor, Pos::new(3, 0));
        assert!(c.edit_lines(CopyDown));
        assert_eq!(c.markdown(), "Title\na\n**б**\na\n**б**\nчетыре");
        assert!(c.edit_lines(Delete));
        assert_eq!(c.markdown(), "Title\na\n**б**\nчетыре");
    }

    #[test]
    fn clipboard_keeps_formatting_and_pastes_above_caret() {
        let mut c = Core::from_markdown("Title\n- [x] **да**\nhello");
        c.move_to(Pos::new(1, 2), false);
        let line = c.clipboard_line(false);
        assert_eq!(line, "- [x] **да**\n");
        assert!(c.edit_lines(Delete));
        c.paste_line(&line, false);
        assert_eq!(c.markdown(), "Title\n- [x] **да**\nhello");
        assert_eq!(c.head, Pos::new(2, 2));
        assert!(c.undo());
        assert_eq!(c.markdown(), "Title\nhello");
    }

    #[test]
    fn code_commands_keep_fences_and_unicode_columns() {
        let mut c = Core::from_markdown("Title\n```rs\nаб\nz\n```");
        c.move_to(Pos::new(1, 2), false);
        assert_eq!(c.clipboard_line(false), "аб\n");
        assert!(c.edit_lines(MoveDown));
        assert_eq!(c.head, Pos::new(1, 4));
        assert!(c.edit_lines(CopyUp));
        assert_eq!(c.markdown(), "Title\n```rs\nz\nаб\nаб\n```");
        assert!(c.edit_lines(Delete));
        c.paste_line("x\n", false);
        assert_eq!(c.markdown(), "Title\n```rs\nz\nx\nаб\n```");
    }

    #[test]
    fn boundaries_and_empty_lines() {
        let mut c = Core::from_markdown("x");
        assert!(!c.edit_lines(MoveDown));
        assert!(!c.edit_lines(MoveUp));
        assert!(!c.undo());
        assert!(c.edit_lines(Delete));
        assert_eq!(c.clipboard_line(true), "\n");
        assert!(!c.edit_lines(Delete));
        assert!(c.undo());
        assert_eq!(c.markdown(), "x");
        let mut c = Core::from_markdown("x\n- task");
        assert!(!c.edit_lines(MoveUp));
        assert!(c.doc.valid(c.head));
    }

    #[test]
    fn raw_indent_preserves_selection_and_markdown_source() {
        let mut c = Core::from_markdown("title\nabc\nxyz\nend");
        c.set_selection(Pos::new(1, 1), Pos::new(3, 0));
        assert!(c.edit_lines(Indent));
        assert_eq!(c.markdown(), "title\n    abc\n    xyz\nend");
        assert_eq!(c.sel(), (Pos::new(1, 5), Pos::new(3, 0)));
        assert!(c.edit_lines(Outdent));
        assert_eq!(c.sel(), (Pos::new(1, 1), Pos::new(3, 0)));
        c.move_to(Pos::new(2, 2), false);
        c.paste_line("# hi\n", true);
        assert_eq!(c.doc.blocks[2].text(), "# hi");
        assert_eq!(c.head, Pos::new(3, 2));
    }
}
