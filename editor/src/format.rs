//! Formatting in the Markdown source view. Keep structural prefixes outside spans.
use crate::model::{BOLD, CODE, HIGHLIGHT, ITALIC, STRIKE};
use crate::{Block, Core, EditKind, Pos};
use notedd_core::store;

fn delimiter(bit: u8) -> &'static str {
    match bit {
        BOLD => "**",
        ITALIC => "*",
        STRIKE => "~~",
        HIGHLIGHT => "==",
        CODE => "`",
        _ => unreachable!(),
    }
}

fn body_start(line: &str) -> usize {
    let t = line.trim_start();
    let hashes = t.bytes().take_while(|&c| c == b'#').count();
    let body = if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
        &t[hashes + 1..]
    } else if let Some(inner) = t.strip_prefix("> ") {
        inner
    } else {
        let (kind, body) = store::marker(t);
        store::task(kind, body).map_or(body, |(_, s)| s)
    };
    line.len() - body.trim_start().len()
}

fn wrapped(text: &str, bit: u8) -> bool {
    let d = delimiter(bit);
    if text.len() < 2 * d.len() || !text.starts_with(d) || !text.ends_with(d) {
        return false;
    }
    if bit == ITALIC {
        let stars = text
            .bytes()
            .take_while(|&c| c == b'*')
            .count()
            .min(text.bytes().rev().take_while(|&c| c == b'*').count());
        return stars % 2 == 1;
    }
    true
}

impl Core {
    fn spans(&self, raw: bool) -> impl Iterator<Item = (usize, usize, usize)> + '_ {
        let (s, e) = self.sel();
        let mut fence = crate::markdown::Fence::default();
        let first = if raw { 0 } else { s.block };
        (first..=e.block).filter_map(move |i| {
            let block = &self.doc.blocks[i];
            if raw && fence.in_code(block.runs.first().map_or("", |r| &r.text)) {
                return None;
            }
            if i < s.block || block.kind.is_code() || block.kind.is_image() {
                return None;
            }
            let mut a = if i == s.block { s.off } else { 0 };
            let mut z = if i == e.block { e.off } else { block.len() };
            if raw {
                let line = block.text();
                if a == 0 {
                    a = body_start(&line);
                }
                if a >= z {
                    return None;
                }
                let inner = &line[a..z];
                a += inner.len() - inner.trim_start().len();
                z -= inner.len() - inner.trim_end().len();
            }
            (a < z).then_some((i, a, z))
        })
    }

    pub fn selection_style(&self, raw: bool) -> Option<u8> {
        self.spans(raw)
            .map(|(i, a, z)| {
                let b = &self.doc.blocks[i];
                if raw {
                    let text = b.text();
                    [BOLD, ITALIC, STRIKE, HIGHLIGHT, CODE]
                        .into_iter()
                        .filter(|&bit| wrapped(&text[a..z], bit))
                        .fold(0, |v, b| v | b)
                } else {
                    b.slice(a, z).iter().fold(u8::MAX, |v, r| v & r.marks.bits)
                }
            })
            .reduce(|a, b| a & b)
    }

    pub fn format_source(&mut self, bit: u8) -> bool {
        let d = delimiter(bit);
        let (start, mut end) = self.sel();
        if start == end {
            self.checkpoint(EditKind::Other);
            let b = &mut self.doc.blocks[start.block];
            b.replace(start.off, start.off, Block::para(&d.repeat(2)).runs);
            let p = Pos::new(start.block, start.off + d.len());
            self.set_selection(p, p);
            return true;
        }
        let Some(style) = self.selection_style(true) else {
            return false;
        };
        let remove = style & bit != 0;
        let backwards = self.head == start;
        let ranges: Vec<_> = self.spans(true).collect();
        self.checkpoint(EditKind::Other);
        for (i, a, z) in ranges {
            let block = &mut self.doc.blocks[i];
            let text = block.text();
            let inner = &text[a..z];
            if wrapped(inner, bit) != remove {
                continue;
            }
            let value = if remove {
                inner[d.len()..inner.len() - d.len()].to_string()
            } else {
                format!("{d}{inner}{d}")
            };
            if i == end.block {
                end.off = end.off - (z - a) + value.len();
            }
            block.replace(a, z, Block::para(&value).runs);
        }
        if backwards {
            self.set_selection(end, start);
        } else {
            self.set_selection(start, end);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Doc;
    #[test]
    fn formatting_across_a_fence_leaves_code_intact() {
        let lines = ["title", "~~~rust", "# example", "~~~", "after"];
        let mut c = Core::new(Doc {
            blocks: lines.iter().map(|s| Block::para(s)).collect(),
        });
        c.set_selection(Pos::new(2, 0), c.doc.end());
        assert!(c.format_source(BOLD));
        assert_eq!(c.doc.blocks[2].text(), "# example");
        assert_eq!(c.doc.blocks[3].text(), "~~~");
        assert_eq!(c.doc.blocks[4].text(), "**after**");
        assert!(c.undo());
        assert_eq!(c.doc.blocks[4].text(), "after");
    }

    #[test]
    fn source_preserves_structure_direction_and_undo() {
        let lines = ["# Тест", "    - [x] один", "", "2. два "];
        let mut c = Core::new(Doc {
            blocks: lines.iter().map(|s| Block::para(s)).collect(),
        });
        let end = c.doc.end();
        c.set_selection(end, Pos::new(0, 0));
        assert!(c.format_source(BOLD));
        assert_eq!(c.doc.blocks[1].text(), "    - [x] **один**");
        assert_eq!(c.doc.blocks[3].text(), "2. **два** ");
        assert_eq!(c.selection_style(true), Some(BOLD));
        assert!(c.format_source(ITALIC));
        assert_eq!(c.doc.blocks[0].text(), "# ***Тест***");
        assert!(c.undo());
        assert!(c.format_source(BOLD));
        assert_eq!(c.anchor, end);
        assert_eq!(c.head, Pos::new(0, 0));
        for (b, line) in c.doc.blocks.iter().zip(lines) {
            assert_eq!(b.text(), line);
        }
    }
}
