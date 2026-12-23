//! The source files of the app that need no Windows, compiled for the proofs.
//! They are the real files, not copies: a change in the app is proved again.
#![allow(dead_code)]

#[path = "../../src/arrows.rs"]
mod arrows;
#[path = "../../src/bookmarks.rs"]
mod bookmarks;
#[path = "../../src/closed_tabs.rs"]
mod closed_tabs;
#[path = "../../src/json.rs"]
mod json;
#[path = "../../src/lines.rs"]
mod lines;
#[path = "../../src/split.rs"]
mod split;
#[path = "../../src/undo.rs"]
mod undo;
#[path = "../../src/whitespace.rs"]
mod whitespace;

#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod every_state;

// Stand-ins for the names that these files take from the rest of the app.
// No proof goes through them.

mod markdown {
    pub fn is_markdown(_: &str) -> bool {
        false
    }
}

mod syntax {
    #[derive(PartialEq)]
    pub enum Kind {
        Xml,
    }
    pub fn kind(_: &str) -> Option<Kind> {
        None
    }
}

mod session {
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct TabState;

    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct SplitSnap {
        pub mode: String,
        pub panes: Vec<usize>,
        pub active_pane: usize,
        pub ratios: Vec<i32>,
    }
}
