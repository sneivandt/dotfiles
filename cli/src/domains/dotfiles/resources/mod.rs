//! Resource implementations for the dotfiles core domain.

pub(crate) mod launcher;
pub(crate) mod path_entry;

#[cfg(test)]
#[path = "tests/path_entry.rs"]
mod tests;
