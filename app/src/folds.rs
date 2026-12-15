//! Folds belong to the view. Document positions always refer to the complete note.
use notedd_editor::model::{Block, Kind, Pos};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct Folds {
    ends: Vec<usize>,
    titles: HashMap<usize, (u8, String)>,
    dirty: bool,
    closed: BTreeSet<usize>,
    pub hidden: Vec<bool>,
}

fn source_heading(text: &str, fence: &mut notedd_editor::markdown::Fence) -> Option<u8> {
    let line = text.trim_start_matches(' ');
    if fence.in_code(text) || text.len() - line.len() > 3 {
        return None;
    }
    let c = *line.as_bytes().first()?;
    let len = line.bytes().take_while(|&ch| ch == c).count();
    (c == b'#' && len <= 6 && (len == line.len() || line[len..].starts_with([' ', '\t'])))
        .then_some(len as u8)
}

impl Folds {
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }
    pub fn rebuild(&mut self, blocks: &[Block], raw: bool) {
        if !self.dirty && self.ends.len() == blocks.len() {
            return;
        }
        self.dirty = false;
        let old_titles = std::mem::take(&mut self.titles);
        self.ends.clear();
        self.ends.resize(blocks.len(), 0);
        let mut stack: Vec<(usize, u8)> = Vec::new();
        let mut fence = notedd_editor::markdown::Fence::default();
        for (i, block) in blocks.iter().enumerate() {
            let level = if raw {
                source_heading(block.runs.first().map_or("", |r| &r.text), &mut fence)
            } else if let Kind::Heading(n) = block.kind {
                Some(n)
            } else {
                None
            };
            let Some(level) = level else { continue };
            self.titles.insert(i, (level, block.text()));
            while stack.last().is_some_and(|&(_, n)| n >= level) {
                let (start, _) = stack.pop().unwrap();
                self.ends[start] = i;
            }
            stack.push((i, level));
        }
        for (start, _) in stack {
            self.ends[start] = blocks.len();
        }
        // A line inserted above a section changes its index. Remap only
        // unambiguous names so a different section never inherits the fold.
        if !self.closed.is_empty() && old_titles != self.titles {
            let mut unique = HashMap::new();
            for (&i, title) in &self.titles {
                unique
                    .entry(title)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(i));
            }
            self.closed = self
                .closed
                .iter()
                .filter_map(|i| {
                    let title = old_titles.get(i)?;
                    if self.titles.get(i) == Some(title) {
                        Some(*i)
                    } else {
                        unique.get(title).copied().flatten()
                    }
                })
                .collect();
        }
        self.closed.retain(|&i| self.ends[i] > i + 1);
        self.update();
    }
    fn update(&mut self) {
        self.hidden.clear();
        self.hidden.resize(self.ends.len(), false);
        for &start in &self.closed {
            if !self.hidden[start] {
                self.hidden[start + 1..self.ends[start]].fill(true);
            }
        }
    }
    pub fn marker(&self, i: usize) -> Option<bool> {
        (self.ends.get(i).copied()? > i + 1 && !self.hidden[i]).then(|| self.closed.contains(&i))
    }
    pub fn toggle(&mut self, i: usize) {
        if !self.closed.remove(&i) && self.marker(i).is_some() {
            self.closed.insert(i);
        }
        self.update();
    }
    pub fn reveal(&mut self, (a, z): (Pos, Pos)) -> bool {
        let before = self.closed.len();
        self.closed
            .retain(|&i| z.block <= i || a.block >= self.ends[i]);
        if self.closed.len() != before {
            self.update();
            return true;
        }
        false
    }
    pub fn hidden_at(&self, i: usize) -> bool {
        self.hidden.get(i).copied().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notedd_editor::Core;
    #[test]
    fn nested_folds_remember_children_and_reveal_search_hits() {
        let text = "T\n# A\n## B\nbody\n## C\ntext\n# D";
        let c = Core::from_markdown(text);
        let mut f = Folds::default();
        f.rebuild(&c.doc.blocks, false);
        f.toggle(2);
        f.toggle(1);
        assert_eq!(f.hidden, [false, false, true, true, true, true, false]);
        f.toggle(1);
        assert!(f.hidden_at(3));
        f.toggle(1);
        let p = Pos::new(3, 0);
        assert!(f.reveal((p, p)));
        assert!(!f.hidden.iter().any(|&b| b));
        assert_eq!(f.marker(6), None);
        assert_eq!(c.markdown(), text);
    }

    #[test]
    fn edits_above_a_section_keep_its_fold_on_the_correct_title() {
        let mut c = Core::from_markdown("T\n# A\ntext\n# B\nmore");
        let mut f = Folds::default();
        f.rebuild(&c.doc.blocks, false);
        f.toggle(3);
        c.doc.blocks.insert(1, Block::para("new"));
        f.rebuild(&c.doc.blocks, false);
        assert_eq!(f.marker(4), Some(true));
        assert!(f.hidden_at(5));
        c.doc.blocks[4] = Block::para("ordinary");
        f.invalidate();
        f.rebuild(&c.doc.blocks, false);
        assert!(!f.hidden_at(5));
    }
    #[test]
    fn source_skips_fenced_examples_and_empty_sections() {
        let blocks: Vec<_> = "# A\n# B\n~~~md\n# example\n~~~\n## C\nbody"
            .lines()
            .map(Block::para)
            .collect();
        let mut f = Folds::default();
        f.rebuild(&blocks, true);
        assert_eq!(f.marker(0), None);
        assert_eq!(f.marker(3), None);
        f.toggle(1);
        assert!(f.hidden_at(6));
        assert!(f.reveal((Pos::new(1, 0), Pos::new(6, 1))));
    }
}
