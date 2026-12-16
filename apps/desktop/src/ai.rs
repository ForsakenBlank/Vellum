//! ai commands for the settings page: runtime status and the models list

use tauri::State;
use vellum_ai::AiService;
use vellum_ai::runtime::RuntimeStatus;
use vellum_ai::service::ModelsOverview;
use vellum_core::jobs::JobId;

use crate::ipc::{IpcError, IpcResult};
use crate::state::AppState;

async fn off_main<T: Send + 'static>(
    state: &State<'_, AppState>,
    work: impl FnOnce(AiService) -> IpcResult<T> + Send + 'static,
) -> IpcResult<T> {
    let ai = state.ai.clone();
    tauri::async_runtime::spawn_blocking(move || work(ai))
        .await
        .map_err(|err| IpcError::Invalid(format!("the ai task stopped: {err}")))?
}

#[tauri::command]
pub fn ai_status(state: State<'_, AppState>) -> RuntimeStatus {
    state.ai.status()
}

/// walks the models folder for sizes, so it runs off the main thread
#[tauri::command]
pub async fn ai_models(state: State<'_, AppState>) -> IpcResult<ModelsOverview> {
    off_main(&state, |ai| Ok(ai.overview())).await
}

#[tauri::command]
pub fn ai_download_model(state: State<'_, AppState>, id: String) -> IpcResult<JobId> {
    state
        .ai
        .download(&id)
        .map_err(|err| IpcError::Invalid(err.to_string()))
}

/// deletes a model folder and returns the bytes freed
#[tauri::command]
pub async fn ai_delete_model(state: State<'_, AppState>, name: String) -> IpcResult<u64> {
    off_main(&state, move |ai| {
        ai.delete(&name)
            .map_err(|err| IpcError::Invalid(err.to_string()))
    })
    .await
}
