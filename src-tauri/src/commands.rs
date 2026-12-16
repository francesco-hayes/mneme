//! One Tauri command per method of the frontend contract
//! (`src/lib/api/types.ts`). Each runs its [`AppCore`] call on the blocking
//! thread pool, so neither the window nor the async runtime waits on file
//! access, a model load, a stop or a permission prompt.

use std::fs::File;
use std::sync::Arc;

use mneme_store::SettingsPatch;
use tauri::{AppHandle, State};

use crate::app::{AppCore, PermissionKind};
use crate::dto;

type CommandResult<T> = Result<T, String>;

/// What Tauri manages for the commands.
pub struct AppState {
    /// The core, or why it could not be opened at launch. Every command then
    /// fails with that message instead of the app refusing to start.
    pub core: CommandResult<Arc<AppCore>>,
    /// Held for the life of the process: the single-instance lock.
    pub _instance_lock: Option<File>,
}

async fn run<T, F>(state: State<'_, AppState>, call: F) -> CommandResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Arc<AppCore>) -> CommandResult<T> + Send + 'static,
{
    let core = state.core.clone()?;
    tauri::async_runtime::spawn_blocking(move || call(&core))
        .await
        .map_err(|e| format!("The request did not finish: {e}"))?
}

#[tauri::command]
pub async fn list_meetings(state: State<'_, AppState>) -> CommandResult<Vec<dto::MeetingSummary>> {
    run(state, |core| core.list_meetings()).await
}

#[tauri::command]
pub async fn get_meeting(state: State<'_, AppState>, id: String) -> CommandResult<dto::Meeting> {
    run(state, move |core| core.get_meeting(&id)).await
}

#[tauri::command]
pub async fn get_transcript(
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<Vec<dto::TranscriptLine>> {
    run(state, move |core| core.get_transcript(&id)).await
}

#[tauri::command]
pub async fn start_meeting(
    state: State<'_, AppState>,
    collection: Option<String>,
) -> CommandResult<dto::Meeting> {
    run(state, move |core| {
        core.start_meeting_in(collection.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn stop_meeting(state: State<'_, AppState>) -> CommandResult<dto::Meeting> {
    run(state, |core| core.stop_meeting()).await
}

#[tauri::command]
pub async fn save_notes(
    state: State<'_, AppState>,
    id: String,
    notes: String,
) -> CommandResult<dto::MeetingSummary> {
    run(state, move |core| core.save_notes(&id, &notes)).await
}

#[tauri::command]
pub async fn rename_meeting(
    state: State<'_, AppState>,
    id: String,
    title: String,
) -> CommandResult<dto::MeetingSummary> {
    run(state, move |core| core.rename_meeting(&id, &title)).await
}

#[tauri::command]
pub async fn show_in_finder(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    run(state, move |core| core.show_in_finder(&id)).await
}

#[tauri::command]
pub async fn delete_meeting(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    run(state, move |core| core.delete_meeting(&id)).await
}

#[tauri::command]
pub async fn mark_interrupted(
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<dto::Meeting> {
    run(state, move |core| core.mark_interrupted(&id)).await
}

#[tauri::command]
pub async fn move_meeting(
    state: State<'_, AppState>,
    id: String,
    collection: Option<String>,
) -> CommandResult<dto::MeetingSummary> {
    run(state, move |core| {
        core.move_meeting(&id, collection.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn list_collections(state: State<'_, AppState>) -> CommandResult<Vec<String>> {
    run(state, |core| core.list_collections()).await
}

#[tauri::command]
pub async fn create_collection(state: State<'_, AppState>, name: String) -> CommandResult<String> {
    run(state, move |core| core.create_collection(&name)).await
}

#[tauri::command]
pub async fn rename_collection(
    state: State<'_, AppState>,
    name: String,
    new_name: String,
) -> CommandResult<String> {
    run(state, move |core| core.rename_collection(&name, &new_name)).await
}

#[tauri::command]
pub async fn delete_collection(state: State<'_, AppState>, name: String) -> CommandResult<()> {
    run(state, move |core| core.delete_collection(&name)).await
}

#[tauri::command]
pub async fn get_recording_state(state: State<'_, AppState>) -> CommandResult<dto::RecordingState> {
    run(state, |core| Ok(core.recording_state())).await
}

#[tauri::command]
pub async fn list_models(state: State<'_, AppState>) -> CommandResult<Vec<dto::ModelInfo>> {
    run(state, |core| Ok(core.list_models())).await
}

#[tauri::command]
pub async fn download_model(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    run(state, move |core| core.download_model(&id)).await
}

#[tauri::command]
pub async fn cancel_download(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    run(state, move |core| {
        core.cancel_download(&id);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn delete_model(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    run(state, move |core| core.delete_model(&id)).await
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> CommandResult<dto::Settings> {
    run(state, |core| {
        Ok(core.settings_for_window(core.get_settings()))
    })
    .await
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> CommandResult<dto::Settings> {
    // Through the shortcut module: a new global shortcut is registered
    // with the system before it is saved.
    run(state, move |core| {
        crate::shortcut::update_settings(&app, core, &patch)
            .map(|settings| core.settings_for_window(settings))
    })
    .await
}

/// The folder the user picked to save meetings in, or `null` when the
/// picker was cancelled. Saves nothing.
#[tauri::command]
pub async fn choose_meetings_folder(state: State<'_, AppState>) -> CommandResult<Option<String>> {
    run(state, |core| Ok(core.choose_meetings_folder())).await
}

#[tauri::command]
pub async fn list_microphones(state: State<'_, AppState>) -> CommandResult<Vec<dto::Microphone>> {
    run(state, |core| Ok(core.list_microphones())).await
}

#[tauri::command]
pub async fn get_permissions(state: State<'_, AppState>) -> CommandResult<dto::Permissions> {
    run(state, |core| Ok(core.permissions())).await
}

#[tauri::command]
pub async fn request_permission(
    state: State<'_, AppState>,
    kind: String,
) -> CommandResult<&'static str> {
    let kind = PermissionKind::parse(&kind)?;
    run(state, move |core| Ok(core.request_permission(kind))).await
}

// ---- Enhanced notes (issue 042) ----

#[tauri::command]
pub async fn enhance_meeting(
    state: State<'_, AppState>,
    id: String,
    replace_edited: Option<bool>,
) -> CommandResult<()> {
    run(state, move |core| {
        core.enhance_meeting(&id, replace_edited.unwrap_or(false))
    })
    .await
}

#[tauri::command]
pub async fn approve_host(state: State<'_, AppState>, host: String) -> CommandResult<()> {
    run(state, move |core| core.approve_host(&host)).await
}

#[tauri::command]
pub async fn cancel_enhance(state: State<'_, AppState>) -> CommandResult<()> {
    run(state, |core| {
        core.cancel_enhance();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn get_enhanced_notes(
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<Option<dto::EnhancedNotes>> {
    run(state, move |core| core.get_enhanced_notes(&id)).await
}

#[tauri::command]
pub async fn save_enhanced_notes(
    state: State<'_, AppState>,
    id: String,
    text: String,
) -> CommandResult<()> {
    run(state, move |core| core.save_enhanced_notes(&id, &text)).await
}

#[tauri::command]
pub async fn list_notes_models(
    state: State<'_, AppState>,
) -> CommandResult<Vec<dto::NotesModelInfo>> {
    run(state, |core| Ok(core.list_notes_models())).await
}

#[tauri::command]
pub async fn choose_model_file(
    state: State<'_, AppState>,
) -> CommandResult<Option<dto::ModelFileInfo>> {
    run(state, |core| core.choose_model_file()).await
}

#[tauri::command]
pub async fn get_model_file(
    state: State<'_, AppState>,
    path: String,
) -> CommandResult<Option<dto::ModelFileInfo>> {
    run(state, move |core| core.get_model_file(&path)).await
}

/// `{ models }`, as the contract's `testNotesServer` resolves.
#[derive(serde::Serialize)]
pub struct ServerModels {
    models: Vec<String>,
}

#[tauri::command]
pub async fn test_notes_server(
    state: State<'_, AppState>,
    base_url: String,
    api_key: Option<String>,
) -> CommandResult<ServerModels> {
    run(state, move |core| {
        let models = core.test_notes_server(&base_url, api_key.as_deref())?;
        Ok(ServerModels { models })
    })
    .await
}

#[tauri::command]
pub async fn set_notes_server_key(
    state: State<'_, AppState>,
    api_key: Option<String>,
) -> CommandResult<()> {
    run(state, move |core| {
        core.set_notes_server_key(api_key.as_deref())
    })
    .await
}

// ---- Updates (issue 046) ----

#[tauri::command]
pub async fn get_update_status(state: State<'_, AppState>) -> CommandResult<dto::UpdateStatus> {
    run(state, |core| Ok(core.update_status())).await
}

#[tauri::command]
pub async fn check_for_updates(state: State<'_, AppState>) -> CommandResult<dto::UpdateStatus> {
    run(state, |core| core.check_for_updates()).await
}

#[tauri::command]
pub async fn open_update_page(state: State<'_, AppState>, version: String) -> CommandResult<()> {
    run(state, move |core| core.open_update_page(&version)).await
}

// ---- Installing an update from inside the app (issue 047) ----

#[tauri::command]
pub async fn install_update(state: State<'_, AppState>, version: String) -> CommandResult<()> {
    run(state, move |core| core.install_update(&version)).await
}

#[tauri::command]
pub async fn restart_to_update(state: State<'_, AppState>) -> CommandResult<()> {
    run(state, |core| core.restart_to_update()).await
}
