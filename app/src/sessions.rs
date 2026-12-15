//! Keep recent editing sessions in memory. A synced change or mode switch
//! invalidates old positions and undo snapshots for that document.
use gpui::{Pixels, Point};
use notedd_editor::Core;
use std::path::PathBuf;

const RECENT_LIMIT: usize = 8;

struct Document {
    path: PathBuf,
    source: String,
    raw: bool,
}

pub struct Session {
    pub core: Core,
    pub folds: crate::folds::Folds,
    pub scroll: Point<Pixels>,
    pub downstream: bool,
}

#[derive(Default)]
pub struct Sessions {
    active: Option<Document>,
    recent: Vec<(Document, Session)>,
}

impl Sessions {
    pub fn saved(&mut self, path: PathBuf, text: &str) {
        if let Some(active) = &mut self.active {
            active.path = path;
            text.clone_into(&mut active.source);
        }
    }

    pub fn switch(
        &mut self,
        path: PathBuf,
        source: &str,
        raw: bool,
        leaving: Session,
    ) -> Option<Session> {
        let next = Document {
            path,
            source: source.to_owned(),
            raw,
        };
        if let Some(previous) = self.active.replace(next) {
            self.recent.push((previous, leaving));
        }
        let active = self.active.as_ref().unwrap();
        let found = self
            .recent
            .iter()
            .rposition(|(doc, _)| doc.path == active.path)
            .map(|index| self.recent.remove(index));
        if self.recent.len() > RECENT_LIMIT {
            self.recent.remove(0);
        }
        found
            .filter(|(doc, _)| doc.source == source && doc.raw == raw)
            .map(|(_, session)| session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};
    use notedd_editor::Pos;

    fn session(text: &str) -> Session {
        Session {
            core: Core::from_markdown(text),
            folds: Default::default(),
            scroll: point(px(0.), px(-150.)),
            downstream: false,
        }
    }

    #[test]
    fn switching_keeps_selection_scroll_and_independent_undo() {
        let mut sessions = Sessions::default();
        sessions.switch("a".into(), "one", false, session(""));
        let mut a = session("one");
        a.core.insert_text("!");
        a.core.set_selection(Pos::new(0, 1), Pos::new(0, 3));
        sessions.saved("a".into(), "one!");
        assert!(sessions.switch("b".into(), "two", false, a).is_none());
        let mut old = sessions
            .switch("a".into(), "one!", false, session("two"))
            .unwrap();
        assert_eq!(old.scroll.y, px(-150.));
        assert_eq!(old.core.sel(), (Pos::new(0, 1), Pos::new(0, 3)));
        assert!(old.core.undo());
        assert_eq!(old.core.markdown(), "one");
    }

    #[test]
    fn synced_edits_and_editor_changes_discard_stale_history() {
        let mut sessions = Sessions::default();
        sessions.switch("a".into(), "old", false, session(""));
        sessions.switch("b".into(), "other", false, session("old"));
        assert!(sessions
            .switch("a".into(), "remote", false, session("other"))
            .is_none());
        assert!(sessions
            .switch("a".into(), "remote", true, session("remote"))
            .is_none());
    }
}
