//! Snapshot-based undo/redo. Map documents are small (a few hundred areas and
//! entities), so cloning the whole document per edit is simpler and more robust
//! than per-command inverse operations.

use crate::MapDocument;

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<MapDocument>,
    redo: Vec<MapDocument>,
    limit: usize,
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), limit }
    }

    /// Call before mutating `doc`. Records the current state as an undo step.
    pub fn checkpoint(&mut self, doc: &MapDocument) {
        self.undo.push(doc.clone());
        if self.limit > 0 && self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Records a checkpoint and applies `edit`.
    pub fn edit<R>(&mut self, doc: &mut MapDocument, edit: impl FnOnce(&mut MapDocument) -> R) -> R {
        self.checkpoint(doc);
        edit(doc)
    }

    pub fn undo(&mut self, doc: &mut MapDocument) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(doc, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, doc: &mut MapDocument) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(doc, next));
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AreaKind, Vec2};

    #[test]
    fn undo_redo() {
        let mut doc = MapDocument::new("h");
        let mut h = History::new(10);
        h.edit(&mut doc, |d| d.add_rect_area(AreaKind::Room, Vec2::ZERO, Vec2::ONE, 0.0, 1.0));
        h.edit(&mut doc, |d| d.add_rect_area(AreaKind::Room, Vec2::ZERO, Vec2::ONE, 0.0, 1.0));
        assert_eq!(doc.areas.len(), 2);
        assert!(h.undo(&mut doc));
        assert_eq!(doc.areas.len(), 1);
        assert!(h.redo(&mut doc));
        assert_eq!(doc.areas.len(), 2);
        h.undo(&mut doc);
        h.edit(&mut doc, |d| d.areas.clear());
        assert!(!h.can_redo(), "a new edit discards the redo stack");
    }

    #[test]
    fn limit_is_respected() {
        let mut doc = MapDocument::new("h");
        let mut h = History::new(3);
        for _ in 0..10 {
            h.edit(&mut doc, |d| d.grid_size += 1.0);
        }
        let mut n = 0;
        while h.undo(&mut doc) {
            n += 1;
        }
        assert_eq!(n, 3);
    }
}
