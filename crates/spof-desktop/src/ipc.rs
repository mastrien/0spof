use crate::auth_window::handle_open_moodle_login_window;
use crate::commands::{
    handle_check_moodle_connection, handle_download_activity_media, handle_enqueue_submission,
    handle_get_course_details, handle_get_courses, handle_get_outbox_items,
    handle_get_session_info, handle_get_submission_proof, handle_get_sync_settings,
    handle_get_system_status, handle_get_upcoming_deadlines, handle_open_target,
    handle_save_session, handle_set_course_muted, handle_set_sync_settings, handle_sync_moodle,
    handle_sync_moodle_full, AppState,
};
use crate::data_commands::{
    handle_check_for_updates, handle_export_course_package, handle_export_data,
    handle_get_app_version, handle_get_course_export_preview, handle_import_data,
    handle_import_package_bytes, handle_logout, handle_wipe_all_data,
};
use crate::dto::{
    CourseDto, CourseExportPreviewDto, EnqueueResultDto, ImportSummaryDto, MoodleConnectionDto,
    OutboxItemDto, ProofDto, SectionDto, SessionInfoDto, SyncSettingsDto, SyncSummaryDto,
    SystemStatusDto, UpcomingDeadlineDto, UpdateInfoDto,
};
use crate::offline_view::{
    handle_get_open_capabilities, handle_read_offline_page, handle_read_offline_pdf,
    OfflinePageDto, OpenCapabilitiesDto,
};
use spof_core::CourseExportSelection;
use std::sync::Arc;

#[tauri::command]
pub fn get_system_status(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SystemStatusDto, String> {
    handle_get_system_status(&state.db)
}

#[tauri::command]
pub fn get_upcoming_deadlines(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<Vec<UpcomingDeadlineDto>, String> {
    handle_get_upcoming_deadlines(&state.db)
}

#[tauri::command]
pub fn get_courses(state: tauri::State<'_, Arc<AppState>>) -> Result<Vec<CourseDto>, String> {
    handle_get_courses(&state.db)
}

#[tauri::command]
pub fn set_course_muted(
    state: tauri::State<'_, Arc<AppState>>,
    course_id: i64,
    is_muted: bool,
) -> Result<(), String> {
    handle_set_course_muted(&state.db, course_id, is_muted)
}

#[tauri::command]
pub fn get_sync_settings(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SyncSettingsDto, String> {
    handle_get_sync_settings(&state.db)
}

#[tauri::command]
pub fn set_sync_settings(
    state: tauri::State<'_, Arc<AppState>>,
    settings: SyncSettingsDto,
) -> Result<(), String> {
    handle_set_sync_settings(&state.db, &settings)
}

#[tauri::command]
pub fn get_course_details(
    state: tauri::State<'_, Arc<AppState>>,
    course_id: i64,
) -> Result<Vec<SectionDto>, String> {
    handle_get_course_details(&state.db, course_id)
}

#[tauri::command]
pub fn get_outbox_items(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<Vec<OutboxItemDto>, String> {
    handle_get_outbox_items(&state.db)
}

#[tauri::command]
pub async fn enqueue_submission(
    state: tauri::State<'_, Arc<AppState>>,
    assign_id: i64,
    file_path: String,
    fetch_tsa: bool,
) -> Result<EnqueueResultDto, String> {
    handle_enqueue_submission(&state.db, assign_id, &file_path, fetch_tsa).await
}

#[tauri::command]
pub fn get_submission_proof(
    state: tauri::State<'_, Arc<AppState>>,
    outbox_id: i64,
) -> Result<ProofDto, String> {
    handle_get_submission_proof(&state.db, outbox_id)
}

#[tauri::command]
pub fn save_session(
    state: tauri::State<'_, Arc<AppState>>,
    base_url: String,
    session_cookie: String,
) -> Result<SessionInfoDto, String> {
    handle_save_session(&state, base_url, session_cookie)
}

#[tauri::command]
pub fn get_session_info(state: tauri::State<'_, Arc<AppState>>) -> SessionInfoDto {
    handle_get_session_info(&state)
}

#[tauri::command]
pub async fn sync_moodle(state: tauri::State<'_, Arc<AppState>>) -> Result<SyncSummaryDto, String> {
    handle_sync_moodle(&state).await
}

#[tauri::command]
pub async fn sync_moodle_full(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<SyncSummaryDto, String> {
    handle_sync_moodle_full(&state).await
}

#[tauri::command]
pub async fn check_moodle_connection(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<MoodleConnectionDto, String> {
    Ok(handle_check_moodle_connection(&state).await)
}

#[tauri::command]
pub async fn download_activity_media(
    state: tauri::State<'_, Arc<AppState>>,
    activity_id: i64,
    allow_video: bool,
) -> Result<String, String> {
    handle_download_activity_media(&state, activity_id, allow_video).await
}

#[tauri::command]
pub fn read_offline_page(path: String) -> Result<OfflinePageDto, String> {
    handle_read_offline_page(&path)
}

#[tauri::command]
pub fn read_offline_pdf(path: String) -> Result<tauri::ipc::Response, String> {
    let bytes = handle_read_offline_pdf(&path)?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub fn get_open_capabilities() -> OpenCapabilitiesDto {
    handle_get_open_capabilities()
}

#[tauri::command]
pub fn open_target(target: String) -> Result<(), String> {
    handle_open_target(&target)
}

#[tauri::command]
pub async fn open_moodle_login_window(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    base_url: Option<String>,
) -> Result<(), String> {
    let state_arc = (*state).clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = handle_open_moodle_login_window(app, state_arc, base_url) {
            eprintln!("Falha ao abrir janela de login Moodle: {}", e);
        }
    });
    Ok(())
}

#[tauri::command]
pub fn logout(state: tauri::State<'_, Arc<AppState>>) -> SessionInfoDto {
    handle_logout(&state)
}

#[tauri::command]
pub fn wipe_all_data(state: tauri::State<'_, Arc<AppState>>) -> Result<(), String> {
    handle_wipe_all_data(&state)
}

#[tauri::command]
pub fn export_data(state: tauri::State<'_, Arc<AppState>>) -> Result<String, String> {
    handle_export_data(&state)
}

#[tauri::command]
pub fn import_data(
    state: tauri::State<'_, Arc<AppState>>,
    json_content: String,
) -> Result<ImportSummaryDto, String> {
    handle_import_data(&state, json_content)
}

#[tauri::command]
pub fn get_course_export_preview(
    state: tauri::State<'_, Arc<AppState>>,
    course_id: i64,
) -> Result<CourseExportPreviewDto, String> {
    handle_get_course_export_preview(&state, course_id)
}

#[tauri::command]
pub fn export_course_package(
    state: tauri::State<'_, Arc<AppState>>,
    selection: CourseExportSelection,
) -> Result<tauri::ipc::Response, String> {
    let bytes = handle_export_course_package(&state, selection)?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub fn import_package(
    state: tauri::State<'_, Arc<AppState>>,
    request: tauri::ipc::Request<'_>,
) -> Result<ImportSummaryDto, String> {
    match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => handle_import_package_bytes(&state, bytes),
        tauri::ipc::InvokeBody::Json(_) => {
            Err("Formato de envio inválido: esperado conteúdo binário do arquivo.".to_string())
        }
    }
}

#[tauri::command]
pub fn get_last_sync_report(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<Option<crate::dto::SyncReportDto>, String> {
    crate::commands::handle_get_last_sync_report(&state.db)
}

#[tauri::command]
pub fn get_storage_info(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<crate::dto::StorageInfoDto, String> {
    crate::commands::handle_get_storage_info(&state.db)
}

#[tauri::command]
pub fn search_local(
    state: tauri::State<'_, Arc<AppState>>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<crate::dto::SearchHitDto>, String> {
    crate::commands::handle_search(&state.db, &query, limit)
}

#[tauri::command]
pub fn file_info(path: String) -> Result<crate::dto::FileInfoDto, String> {
    crate::commands::handle_file_info(&path)
}

#[tauri::command]
pub fn get_app_version() -> String {
    handle_get_app_version()
}

#[tauri::command]
pub async fn check_for_updates() -> Result<UpdateInfoDto, String> {
    handle_check_for_updates().await
}

#[tauri::command]
pub async fn install_update(app: tauri::AppHandle) -> Result<bool, String> {
    use tauri_plugin_updater::UpdaterExt;

    let updater = app
        .updater()
        .map_err(|e| format!("Updater indisponível: {e}"))?;

    let Some(update) = updater
        .check()
        .await
        .map_err(|e| format!("Falha ao buscar atualização: {e}"))?
    else {
        return Ok(false);
    };

    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("Falha ao baixar ou instalar atualização: {e}"))?;

    app.restart();
}

#[tauri::command]
pub fn get_sync_info(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<crate::sync_commands::SyncInfoDto, String> {
    crate::sync_commands::handle_get_sync_info(&state)
}

#[tauri::command]
pub fn start_sync_server(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<crate::sync_commands::SyncInfoDto, String> {
    crate::sync_commands::handle_start_sync_server(&state)
}

#[tauri::command]
pub fn stop_sync_server(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<crate::sync_commands::SyncInfoDto, String> {
    crate::sync_commands::handle_stop_sync_server(&state)
}

#[tauri::command]
pub fn rotate_sync_token(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<crate::sync_commands::SyncInfoDto, String> {
    crate::sync_commands::handle_rotate_sync_token(&state)
}

#[tauri::command]
pub fn get_patch_notes_state(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<spof_core::patch_notes::PatchNotesStateDto, String> {
    crate::data_commands::handle_get_patch_notes_state(&state)
}

#[tauri::command]
pub fn mark_patch_notes_seen(state: tauri::State<'_, Arc<AppState>>) {
    // Falhar ao gravar não pode quebrar o app: o painel fecha de qualquer jeito.
    if let Err(e) = crate::data_commands::handle_mark_patch_notes_seen(&state.db) {
        eprintln!("0spof: não foi possível marcar as novidades como vistas: {e}");
    }
}

#[tauri::command]
pub fn get_patch_notes_history() -> Vec<spof_core::patch_notes::PatchNote> {
    spof_core::patch_notes::history(env!("CARGO_PKG_VERSION"))
}
