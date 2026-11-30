//! Probe of stage 3, step 1: native views of built-in plugins (report
//! `docs/plans/stage-3/report-step-1-views.md`).
//!
//! - [`view_api`]: what a built-in plugin sees (in the product the crate `webcyclone-view-api`);
//! - [`host`]: what the core does with the views (in the product a part of `webcyclone-ui`);
//! - [`git`]: the plugin, its data half without GPUI and its module of views;
//! - [`graph`]: the log graph without GPUI.

pub mod git;
pub mod graph;
pub mod host;
pub mod view_api;

// String resources of the probe (QA-4).
rust_i18n::i18n!("locales", fallback = "en");
