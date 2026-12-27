//! Stands in for `whisper.rs` in a build without the `whisper` feature. Nothing here ever runs:
//! `engine::cpu_supported` says no, so Windows' own recognizer listens instead.

use crate::voice::engine::{Engine, EngineError};
use crate::voice::model::ModelId;
use crate::voice::vocab::{Focus, Hints};

const NOT_BUILT: &str = "this build has no whisper.cpp engine";

pub fn threads() -> i32 {
    0
}

pub struct Tuning;

impl Tuning {
    pub fn for_model(_: ModelId) -> Tuning {
        Tuning
    }
}

pub struct Whisper(());

impl Whisper {
    pub fn load_tuned(_: &[u8], _: Tuning, _: &'static str) -> Result<Self, EngineError> {
        Err(EngineError::Failed(NOT_BUILT.into()))
    }

    pub fn set_prompt(&mut self, _: Focus, _: &Hints) {}
}

impl Engine for Whisper {
    fn language(&self) -> &str {
        ""
    }

    fn transcribe(&mut self, _: &[i16]) -> Result<String, EngineError> {
        Err(EngineError::Failed(NOT_BUILT.into()))
    }
}
