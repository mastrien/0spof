use crate::dto::{
    CourseDto, EnqueueResultDto, MoodleConnectionDto, OutboxItemDto, ProofDto, SectionDto,
    SessionInfoDto, SyncSettingsDto, SyncSummaryDto, SystemStatusDto, UpcomingDeadlineDto,
};
use spof_core::api;
use spof_core::auth::MoodleSession;
use spof_core::storage::Database;
use spof_core::sync::server::ServerHandle;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub session: Arc<Mutex<Option<MoodleSession>>>,
    pub sync_server: Arc<Mutex<Option<ServerHandle>>>,
}

impl AppState {
    pub fn new(db: Database) -> Self {
        Self {
            db,
            session: Arc::new(Mutex::new(None)),
            sync_server: Arc::new(Mutex::new(None)),
        }
    }
}

pub fn handle_get_system_status(database: &Database) -> Result<SystemStatusDto, String> {
    api::system_status(database)
}

pub fn handle_get_upcoming_deadlines(
    database: &Database,
) -> Result<Vec<UpcomingDeadlineDto>, String> {
    api::upcoming_deadlines(database)
}

pub fn handle_get_courses(database: &Database) -> Result<Vec<CourseDto>, String> {
    api::courses(database)
}

pub fn handle_set_course_muted(
    database: &Database,
    course_id: i64,
    is_muted: bool,
) -> Result<(), String> {
    api::set_course_muted(database, course_id, is_muted)
}

pub fn handle_get_sync_settings(database: &Database) -> Result<SyncSettingsDto, String> {
    api::sync_settings(database)
}

pub fn handle_set_sync_settings(
    database: &Database,
    settings: &SyncSettingsDto,
) -> Result<(), String> {
    api::set_sync_settings(database, settings)
}

pub fn handle_get_course_details(
    database: &Database,
    course_id: i64,
) -> Result<Vec<SectionDto>, String> {
    api::course_details(database, course_id)
}

pub fn handle_get_last_sync_report(
    database: &Database,
) -> Result<Option<spof_core::api::dto::SyncReportDto>, String> {
    api::last_sync_report(database)
}

pub fn handle_get_storage_info(
    database: &Database,
) -> Result<spof_core::api::dto::StorageInfoDto, String> {
    api::storage_info(database)
}

pub fn handle_search(
    database: &Database,
    query: &str,
    limit: Option<usize>,
) -> Result<Vec<spof_core::api::dto::SearchHitDto>, String> {
    api::search(database, query, limit)
}

pub fn handle_file_info(path: &str) -> Result<spof_core::api::dto::FileInfoDto, String> {
    api::file_info(path)
}

pub fn handle_get_outbox_items(database: &Database) -> Result<Vec<OutboxItemDto>, String> {
    api::outbox_history(database)
}

pub async fn handle_enqueue_submission(
    database: &Database,
    assign_id: i64,
    file_path: &str,
    fetch_tsa: bool,
) -> Result<EnqueueResultDto, String> {
    api::enqueue_submission(database, assign_id, file_path, fetch_tsa).await
}

pub fn handle_get_submission_proof(
    database: &Database,
    outbox_id: i64,
) -> Result<ProofDto, String> {
    api::submission_proof(database, outbox_id)
}

pub fn handle_save_session(
    state: &AppState,
    base_url: String,
    session_cookie: String,
) -> Result<SessionInfoDto, String> {
    let trimmed_url = base_url.trim();
    let trimmed_cookie = session_cookie.trim();

    if trimmed_url.is_empty() || trimmed_cookie.is_empty() {
        return Err("URL base e Cookie de Sessão não podem ser vazios".to_string());
    }

    let moodle_session = MoodleSession::new(trimmed_url.to_string(), trimmed_cookie.to_string());
    let clean_base_url = moodle_session.base_url.clone();
    let mut session_guard = state.session.lock().unwrap();
    *session_guard = Some(moodle_session);

    Ok(SessionInfoDto {
        is_authenticated: true,
        base_url: Some(clean_base_url),
    })
}

pub fn handle_get_session_info(state: &AppState) -> SessionInfoDto {
    let session_guard = state.session.lock().unwrap();
    match session_guard.as_ref() {
        Some(session) => SessionInfoDto {
            is_authenticated: true,
            base_url: Some(session.base_url.clone()),
        },
        None => SessionInfoDto {
            is_authenticated: false,
            base_url: None,
        },
    }
}

pub async fn handle_sync_moodle(state: &AppState) -> Result<SyncSummaryDto, String> {
    let session = current_session(state).ok_or_else(|| {
        "Nenhuma sessão configurada. Configure a conexão nas Configurações.".to_string()
    })?;
    api::sync_moodle(&state.db, session, None).await
}

pub async fn handle_sync_moodle_full(state: &AppState) -> Result<SyncSummaryDto, String> {
    let session = current_session(state).ok_or_else(|| {
        "Nenhuma sessão configurada. Configure a conexão nas Configurações.".to_string()
    })?;
    api::sync_moodle_full(&state.db, session, None).await
}

pub async fn handle_check_moodle_connection(state: &AppState) -> MoodleConnectionDto {
    let session = current_session(state);
    api::check_moodle_connection(session).await
}

pub async fn handle_download_activity_media(
    state: &AppState,
    activity_id: i64,
    allow_video: bool,
) -> Result<String, String> {
    let session = current_session(state)
        .ok_or_else(|| "Sessão Moodle não configurada para download.".to_string())?;
    api::download_activity_media(&state.db, session, activity_id, allow_video, None).await
}

fn current_session(state: &AppState) -> Option<MoodleSession> {
    state.session.lock().unwrap().clone()
}

/// Destino já validado por [`validate_open_target`].
#[derive(Debug, PartialEq, Eq)]
pub enum OpenTarget {
    /// URL http(s) absoluta.
    Url(String),
    /// Arquivo local existente, canônico, dentro do cache do app.
    File(std::path::PathBuf),
}

/// Extensões de arquivos baixados que podem ser abertas pelo sistema (ALLOWLIST).
/// Tudo o que não está aqui (scripts, executáveis, HTML/SVG, formatos com macro,
/// atalhos, instaladores, extensão ausente...) é recusado.
pub const ALLOWED_EXTENSIONS: &[&str] = &[
    // documentos
    "pdf", "txt", "md", "csv", "rtf", "odt", "ods", "odp", "doc", "docx", "xls", "xlsx", "ppt",
    "pptx", // imagens raster
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "avif", // áudio/vídeo
    "mp3", "m4a", "wav", "ogg", "oga", "flac", "aac", "mp4", "m4v", "webm", "mov", "ogv", "mkv",
    // compactados
    "zip",
];

/// Decide se o NOME de arquivo (sem diretório) tem extensão segura para abrir.
///
/// Compara em caixa baixa a última extensão contra [`ALLOWED_EXTENSIONS`].
/// Recusa extensão ausente, nome terminado em espaço/ponto (o Windows os
/// descarta e executaria `a.exe.`), `:` (stream alternativo `a.pdf:stream`) e
/// caracteres de controle. Extensão dupla (`a.pdf.exe`) cai na última extensão.
pub fn is_safe_open_extension(file_name: &str) -> bool {
    safe_extension_in(file_name, ALLOWED_EXTENSIONS).is_some()
}

/// Extensão (em caixa baixa) de `file_name` se estiver em `allowed` e o nome
/// passar na higiene de [`is_safe_open_extension`]; senão `None`.
pub(crate) fn safe_extension_in(file_name: &str, allowed: &[&str]) -> Option<String> {
    if file_name.ends_with([' ', '.']) || file_name.contains(':') {
        return None;
    }
    if file_name.chars().any(|c| c.is_control()) {
        return None;
    }
    match file_name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => {
            let ext = ext.to_ascii_lowercase();
            allowed.contains(&ext.as_str()).then_some(ext)
        }
        _ => None,
    }
}

/// Valida e normaliza uma URL http(s) com o parser `url::Url`.
///
/// Devolve a forma NORMALIZADA (`Url::as_str`), que é o que vai para o sistema:
/// o parser percent-codifica `"`, `<`, `>` e espaço no caminho/consulta/fragmento
/// (e no userinfo) e converte `\` do caminho em `/`; `host` inválido (inclusive com `"`/`<`/`>`)
/// é recusado. Como o destino é entregue a um processo SEM shell (rundll32 /
/// open / xdg-open recebem o argumento diretamente; o Windows não usa mais
/// `cmd`), `| ^ \` e crases em URLs legítimas do Moodle não são perigosos e
/// por isso não são mais recusados. Continuam recusados: controles e
/// espaços crus (ambíguos: o parser os descartaria em silêncio), host vazio e
/// tamanho acima de 4096.
fn parse_http_url(target: &str) -> Option<String> {
    let lower = target.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    // Host não vazio (`https:///x` e `https://?q` são recusados).
    let host_ok = rest
        .chars()
        .next()
        .is_some_and(|c| !matches!(c, '/' | '\\' | '?' | '#' | ':' | '@'));
    if !host_ok
        || target.len() > 4096
        || target.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let url = url::Url::parse(target).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
        return None;
    }
    // O parser aceita `"` e crase no host (não são "forbidden host code points"):
    // exige host só com letras/dígitos e `-._:[]` (IDN já vem em punycode) e
    // garante que nada cru perigoso sobrou na forma normalizada.
    let host_clean = url.host_str().is_some_and(|h| {
        h.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._:[]".contains(c))
    });
    let out: String = url.into();
    if !host_clean || out.contains(['"', '<', '>']) || out.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    Some(out)
}

/// Remove o prefixo de caminho estendido do Windows que `canonicalize()` produz
/// (`\\?\C:\x` -> `C:\x`, `\\?\UNC\srv\share\x` -> `\\srv\share\x`), que
/// o `rundll32 url.dll,FileProtocolHandler` não entende. Função pura: qualquer
/// outra forma (inclusive `\\?\Volume{..}`, `\\.\`, caminhos POSIX) volta intacta.
pub fn strip_windows_verbatim_prefix(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        if !rest.is_empty() {
            return format!(r"\\{rest}");
        }
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' {
            return rest.to_string();
        }
    }
    path.to_string()
}

/// Aceita só URL http(s) ou arquivo local dentro de `cache_dir` (canônico, existente,
/// regular e com extensão da allowlist). Qualquer outra coisa (file://,
/// javascript:, data:, caminhos fora do cache, `..`, etc.) é recusada.
pub fn validate_open_target(
    target: &str,
    cache_dir: &std::path::Path,
) -> Result<OpenTarget, String> {
    let cwd = std::env::current_dir().unwrap_or_default();
    validate_open_target_in(target, cache_dir, &cwd)
}

/// Como [`validate_open_target`], com o diretório de trabalho explícito: caminhos
/// locais relativos (gravados por versões antigas com cache relativo) são
/// resolvidos contra `cwd` e continuam sujeitos à contenção no cache.
pub fn validate_open_target_in(
    target: &str,
    cache_dir: &std::path::Path,
    cwd: &std::path::Path,
) -> Result<OpenTarget, String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("Caminho ou URL vazio".to_string());
    }
    if let Some(url) = parse_http_url(trimmed) {
        return Ok(OpenTarget::Url(url));
    }
    let (path, canonical) = resolve_cache_file(trimmed, cache_dir, cwd)?;
    let name_ok = |p: &std::path::Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_safe_open_extension)
    };
    // O nome pedido (antes de seguir symlinks) e o canônico precisam ser seguros.
    if !name_ok(&path) || !name_ok(&canonical) {
        return Err("Tipo de arquivo não permitido para abertura".to_string());
    }
    Ok(OpenTarget::File(canonical))
}

/// Contenção compartilhada por abrir e visualizar: devolve `(caminho pedido
/// absolutizado, caminho canônico)` de um arquivo REGULAR dentro de `cache_dir`.
/// Recusa esquemas (inclusive http), relativos fora do cache, `..` e symlinks
/// que saem do cache. Não olha extensão: isso é da allowlist de cada uso.
pub(crate) fn resolve_cache_file(
    trimmed: &str,
    cache_dir: &std::path::Path,
    cwd: &std::path::Path,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    // Esquema desconhecido (javascript:, data:, file:, ftp:, ...) não é caminho local.
    let has_scheme = trimmed.split_once(':').is_some_and(|(s, _)| {
        s.len() > 1
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    if has_scheme {
        return Err("Só links http(s) e arquivos do cache do 0spof podem ser abertos".to_string());
    }
    let path = spof_core::paths::absolutize_against(std::path::PathBuf::from(trimmed), cwd);
    if !path.is_absolute() {
        return Err("Caminho local precisa ser absoluto".to_string());
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| "Arquivo não encontrado".to_string())?;
    let root = cache_dir
        .canonicalize()
        .map_err(|_| "Pasta de cache indisponível".to_string())?;
    if !canonical.starts_with(&root) {
        return Err("Arquivo fora da pasta de cache do 0spof".to_string());
    }
    if !canonical.is_file() {
        return Err("O destino não é um arquivo".to_string());
    }
    Ok((path, canonical))
}

pub fn handle_open_target(target: &str) -> Result<(), String> {
    let validated = validate_open_target(target, &spof_core::crawler::default_cache_dir())?;
    let arg = match &validated {
        OpenTarget::Url(u) => std::ffi::OsString::from(u),
        #[cfg(target_os = "windows")]
        OpenTarget::File(p) => {
            std::ffi::OsString::from(strip_windows_verbatim_prefix(&p.to_string_lossy()))
        }
        #[cfg(not(target_os = "windows"))]
        OpenTarget::File(p) => p.as_os_str().to_owned(),
    };
    #[cfg(target_os = "windows")]
    {
        // Sem cmd/start: nada é interpretado por shell (& | ^ em URLs de Moodle).
        std::process::Command::new("rundll32.exe")
            .arg("url.dll,FileProtocolHandler")
            .arg(&arg)
            .spawn()
            .map_err(|e| format!("Erro ao abrir destino: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&arg)
            .spawn()
            .map_err(|e| format!("Erro ao abrir destino: {}", e))?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&arg)
            .spawn()
            .map_err(|e| format!("Erro ao abrir destino: {}", e))?;
    }
    Ok(())
}

#[path = "commands_tests.rs"]
#[cfg(test)]
mod tests;
