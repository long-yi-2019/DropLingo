//! Shared types for Ren'Py text extraction and translation.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Character,
    Dialogue,
    Narration,
    Choice,
    Interface,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub source: String,
    pub file: String,
    pub line: usize,
    pub kind: Kind,
    pub speaker: Option<String>,
}

/// A static script segment and the most recent unambiguous preceding entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scene {
    pub name: String,
    pub branch: usize,
    pub previous: Option<usize>,
}

pub trait Translator {
    fn translate(&mut self, batch: &[Entry]) -> Result<Vec<String>, String>;

    /// Services that retry a batch also check the flag before every retry.
    fn translate_cancellable(
        &mut self,
        batch: &[Entry],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        if cancelled() {
            return Err(CANCELLED.into());
        }
        self.translate(batch)
    }
}

mod archive;
pub mod extract;
pub mod fonts;
mod rpyc;
mod validate;
pub use validate::{control_ranges, validate, validate_partial};
mod translate;
pub use translate::{translate, translate_with_progress, CANCELLED};
mod game;
mod patch;
pub use extract::native::NativeChinese;
pub use game::{Game, Scan, ScanProgress, SCAN_CANCELLED};
pub use patch::{
    chinese_font, parse_patch, portable_patch, portable_with_lookups, LookupPlan, ParsedPatch,
    PatchRevision,
};
mod mock;
pub use mock::MockTranslator;
