//! The document being edited, with undo and redo.

use crate::gpx::{Document, Line, Named};

const HISTORY: usize = 200;

/// Consecutive edits with the same group are undone in one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Drag(Line, usize),
    Name(Named),
    Elevation(Line, usize),
}

#[derive(Default)]
pub struct Editor {
    document: Document,
    /// Identifies the document's state, to tell whether it changed.
    revision: u64,
    saved: u64,
    latest: u64,
    undo: Vec<(Document, u64)>,
    redo: Vec<(Document, u64)>,
    group: Option<Group>,
}

impl Editor {
    /// Replaces the document. Revisions stay unique across documents.
    pub fn load(&mut self, document: Document) {
        let revision = self.latest + 1;
        *self = Self {
            document,
            revision,
            saved: revision,
            latest: revision,
            ..Self::default()
        };
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_modified(&self) -> bool {
        self.revision != self.saved
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.revision;
        self.group = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn edit<T>(&mut self, group: Option<Group>, change: impl FnOnce(&mut Document) -> T) -> T {
        if group.is_none() || group != self.group {
            self.undo.push((self.document.clone(), self.revision));
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.group = group;
        self.redo.clear();
        self.latest += 1;
        self.revision = self.latest;
        change(&mut self.document)
    }

    pub fn end_group(&mut self) {
        self.group = None;
    }

    pub fn undo(&mut self) {
        if let Some((document, revision)) = self.undo.pop() {
            let current = std::mem::replace(&mut self.document, document);
            self.redo.push((current, self.revision));
            self.revision = revision;
            self.group = None;
        }
    }

    pub fn redo(&mut self) {
        if let Some((document, revision)) = self.redo.pop() {
            let current = std::mem::replace(&mut self.document, document);
            self.undo.push((current, self.revision));
            self.revision = revision;
            self.group = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_returns_to_the_saved_state() {
        let mut editor = Editor::default();
        editor.edit(None, |d| d.add_track());
        assert!(editor.is_modified());
        editor.undo();
        assert!(!editor.is_modified());
        editor.redo();
        assert_eq!(editor.document().track_count(), 1);
    }

    #[test]
    fn a_group_is_one_step() {
        let mut editor = Editor::default();
        let line = editor.edit(None, |d| d.add_track());
        editor.edit(None, |d| d.insert_point(line, 0, [0.0, 0.0]));
        for x in 1..5 {
            let group = Some(Group::Drag(line, 0));
            editor.edit(group, |d| d.move_point(line, 0, [f64::from(x), 0.0]));
        }
        editor.undo();
        assert_eq!(editor.document().positions(line), [[0.0, 0.0]]);
    }
}
