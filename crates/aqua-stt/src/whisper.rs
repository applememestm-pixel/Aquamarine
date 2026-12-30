//! Lightweight multilingual Whisper model. The model stays on the device.
use std::path::Path;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

pub const TAG: &str = "whisper-tiny-q5_1";
pub const FILE: super::FileSpec = super::FileSpec {
    name: "ggml-tiny-q5_1.bin",
    size: 32_152_673,
    sha256: "818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7",
};
pub const URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny-q5_1.bin";

pub struct Recognizer {
    state: WhisperState,
    threads: i32,
}

impl Recognizer {
    pub fn load(dir: &Path, threads: usize) -> Result<Self, String> {
        whisper_rs::install_logging_hooks();
        let mut params = WhisperContextParameters::default();
        params.use_gpu(false);
        let context = WhisperContext::new_with_params(dir.join(FILE.name), params)
            .map_err(|e| e.to_string())?;
        let state = context.create_state().map_err(|e| e.to_string())?;
        Ok(Self { state, threads: threads as i32 })
    }

    pub fn transcribe(&mut self, pcm: &[f32], language: Option<&str>) -> Result<String, String> {
        if pcm.len() < super::SAMPLE_RATE / 10 {
            return Ok(String::new());
        }
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(self.threads);
        params.set_language(language);
        params.set_translate(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_print_special(false);
        self.state.full(params, pcm).map_err(|e| e.to_string())?;
        let mut text = String::new();
        for segment in self.state.as_iter() {
            text.push_str(&segment.to_str_lossy().map_err(|e| e.to_string())?);
        }
        Ok(text.trim().to_owned())
    }
}
