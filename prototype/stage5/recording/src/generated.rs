//! The recorder generated from the WIT files by `build.rs` (`codegen.rs`).

#![allow(clippy::all, clippy::pedantic, unused_variables)]

use std::sync::Arc;

use serde_json::{Map, Value};
use webcyclone_plugin_api as api;

use crate::{
    json::{Json, field, object, variant},
    tap::{Answers, Calling, Function, Tap, answer, put, tagged},
};

include!(concat!(env!("OUT_DIR"), "/recorder.rs"));
