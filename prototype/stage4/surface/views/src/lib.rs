//! Probe of stage 4, step 1, station "surface": what the core draws for third-party plugins
//! (`docs/plans/stage-4/report-step-1-surface.md`).
//!
//! - [`content`]: the table and the form as data, the shape of the WIT proposed for 0.4.0;
//! - [`table`]: the table on `DataTable` of gpui-kit, rows asked for in pages;
//! - [`form`]: the form on `Form`, `Input`, `NumberInput`, `Checkbox`, `Select`;
//! - [`dialogs`]: the dialogs of permissions and of confirmation;
//! - [`clipboard`]: the clipboard as a service of the core outside of the main thread;
//! - [`sample`]: synthetic data: a table of 10 000 rows, a form, the window Plugins.

pub mod clipboard;
pub mod content;
pub mod dialogs;
pub mod form;
pub mod sample;
pub mod shell;
pub mod table;

// String resources of the probe (QA-4).
rust_i18n::i18n!("locales", fallback = "en");
