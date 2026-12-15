//! Pair only individual keystrokes. Paste, IME composition and programmatic
//! replacements must always insert the text supplied by the caller.
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub enum PairAction {
    Inserted,
    SteppedOver,
    Literal,
}

fn closing(open: char) -> Option<char> {
    Some(match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '«' => '»',
        '“' => '”',
        '"' | '\'' => open,
        _ => return None,
    })
}

impl Core {
    pub fn type_pair(&mut self, key: char) -> PairAction {
        use PairAction::*;
        let (a, z) = self.sel();
        if self.image(a.block) || self.image(z.block) {
            return Literal;
        }
        if a == z && self.pending_pairs.last().is_some_and(|&(_, c)| c == key) {
            let text = self.doc.blocks[a.block].text();
            if text[a.off..].starts_with(key) {
                self.pending_pairs.pop();
                self.head.off += key.len_utf8();
                self.anchor = self.head;
                self.last = None;
                return SteppedOver;
            }
        }
        let Some(close) = closing(key) else {
            return Literal;
        };
        if a == z {
            let text = self.doc.blocks[a.block].text();
            let left = &text[..a.off];
            let next = text[a.off..].chars().next();
            let escaped = left.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1;
            let quote = matches!(key, '"' | '\'' | '«' | '“');
            if escaped
                || (quote && left.ends_with(char::is_alphanumeric))
                || next.is_some_and(|c| !c.is_whitespace() && !")]}»”.,:;!?".contains(c))
            {
                return Literal;
            }
            self.push_undo();
            self.last = None;
            self.insert_plain(&format!("{key}{close}"));
            self.head.off -= close.len_utf8();
            self.anchor = self.head;
            self.pending_pairs.push((a, close));
        } else {
            self.checkpoint(EditKind::Other);
            // Insert right to left to keep byte offsets valid and preserve styled runs.
            let backwards = self.head == a;
            for (p, ch) in [(z, close), (a, key)] {
                let b = &mut self.doc.blocks[p.block];
                let marks = b.marks_near(p.off);
                b.replace(p.off, p.off, vec![Run::new(ch.to_string(), marks)]);
            }
            let start = Pos::new(a.block, a.off + key.len_utf8());
            let end = Pos::new(
                z.block,
                z.off
                    + if a.block == z.block {
                        key.len_utf8()
                    } else {
                        0
                    },
            );
            if backwards {
                self.set_selection(end, start);
            } else {
                self.set_selection(start, end);
            }
        }
        Inserted
    }

    pub(super) fn remove_empty_pair(&mut self) -> bool {
        let Some(&(open, close)) = self.pending_pairs.last() else {
            return false;
        };
        let p = self.head;
        if open.block != p.block || open.off >= p.off {
            return false;
        }
        let text = self.doc.blocks[p.block].text();
        let Some(left) = text.get(open.off..p.off) else {
            return false;
        };
        if left.chars().count() != 1
            || left.chars().next().and_then(closing) != Some(close)
            || !text[p.off..].starts_with(close)
        {
            return false;
        }
        self.push_undo();
        self.last = None;
        self.pending_pairs.pop();
        self.doc.blocks[p.block].replace(open.off, p.off + close.len_utf8(), Vec::new());
        self.head = open;
        self.anchor = open;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Core, PairAction::*, Pos, BOLD};

    #[test]
    fn nested_pairs_skip_only_generated_closers() {
        let mut c = Core::from_markdown("title\n");
        assert_eq!(c.type_pair('('), Inserted);
        assert_eq!(c.type_pair('«'), Inserted);
        c.insert_text("Привет");
        assert_eq!(c.type_pair('»'), SteppedOver);
        assert_eq!(c.type_pair(')'), SteppedOver);
        assert_eq!(c.doc.blocks[1].text(), "(«Привет»)");
        assert_eq!(c.head, c.doc.end());
        c.move_to(c.prev_pos(c.head), false);
        assert_eq!(c.type_pair(')'), Literal);
    }

    #[test]
    fn empty_pair_deletion_is_a_single_undo_step() {
        let mut c = Core::from_markdown("title");
        c.type_pair('[');
        c.type_pair('{');
        c.backspace();
        assert_eq!(c.doc.blocks[0].text(), "title[]");
        c.backspace();
        assert_eq!(c.markdown(), "title");
        assert!(c.undo());
        assert_eq!(c.doc.blocks[0].text(), "title[]");
        assert_eq!(c.head.off, 6);
        c.backspace();
        assert_eq!(c.doc.blocks[0].text(), "title]");
    }

    #[test]
    fn wrapping_preserves_format_selection_direction_and_undo() {
        let mut c = Core::from_markdown("title\n**слово**\nabc");
        let (a, b) = (Pos::new(2, 2), Pos::new(1, 0));
        c.set_selection(a, b);
        let doc = c.doc.clone();
        assert_eq!(c.type_pair('«'), Inserted);
        assert_eq!(c.doc.blocks[1].text(), "«слово");
        assert_eq!(c.doc.blocks[2].text(), "ab»c");
        assert!(c.doc.blocks[1].marks_near(4).has(BOLD));
        assert_eq!((c.anchor, c.head), (a, Pos::new(1, 2)));
        assert!(c.undo());
        assert_eq!(c.doc, doc);
        assert_eq!((c.anchor, c.head), (a, b));
    }

    #[test]
    fn apostrophe_escape_and_typing_before_a_word_stay_literal() {
        let mut c = Core::from_markdown("don");
        assert_eq!(c.type_pair('\''), Literal);
        c.move_to(Pos::new(0, 0), false);
        assert_eq!(c.type_pair('('), Literal);
        c.move_to(c.doc.end(), false);
        c.insert_text("\\");
        assert_eq!(c.type_pair('['), Literal);
    }
}
