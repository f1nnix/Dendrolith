//! Asks git and understands what it says. Nothing here knows of windows.
//!
//! Git itself is asked, not a library: hooks, signing, filters, credentials and
//! the file system monitor work as they do in a terminal. What makes it fast is
//! that Apple's wrapper is stepped over, that questions go side by side, and
//! that a repository never asks its submodules: each is asked for itself.

pub mod blame;
pub mod conflict;
pub mod detail;
pub mod diff;
pub mod find;
pub mod graph;
pub mod log;
pub mod oid;
pub mod patch;
pub mod refs;
pub mod run;
pub mod status;
pub mod words;

pub use oid::Oid;

/// Splits at zero bytes; a last empty piece is none.
pub(crate) fn zeros(b: &[u8]) -> impl Iterator<Item = &[u8]> {
    let b = b.strip_suffix(&[0]).unwrap_or(b);
    let some = !b.is_empty();
    b.split(|c| *c == 0).filter(move |_| some)
}

pub(crate) fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

pub(crate) fn number(b: &[u8]) -> i64 {
    std::str::from_utf8(b).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}
