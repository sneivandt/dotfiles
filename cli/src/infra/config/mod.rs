//! Generic configuration parsing support: category filtering, TOML section
//! loading, git-backed local state, validation helpers, and diagnostics.
//!
//! These are domain-agnostic building blocks used by per-domain config loaders
//! and the aggregate configuration composition in `app`.

pub(crate) mod category_matcher;
pub(crate) mod diagnostics;
pub(crate) mod git_state;
mod handle;
pub(crate) mod json;
pub(crate) mod section_macro;
pub(crate) mod string_or_table;
pub(crate) mod toml_loader;
pub(crate) mod validation;

pub(crate) use diagnostics::diagnostic_codes;
pub(crate) use diagnostics::{Diagnostic, DiagnosticCode, Severity};
pub use handle::ConfigHandle;
pub(crate) use section_macro::config_section;
pub(crate) use string_or_table::StringOrTable;

/// Preserve comments and spacing when replacing a value in an editable TOML document.
pub(crate) fn set_toml_item(
    table: &mut dyn toml_edit::TableLike,
    key: &str,
    mut item: toml_edit::Item,
    inline: bool,
) {
    if let Some(existing) = table.get_mut(key) {
        // Direct assignment bypasses InlineTable::insert's value conversion.
        if inline {
            item.make_value();
        }
        if let (Some(old), Some(new)) = (existing.as_value(), item.as_value_mut()) {
            *new.decor_mut() = old.decor().clone();
        }
        *existing = item;
    } else {
        table.insert(key, item);
    }
}

#[cfg(test)]
pub(crate) mod test_helpers;

#[cfg(test)]
macro_rules! test_load_missing_returns_empty {
    ($loader:path) => {
        #[test]
        fn load_missing_file_returns_empty() {
            crate::infra::config::test_helpers::assert_load_missing_returns_empty($loader);
        }
    };
}

#[cfg(test)]
pub(crate) use test_load_missing_returns_empty;

#[cfg(test)]
macro_rules! test_load_missing_unfiltered_returns_empty {
    ($loader:path) => {
        #[test]
        fn load_missing_file_returns_empty() {
            crate::infra::config::test_helpers::assert_load_missing_unfiltered_returns_empty(
                $loader,
            );
        }
    };
}

#[cfg(test)]
pub(crate) use test_load_missing_unfiltered_returns_empty;
