//! The real [`Host`]: Tauri events, Core Audio sources, Whisper, Finder.
//!
//! Nothing here runs in tests: it needs a window, devices, a model file and
//! the user's permissions.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use mneme_audio::{
    MicChoice, MicSource, PermissionStatus, SystemAudioSource, microphone_permission_status,
    request_microphone_permission, request_system_audio_permission, system_audio_permission_status,
};
use mneme_chat_client::{self as chat, ApiKey, KeyStore};
use mneme_pipeline::{AudioSource, Transcriber};
use mneme_transcribe::WhisperEngine;
use tauri::{AppHandle, Emitter};

use crate::app::{
    APP_VERSION, BundledModel, Host, ModelPlan, OpenedModel, PermissionKind, Result, ServerModel,
};
use crate::dto;
use crate::tray;
use crate::updater::{self, AppUpdater};

/// Event carrying a `RecordingState`: on every change, and about once a
/// second while a meeting records.
pub const RECORDING_STATE_EVENT: &str = "recording-state";
/// Event carrying a `DownloadProgress`.
pub const DOWNLOAD_PROGRESS_EVENT: &str = "download-progress";
/// Event carrying an `EnhanceState`.
pub const ENHANCE_STATE_EVENT: &str = "enhance-state";
/// Event carrying `{ meetingId, text }`: the enhanced text so far.
pub const ENHANCE_TEXT_EVENT: &str = "enhance-text";
/// Event carrying an `UpdateStatus`, after every update check.
pub const UPDATE_STATUS_EVENT: &str = "update-status";

pub struct TauriHost {
    app: AppHandle,
    /// Installs a new version from inside the app (issue 047).
    updater: AppUpdater<tauri::Wry>,
}

impl TauriHost {
    pub fn new(app: AppHandle) -> Self {
        Self {
            updater: AppUpdater::new(app.clone()),
            app,
        }
    }
}

/// Runs `/usr/bin/open` with these arguments. `open` hands the request to
/// Finder, System Settings or the browser and returns; it opens no network
/// connection itself.
fn open(arguments: &[&std::ffi::OsStr]) -> Result<()> {
    let status = Command::new("/usr/bin/open")
        .args(arguments)
        .status()
        .map_err(|e| format!("Could not run open: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("open failed ({status})"))
    }
}

impl Host for TauriHost {
    fn recording_state(&self, state: &dto::RecordingState) {
        if let Err(error) = self.app.emit(RECORDING_STATE_EVENT, state.clone()) {
            eprintln!("mneme: sending the recording state: {error}");
        }
        // The menu bar icon follows the same state as the window.
        tray::recording_state_changed(&self.app, state);
    }

    fn starting(&self) {
        tray::redraw(&self.app);
    }

    fn download_progress(&self, progress: &dto::DownloadProgress) {
        if let Err(error) = self.app.emit(DOWNLOAD_PROGRESS_EVENT, progress.clone()) {
            eprintln!("mneme: sending download progress: {error}");
        }
        // A download that ended may have installed the first model.
        if progress.state != "downloading" {
            tray::refresh(&self.app);
        }
    }

    fn load_transcriber(&self, model_path: &Path) -> Result<Arc<dyn Transcriber>> {
        WhisperEngine::silence_log();
        let engine = WhisperEngine::load(model_path)
            .map_err(|e| format!("The transcription model could not be loaded: {e}"))?;
        Ok(Arc::new(engine))
    }

    fn sources(&self, microphone: &MicChoice) -> Vec<Box<dyn AudioSource>> {
        vec![
            Box::new(MicSource::with_choice(microphone.clone())),
            Box::new(SystemAudioSource::new()),
        ]
    }

    fn microphones(&self) -> Vec<dto::Microphone> {
        mneme_audio::input_devices()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    fn microphone_permission(&self) -> PermissionStatus {
        microphone_permission_status()
    }

    fn request_microphone_permission(&self) -> PermissionStatus {
        request_microphone_permission()
    }

    fn system_audio_permission(&self) -> Option<PermissionStatus> {
        system_audio_permission_status()
    }

    fn request_system_audio_permission(&self) -> Option<PermissionStatus> {
        request_system_audio_permission()
    }

    fn reveal(&self, path: &Path) -> Result<()> {
        open(&["-R".as_ref(), path.as_os_str()])
    }

    fn trash(&self, path: &Path) -> Result<()> {
        move_to_trash(path)
    }

    fn computer_name(&self) -> String {
        computer_name()
    }

    fn open_privacy_settings(&self, kind: PermissionKind) -> Result<()> {
        open(&[kind.settings_url().as_ref()])
    }

    fn enhance_state(&self, state: &dto::EnhanceState) {
        if let Err(error) = self.app.emit(ENHANCE_STATE_EVENT, state.clone()) {
            eprintln!("mneme: sending the enhancement state: {error}");
        }
    }

    fn enhance_text(&self, text: &dto::EnhanceText) {
        if let Err(error) = self.app.emit(ENHANCE_TEXT_EVENT, text.clone()) {
            eprintln!("mneme: sending the enhanced text: {error}");
        }
    }

    fn notes_keys(&self) -> &dyn KeyStore {
        notes_keys()
    }

    /// The server adapter, or the bundled engine loaded from the model file.
    fn open_notes_model(&self, plan: ModelPlan) -> Result<OpenedModel> {
        match plan {
            ModelPlan::Server(plan) => Ok(ServerModel::open(plan)),
            ModelPlan::Bundled {
                path,
                context_tokens,
            } => BundledModel::open(&path, context_tokens),
        }
    }

    /// NSOpenPanel through `rfd`. Called off the main thread; `rfd` runs the
    /// panel on the main thread and waits for it.
    #[cfg(target_os = "macos")]
    fn pick_model_file(&self) -> Option<std::path::PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choose a notes model file")
            .add_filter("GGUF model", &["gguf"])
            .pick_file()
    }

    #[cfg(not(target_os = "macos"))]
    fn pick_model_file(&self) -> Option<std::path::PathBuf> {
        None
    }

    /// NSOpenPanel through `rfd`, as `pick_model_file`.
    #[cfg(target_os = "macos")]
    fn pick_meetings_folder(&self, current: &std::path::Path) -> Option<std::path::PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choose where to save meetings")
            .set_directory(current)
            .pick_folder()
    }

    #[cfg(not(target_os = "macos"))]
    fn pick_meetings_folder(&self, _current: &std::path::Path) -> Option<std::path::PathBuf> {
        None
    }

    fn list_server_models(&self, base_url: &str, key: Option<&ApiKey>) -> Result<Vec<String>> {
        chat::list_models(base_url, key).map_err(|e| e.to_string())
    }

    fn fetch_releases(&self) -> Result<Vec<mneme_update_check::Release>> {
        mneme_update_check::fetch_releases(APP_VERSION).map_err(|e| e.to_string())
    }

    fn update_status(&self, status: &dto::UpdateStatus) {
        if let Err(error) = self.app.emit(UPDATE_STATUS_EVENT, status.clone()) {
            eprintln!("mneme: sending the update status: {error}");
        }
    }

    fn open_web_page(&self, url: &str) -> Result<()> {
        // Only an https page; `open` hands it to the default browser.
        if !url.starts_with("https://") {
            return Err(format!("Not a web page: {url}"));
        }
        open(&[std::ffi::OsStr::new(url)])
    }

    fn app_bundle(&self) -> Option<PathBuf> {
        updater::app_bundle(&std::env::current_exe().ok()?)
    }

    fn download_update(
        &self,
        version: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<()> {
        self.updater.download(version, progress)
    }

    fn install_update(&self, version: &str) -> Result<()> {
        self.updater.install(version)
    }

    fn restart(&self) {
        // Goes through RunEvent::Exit, so `shutdown` runs first.
        self.app.request_restart();
    }
}

#[cfg(target_os = "macos")]
fn notes_keys() -> &'static dyn KeyStore {
    &chat::Keychain
}

/// No Keychain off macOS: no key is ever saved.
#[cfg(not(target_os = "macos"))]
fn notes_keys() -> &'static dyn KeyStore {
    struct NoKeys;
    impl KeyStore for NoKeys {
        fn read(&self, _host: &str) -> std::result::Result<Option<String>, chat::ChatError> {
            Ok(None)
        }
        fn write(&self, _host: &str, _secret: &str) -> std::result::Result<(), chat::ChatError> {
            Err(chat::ChatError::Keychain {
                message: "API keys are only kept on macOS.".to_owned(),
            })
        }
        fn delete(&self, _host: &str) -> std::result::Result<(), chat::ChatError> {
            Ok(())
        }
    }
    &NoKeys
}

/// The Mac's name from System Settings, General, Sharing, as `scutil`
/// reads it from the local configuration. No network lookup, unlike
/// `NSHost`. Empty when it cannot be read.
#[cfg(target_os = "macos")]
fn computer_name() -> String {
    std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|name| name.trim().to_owned())
        .unwrap_or_default()
}

#[cfg(not(target_os = "macos"))]
fn computer_name() -> String {
    String::new()
}

/// Moves `path` to the user's Trash with `NSFileManager`, as Finder's Move
/// to Trash does: Put Back works on it afterwards. Local only; nothing is
/// sent anywhere.
#[cfg(target_os = "macos")]
fn move_to_trash(path: &Path) -> Result<()> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    let path_str = path
        .to_str()
        .ok_or_else(|| format!("The folder name of {} is not valid text.", path.display()))?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path_str));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|error| {
            format!(
                "Could not move the meeting to the Trash: {}",
                error.localizedDescription()
            )
        })
}

#[cfg(not(target_os = "macos"))]
fn move_to_trash(_path: &Path) -> Result<()> {
    Err("Moving to the Trash is only supported on macOS.".to_owned())
}
