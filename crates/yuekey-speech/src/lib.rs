mod assets;
mod ffi;
mod portaudio;
mod worker;
use anyhow::{Context, Result, ensure};
pub use assets::*;
use ffi::*;
use libloading::Library;
use opencc_fmmseg::OpenCC;
pub use portaudio::microphones;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    path::{Path, PathBuf},
    ptr,
};
use unicode_categories::UnicodeCategories;
pub use worker::{serve, transcribe_wav};

pub const RATE: usize = 16000;
pub const WINDOW: usize = 512;
pub const MAX_SECONDS: usize = 120;

pub(crate) fn load_library(name: &str) -> Result<Library> {
    let mut paths = Vec::new();
    if let Some(dir) = std::env::var_os("YUEKEY_RUNTIME_DIR") {
        paths.push(PathBuf::from(dir).join(name));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        paths.push(dir.join(name));
        paths.push(dir.join("runtime").join(name));
    }
    #[cfg(not(windows))]
    paths.push(PathBuf::from(name));
    let mut errors = Vec::new();
    for path in paths {
        // Libraries are pinned in the build artifact; the override directory is
        // an explicit development hook. Keep the handle for every symbol's life.
        #[cfg(windows)]
        let library = unsafe {
            libloading::os::windows::Library::load_with_flags(&path, 0x100 | 0x1000)
                .map(Library::from)
        };
        #[cfg(not(windows))]
        let library = unsafe { Library::new(&path) };
        match library {
            Ok(lib) => return Ok(lib),
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    anyhow::bail!(
        "Native speech runtime {name} is missing or cannot be loaded. {}",
        errors.join("; ")
    )
}
macro_rules! api {
    ($($field:ident: $ty:ty = $symbol:literal),* $(,)?) => {
        struct Api { $($field: $ty,)* _library: Library }
        impl Api { fn load() -> Result<Self> {
            let library = load_library(if cfg!(windows) { "sherpa-onnx-c-api.dll" } else { "libsherpa-onnx-c-api.so" })?;
            unsafe {
                let get_version=library.get::<unsafe extern "C" fn()->*const c_char>(b"SherpaOnnxGetVersionStr\0")?;
                let version=get_version();
                ensure!(!version.is_null(),"Native speech runtime did not report its version");
                ensure!(CStr::from_ptr(version).to_bytes()==SHERPA_VERSION.as_bytes(),"Native speech runtime must be sherpa-onnx {SHERPA_VERSION}");
            }
            // Signatures match the pinned 1.13.8 c-api.h. Symbols cannot outlive
            // the library because its handle is retained in this owner.
            unsafe { Ok(Self { $($field: *library.get::<$ty>(concat!($symbol,"\0").as_bytes())?,)* _library: library }) }
        } }
    }
}
api! {
    create_asr: unsafe extern "C" fn(*const SherpaOnnxOfflineRecognizerConfig)->*const c_void = "SherpaOnnxCreateOfflineRecognizer",
    destroy_asr: unsafe extern "C" fn(*const c_void) = "SherpaOnnxDestroyOfflineRecognizer",
    create_stream: unsafe extern "C" fn(*const c_void)->*const c_void = "SherpaOnnxCreateOfflineStream",
    destroy_stream: unsafe extern "C" fn(*const c_void) = "SherpaOnnxDestroyOfflineStream",
    accept: unsafe extern "C" fn(*const c_void,i32,*const f32,i32) = "SherpaOnnxAcceptWaveformOffline",
    decode: unsafe extern "C" fn(*const c_void,*const c_void) = "SherpaOnnxDecodeOfflineStream",
    result: unsafe extern "C" fn(*const c_void)->*const SherpaOnnxOfflineRecognizerResult = "SherpaOnnxGetOfflineStreamResult",
    destroy_result: unsafe extern "C" fn(*const SherpaOnnxOfflineRecognizerResult) = "SherpaOnnxDestroyOfflineRecognizerResult",
    create_vad: unsafe extern "C" fn(*const SherpaOnnxVadModelConfig,f32)->*const c_void = "SherpaOnnxCreateVoiceActivityDetector",
    destroy_vad: unsafe extern "C" fn(*const c_void) = "SherpaOnnxDestroyVoiceActivityDetector",
    vad_accept: unsafe extern "C" fn(*const c_void,*const f32,i32) = "SherpaOnnxVoiceActivityDetectorAcceptWaveform",
    vad_empty: unsafe extern "C" fn(*const c_void)->i32 = "SherpaOnnxVoiceActivityDetectorEmpty",
    vad_front: unsafe extern "C" fn(*const c_void)->*const SherpaOnnxSpeechSegment = "SherpaOnnxVoiceActivityDetectorFront",
    vad_pop: unsafe extern "C" fn(*const c_void) = "SherpaOnnxVoiceActivityDetectorPop",
    destroy_segment: unsafe extern "C" fn(*const SherpaOnnxSpeechSegment) = "SherpaOnnxDestroySpeechSegment",
    vad_reset: unsafe extern "C" fn(*const c_void) = "SherpaOnnxVoiceActivityDetectorReset",
    vad_flush: unsafe extern "C" fn(*const c_void) = "SherpaOnnxVoiceActivityDetectorFlush",
    create_punct: unsafe extern "C" fn(*const SherpaOnnxOfflinePunctuationConfig)->*const c_void = "SherpaOnnxCreateOfflinePunctuation",
    destroy_punct: unsafe extern "C" fn(*const c_void) = "SherpaOnnxDestroyOfflinePunctuation",
    punctuate: unsafe extern "C" fn(*const c_void,*const c_char)->*const c_char = "SherpaOfflinePunctuationAddPunct",
    free_text: unsafe extern "C" fn(*const c_char) = "SherpaOfflinePunctuationFreeText",
}

/// Owns all three native engines. Access is serialized when moved between the
/// worker's recording threads. None of these handles are shared concurrently.
pub struct Recognizer {
    api: Api,
    asr: *const c_void,
    vad: *const c_void,
    punctuation: *const c_void,
    traditional: OpenCC,
}
// sherpa handles may move between OS threads; inference is serialized by &mut
// self and by the worker mutex. Library handle ownership remains with the engine.
unsafe impl Send for Recognizer {}
impl Drop for Recognizer {
    fn drop(&mut self) {
        unsafe {
            if !self.punctuation.is_null() {
                (self.api.destroy_punct)(self.punctuation);
            }
            if !self.vad.is_null() {
                (self.api.destroy_vad)(self.vad);
            }
            if !self.asr.is_null() {
                (self.api.destroy_asr)(self.asr);
            }
        }
    }
}
impl Recognizer {
    pub fn new(models: &Path) -> Result<Self> {
        for name in model_hashes().keys() {
            ensure!(
                models.join(name).is_file(),
                "Missing speech model {name}; run speech setup"
            );
        }
        let model = CString::new(
            models
                .join("sensevoice.int8.onnx")
                .to_str()
                .context("Model path must be UTF-8")?,
        )?;
        let tokens = CString::new(
            models
                .join("tokens.txt")
                .to_str()
                .context("Model path must be UTF-8")?,
        )?;
        let vad_model = CString::new(
            models
                .join("silero_vad.onnx")
                .to_str()
                .context("Model path must be UTF-8")?,
        )?;
        let punct_model = CString::new(
            models
                .join("punctuation.int8.onnx")
                .to_str()
                .context("Model path must be UTF-8")?,
        )?;
        let api = Api::load()?;
        let mut this = Self {
            api,
            asr: ptr::null(),
            vad: ptr::null(),
            punctuation: ptr::null(),
            traditional: OpenCC::new(),
        };
        // The upstream C API explicitly requires zero-filled configurations;
        // only pointers and numeric fields occur in these repr(C) structs.
        unsafe {
            let mut config: SherpaOnnxOfflineRecognizerConfig = std::mem::zeroed();
            config.feat_config.sample_rate = RATE as i32;
            config.feat_config.feature_dim = 80;
            config.model_config.sense_voice.model = model.as_ptr();
            config.model_config.sense_voice.language = c"yue".as_ptr();
            config.model_config.tokens = tokens.as_ptr();
            config.model_config.num_threads = 4;
            config.model_config.provider = c"cpu".as_ptr();
            config.decoding_method = c"greedy_search".as_ptr();
            config.max_active_paths = 4;
            this.asr = (this.api.create_asr)(&config);
            ensure!(!this.asr.is_null(), "Could not initialize CPU SenseVoice");
            let mut config: SherpaOnnxVadModelConfig = std::mem::zeroed();
            config.silero_vad.model = vad_model.as_ptr();
            config.silero_vad.threshold = 0.5;
            config.silero_vad.min_silence_duration = 0.6;
            config.silero_vad.min_speech_duration = 0.2;
            config.silero_vad.max_speech_duration = 20.0;
            config.silero_vad.window_size = WINDOW as i32;
            config.sample_rate = RATE as i32;
            config.num_threads = 1;
            config.provider = c"cpu".as_ptr();
            this.vad = (this.api.create_vad)(&config, 30.0);
            ensure!(!this.vad.is_null(), "Could not initialize CPU Silero VAD");
            let mut config: SherpaOnnxOfflinePunctuationConfig = std::mem::zeroed();
            config.model.ct_transformer = punct_model.as_ptr();
            config.model.num_threads = 1;
            config.model.provider = c"cpu".as_ptr();
            this.punctuation = (this.api.create_punct)(&config);
            ensure!(
                !this.punctuation.is_null(),
                "Could not initialize CPU punctuation"
            );
        }
        Ok(this)
    }
    pub fn transcribe_pcm(&mut self, pcm: &[u8], punctuation: bool) -> Result<String> {
        ensure!(
            pcm.len() % 2 == 0,
            "PCM must contain complete 16-bit samples"
        );
        ensure!(
            pcm.len() <= RATE * MAX_SECONDS * 2,
            "Maximum audio duration is 120 seconds"
        );
        self.reset();
        let mut parts = Vec::new();
        for chunk in pcm.chunks(WINDOW * 2) {
            self.accept_pcm(chunk, &mut parts)?;
        }
        let result = self.finish(parts, punctuation);
        self.reset();
        result
    }
    pub(crate) fn reset(&mut self) {
        unsafe {
            (self.api.vad_reset)(self.vad);
        }
    }
    pub(crate) fn accept_pcm(&mut self, pcm: &[u8], parts: &mut Vec<String>) -> Result<()> {
        ensure!(
            pcm.len() <= WINDOW * 2 && pcm.len() % 2 == 0,
            "Invalid PCM frame"
        );
        let mut samples = [0f32; WINDOW];
        for (out, pair) in samples.iter_mut().zip(pcm.as_chunks::<2>().0) {
            *out = i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0;
        }
        unsafe {
            (self.api.vad_accept)(self.vad, samples.as_ptr(), WINDOW as i32);
        }
        self.take_segments(parts)
    }
    fn take_segments(&mut self, parts: &mut Vec<String>) -> Result<()> {
        unsafe {
            while (self.api.vad_empty)(self.vad) == 0 {
                let segment = (self.api.vad_front)(self.vad);
                ensure!(!segment.is_null(), "Invalid native speech segment");
                let stream = (self.api.create_stream)(self.asr);
                if stream.is_null() {
                    (self.api.destroy_segment)(segment);
                    anyhow::bail!("Could not create recognition stream");
                }
                (self.api.accept)(stream, RATE as i32, (*segment).samples, (*segment).n);
                (self.api.destroy_segment)(segment);
                (self.api.vad_pop)(self.vad);
                (self.api.decode)(self.asr, stream);
                let result = (self.api.result)(stream);
                let text = if !result.is_null() && !(*result).text.is_null() {
                    CStr::from_ptr((*result).text)
                        .to_string_lossy()
                        .into_owned()
                } else {
                    String::new()
                };
                if !result.is_null() {
                    (self.api.destroy_result)(result);
                }
                (self.api.destroy_stream)(stream);
                let text = strip_tags(&text);
                if !text.is_empty() {
                    parts.push(text);
                }
            }
        }
        Ok(())
    }
    pub(crate) fn finish(&mut self, mut parts: Vec<String>, punctuation: bool) -> Result<String> {
        unsafe {
            (self.api.vad_flush)(self.vad);
        }
        self.take_segments(&mut parts)?;
        let mut text = join_chunks(&parts);
        if punctuation && !text.is_empty() {
            let input = CString::new(text.as_str())?;
            unsafe {
                let output = (self.api.punctuate)(self.punctuation, input.as_ptr());
                if !output.is_null() {
                    let punctuated = CStr::from_ptr(output).to_string_lossy().into_owned();
                    (self.api.free_text)(output);
                    if words_only(&punctuated) == words_only(&text) {
                        text = punctuated;
                    }
                }
            }
        }
        Ok(self.traditional.s2hk(&text, false).trim().to_owned())
    }
}
pub fn words_only(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !c.is_punctuation())
        .collect()
}
pub fn join_chunks(parts: &[String]) -> String {
    let mut result = String::new();
    for part in parts {
        let part = part.trim();
        if result
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric())
            && part
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            result.push(' ');
        }
        result.push_str(part);
    }
    result
}
fn strip_tags(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<|") {
        result.push_str(&rest[..start]);
        let tail = &rest[start + 2..];
        if let Some(end) = tail.find("|>") {
            rest = &tail[end + 2..];
        } else {
            result.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    result.push_str(rest);
    result.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunks_keep_chinese_and_space_ascii_words() {
        assert_eq!(
            join_chunks(&[
                " 今日 ".into(),
                "香港".into(),
                "hello".into(),
                "world".into()
            ]),
            "今日香港hello world"
        );
    }
    #[test]
    fn punctuation_cannot_rewrite_words() {
        assert_eq!(words_only("你好， Hong Kong!"), "你好HongKong");
        assert_ne!(words_only("你好"), words_only("您好。"));
    }
    #[test]
    fn special_tags_removed() {
        assert_eq!(strip_tags("<|yue|><|NEUTRAL|>你好<|Speech|>"), "你好");
    }
    #[test]
    fn opencc_hong_kong_phrases() {
        assert_eq!(
            OpenCC::new().s2hk("头发里面的软件", false),
            "頭髮裡面的軟件"
        );
    }
    #[test]
    fn all_five_runtimes_are_pinned() {
        for t in [
            "x86_64-unknown-linux-gnu",
            "aarch64-unknown-linux-gnu",
            "i686-pc-windows-msvc",
            "x86_64-pc-windows-msvc",
            "aarch64-pc-windows-msvc",
        ] {
            assert_eq!(runtime_asset(t).unwrap().1.len(), 64);
        }
    }
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn pinned_c_abi_layout() {
        // Compared with sizeof/offsetof from the upstream v1.13.8 header.
        assert_eq!(
            std::mem::size_of::<SherpaOnnxOfflineRecognizerConfig>(),
            608
        );
        assert_eq!(
            std::mem::offset_of!(SherpaOnnxOfflineRecognizerConfig, model_config),
            8
        );
        assert_eq!(
            std::mem::offset_of!(SherpaOnnxOfflineModelConfig, sense_voice),
            152
        );
        assert_eq!(std::mem::size_of::<SherpaOnnxVadModelConfig>(), 88);
        assert_eq!(
            std::mem::size_of::<SherpaOnnxOfflinePunctuationConfig>(),
            24
        );
        assert_eq!(std::mem::size_of::<SherpaOnnxSpeechSegment>(), 24);
        assert_eq!(std::mem::offset_of!(SherpaOnnxSpeechSegment, samples), 8);
    }
}
