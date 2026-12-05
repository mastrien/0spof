use crate::auth::MoodleSession;
use crate::error::{Result, SpofError};
use reqwest::header::{CONTENT_DISPOSITION, CONTENT_TYPE, COOKIE};
use scraper::{Html, Selector};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaClassification {
    AutoDownload { mime: String, extension: String },
    ExplicitVideo { mime: String, extension: String },
    Other { mime: String, extension: String },
}

pub fn classify_content_type(content_type_header: &str, url: &str) -> MediaClassification {
    classify_download(content_type_header, url, None)
}

/// Extrai a extensão ASCII em minúsculas do último segmento da URL (ignorando `?query` e `#hash`).
pub fn extract_url_extension(url: &str) -> Option<String> {
    let base = url.split(['?', '#']).next().unwrap_or(url).trim();
    let seg = base.rsplit('/').next().unwrap_or("");
    extract_filename_extension(seg)
}

fn extract_filename_extension(filename: &str) -> Option<String> {
    let clean = filename.trim();
    let (stem, ext) = clean.rsplit_once('.')?;
    if stem.is_empty()
        || ext.is_empty()
        || ext.len() > 10
        || !ext.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

pub(crate) fn decode_percent_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn sanitize_cd_basename(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim();
    let base = trimmed
        .rsplit(['/', '\\'])
        .next()
        .map(str::trim)
        .unwrap_or("");
    if base.is_empty() || base == "." || base == ".." {
        return None;
    }
    Some(base.to_string())
}

/// Extrai o nome do arquivo do cabeçalho `Content-Disposition` (suporta `filename*` RFC 5987 e `filename`).
pub fn extract_content_disposition_filename(header: &str) -> Option<String> {
    let mut fallback: Option<String> = None;
    for part in header.split(';') {
        let trimmed = part.trim();
        let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = raw_val.trim().trim_matches('"').trim();
        if key == "filename*" {
            let encoded = val.split_once("''").map(|(_, rest)| rest).unwrap_or(val);
            let decoded = decode_percent_utf8(encoded);
            if let Some(name) = sanitize_cd_basename(&decoded) {
                return Some(name);
            }
        } else if key == "filename" && fallback.is_none() {
            fallback = sanitize_cd_basename(val);
        }
    }
    fallback
}

fn is_generic_mime(lower_mime: &str) -> bool {
    lower_mime.is_empty()
        || matches!(
            lower_mime,
            "application/octet-stream"
                | "application/forcedownload"
                | "application/x-forcedownload"
                | "binary/octet-stream"
                | "application/download"
        )
}

fn video_spec(ext: &str) -> Option<(&'static str, &'static str)> {
    match ext {
        "mp4" => Some(("mp4", "video/mp4")),
        "m4v" => Some(("m4v", "video/mp4")),
        "webm" => Some(("webm", "video/webm")),
        "mov" => Some(("mov", "video/quicktime")),
        "ogv" => Some(("ogv", "video/ogg")),
        "mkv" => Some(("mkv", "video/x-matroska")),
        _ => None,
    }
}

fn image_spec_by_ext(ext: &str) -> Option<(&'static str, &'static str)> {
    match ext {
        "png" => Some(("png", "image/png")),
        "jpg" | "jpeg" => Some(("jpg", "image/jpeg")),
        "gif" => Some(("gif", "image/gif")),
        "webp" => Some(("webp", "image/webp")),
        "svg" => Some(("svg", "image/svg+xml")),
        "bmp" => Some(("bmp", "image/bmp")),
        "tif" | "tiff" => Some(("tif", "image/tiff")),
        "avif" => Some(("avif", "image/avif")),
        _ => None,
    }
}

fn office_spec_by_ext(ext: &str) -> Option<(&'static str, &'static str)> {
    match ext {
        "doc" => Some(("doc", "application/msword")),
        "docx" => Some((
            "docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        )),
        "xls" => Some(("xls", "application/vnd.ms-excel")),
        "xlsx" => Some((
            "xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )),
        "ppt" => Some(("ppt", "application/vnd.ms-powerpoint")),
        "pptx" => Some((
            "pptx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        )),
        "odt" => Some(("odt", "application/vnd.oasis.opendocument.text")),
        "ods" => Some(("ods", "application/vnd.oasis.opendocument.spreadsheet")),
        "odp" => Some(("odp", "application/vnd.oasis.opendocument.presentation")),
        "rtf" => Some(("rtf", "application/rtf")),
        _ => None,
    }
}

fn office_spec_by_mime(lower_mime: &str) -> Option<(&'static str, &'static str)> {
    match lower_mime {
        "application/msword" => office_spec_by_ext("doc"),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            office_spec_by_ext("docx")
        }
        "application/vnd.ms-excel" => office_spec_by_ext("xls"),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => {
            office_spec_by_ext("xlsx")
        }
        "application/vnd.ms-powerpoint" => office_spec_by_ext("ppt"),
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => {
            office_spec_by_ext("pptx")
        }
        "application/vnd.oasis.opendocument.text" => office_spec_by_ext("odt"),
        "application/vnd.oasis.opendocument.spreadsheet" => office_spec_by_ext("ods"),
        "application/vnd.oasis.opendocument.presentation" => office_spec_by_ext("odp"),
        "application/rtf" | "text/rtf" => office_spec_by_ext("rtf"),
        _ => None,
    }
}

fn text_spec_by_ext(ext: &str) -> Option<(&'static str, &'static str)> {
    match ext {
        "txt" => Some(("txt", "text/plain")),
        "md" => Some(("md", "text/markdown")),
        "csv" => Some(("csv", "text/csv")),
        _ => None,
    }
}

fn audio_spec_by_ext(ext: &str) -> Option<(&'static str, &'static str)> {
    match ext {
        "mp3" => Some(("mp3", "audio/mpeg")),
        "m4a" => Some(("m4a", "audio/mp4")),
        "wav" => Some(("wav", "audio/wav")),
        "ogg" => Some(("ogg", "audio/ogg")),
        "oga" => Some(("oga", "audio/ogg")),
        "flac" => Some(("flac", "audio/flac")),
        "aac" => Some(("aac", "audio/aac")),
        _ => None,
    }
}

fn audio_spec_by_mime(lower_mime: &str) -> Option<(&'static str, &'static str)> {
    match lower_mime {
        "audio/mpeg" | "audio/mp3" => Some(("mp3", "audio/mpeg")),
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => Some(("m4a", "audio/mp4")),
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => Some(("wav", "audio/wav")),
        "audio/ogg" => Some(("ogg", "audio/ogg")),
        "audio/oga" => Some(("oga", "audio/ogg")),
        "audio/flac" | "audio/x-flac" => Some(("flac", "audio/flac")),
        "audio/aac" => Some(("aac", "audio/aac")),
        _ => None,
    }
}

fn is_zip_mime(lower_mime: &str) -> bool {
    matches!(
        lower_mime,
        "application/zip" | "application/x-zip-compressed" | "application/x-zip"
    )
}

/// Classifica o tipo de mídia considerando `Content-Type`, URL e `Content-Disposition`,
/// preservando a extensão real para documentos Office, texto, compactados e áudio.
pub fn classify_download(
    content_type_header: &str,
    url: &str,
    content_disposition: Option<&str>,
) -> MediaClassification {
    let lower_mime = content_type_header
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let cd_ext = content_disposition
        .and_then(extract_content_disposition_filename)
        .and_then(|name| extract_filename_extension(&name));
    let url_ext = extract_url_extension(url);
    let hint_ext = cd_ext.as_deref().or(url_ext.as_deref());

    if lower_mime == "application/pdf" || (is_generic_mime(&lower_mime) && hint_ext == Some("pdf"))
    {
        return MediaClassification::AutoDownload {
            mime: "application/pdf".to_string(),
            extension: "pdf".to_string(),
        };
    }

    if lower_mime.starts_with("image/") {
        let ext = match lower_mime.as_str() {
            "image/png" => "png",
            "image/jpeg" | "image/jpg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/svg+xml" => "svg",
            "image/bmp" => "bmp",
            "image/tiff" => "tif",
            "image/avif" => "avif",
            _ => "img",
        };
        return MediaClassification::AutoDownload {
            mime: lower_mime,
            extension: ext.to_string(),
        };
    }

    if lower_mime == "text/html" || lower_mime == "application/xhtml+xml" {
        return MediaClassification::AutoDownload {
            mime: "text/html".to_string(),
            extension: "html".to_string(),
        };
    }

    if lower_mime.starts_with("video/")
        || (is_generic_mime(&lower_mime) && hint_ext.and_then(video_spec).is_some())
    {
        let ext_from_mime = match lower_mime.as_str() {
            "video/webm" => "webm",
            "video/x-matroska" => "mkv",
            "video/quicktime" => "mov",
            "video/ogg" => "ogv",
            _ => "mp4",
        };
        let (ext, mime_fallback) = hint_ext
            .and_then(video_spec)
            .unwrap_or((ext_from_mime, "video/mp4"));
        let mime = if lower_mime.starts_with("video/") {
            lower_mime
        } else {
            mime_fallback.to_string()
        };
        return MediaClassification::ExplicitVideo {
            mime,
            extension: ext.to_string(),
        };
    }

    // Servidores Moodle frequentemente entregam .docx/.xlsx/.pptx/.odt com Content-Type application/zip
    if is_zip_mime(&lower_mime) {
        if let Some((ext, mime)) = hint_ext.and_then(office_spec_by_ext) {
            if matches!(ext, "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp") {
                return MediaClassification::AutoDownload {
                    mime: mime.to_string(),
                    extension: ext.to_string(),
                };
            }
        }
        return MediaClassification::AutoDownload {
            mime: "application/zip".to_string(),
            extension: "zip".to_string(),
        };
    }

    if let Some((ext, mime)) = office_spec_by_mime(&lower_mime) {
        return MediaClassification::AutoDownload {
            mime: mime.to_string(),
            extension: ext.to_string(),
        };
    }

    if lower_mime == "text/plain" {
        let (ext, mime) = hint_ext
            .and_then(|e| {
                matches!(e, "md" | "csv")
                    .then(|| text_spec_by_ext(e))
                    .flatten()
            })
            .unwrap_or(("txt", "text/plain"));
        return MediaClassification::AutoDownload {
            mime: mime.to_string(),
            extension: ext.to_string(),
        };
    }
    if matches!(lower_mime.as_str(), "text/markdown" | "text/x-markdown") {
        return MediaClassification::AutoDownload {
            mime: "text/markdown".to_string(),
            extension: "md".to_string(),
        };
    }
    if matches!(lower_mime.as_str(), "text/csv" | "application/csv") {
        return MediaClassification::AutoDownload {
            mime: "text/csv".to_string(),
            extension: "csv".to_string(),
        };
    }

    if let Some((ext, mime)) = audio_spec_by_mime(&lower_mime) {
        return MediaClassification::AutoDownload {
            mime: mime.to_string(),
            extension: ext.to_string(),
        };
    }
    if lower_mime.starts_with("audio/") {
        if let Some((ext, _)) = hint_ext.and_then(audio_spec_by_ext) {
            return MediaClassification::AutoDownload {
                mime: lower_mime,
                extension: ext.to_string(),
            };
        }
    }

    if is_generic_mime(&lower_mime) {
        if let Some((ext, mime)) = hint_ext.and_then(|e| {
            office_spec_by_ext(e)
                .or_else(|| text_spec_by_ext(e))
                .or_else(|| audio_spec_by_ext(e))
                .or_else(|| image_spec_by_ext(e))
                .or_else(|| (e == "zip").then_some(("zip", "application/zip")))
        }) {
            return MediaClassification::AutoDownload {
                mime: mime.to_string(),
                extension: ext.to_string(),
            };
        }
    }

    MediaClassification::Other {
        mime: if lower_mime.is_empty() {
            "application/octet-stream".to_string()
        } else {
            lower_mime
        },
        extension: "bin".to_string(),
    }
}

pub fn extract_pluginfile_url(html: &str) -> Option<(String, bool)> {
    let document = Html::parse_document(html);

    if let Ok(video_sel) = Selector::parse("video source[src], video[src]") {
        if let Some(el) = document.select(&video_sel).next() {
            if let Some(src) = el.value().attr("src") {
                return Some((src.to_string(), true));
            }
        }
    }

    if let Ok(link_sel) = Selector::parse(
        ".resourceworkaround a[href], .resourcecontent a[href], a[href*='pluginfile.php'], object[data*='pluginfile.php']",
    ) {
        if let Some(el) = document.select(&link_sel).next() {
            if let Some(href) = el.value().attr("href").or_else(|| el.value().attr("data")) {
                let is_video = extract_url_extension(href)
                    .as_deref()
                    .and_then(video_spec)
                    .is_some();
                return Some((href.to_string(), is_video));
            }
        }
    }

    None
}

pub fn extract_workaround_url(html: &str) -> Option<String> {
    let document = Html::parse_document(html);
    if let Ok(sel) = Selector::parse(
        ".urlworkaround a[href], .resourcecontent a[href], div[role='main'] a[href^='http']",
    ) {
        for el in document.select(&sel) {
            if let Some(href) = el.value().attr("href") {
                if !href.contains("/mod/url/view.php") {
                    return Some(href.to_string());
                }
            }
        }
    }
    None
}

pub fn sanitize_filename(title: &str, activity_id: i64, extension: &str) -> String {
    let trimmed_title = title.trim();
    let suffix = format!(".{extension}");
    let stem = if !extension.is_empty()
        && trimmed_title.len() >= suffix.len()
        && trimmed_title[trimmed_title.len() - suffix.len()..].eq_ignore_ascii_case(&suffix)
    {
        &trimmed_title[..trimmed_title.len() - suffix.len()]
    } else {
        trimmed_title
    };

    let safe_chars: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(50)
        .collect();
    let trimmed = safe_chars.trim_matches('_');
    let base = if trimmed.is_empty() {
        format!("resource_{}", activity_id)
    } else {
        format!("{}_{}", activity_id, trimmed)
    };
    format!("{}.{}", base, extension)
}

pub async fn resolve_external_url(
    http: &reqwest::Client,
    session: &MoodleSession,
    activity_url: &str,
) -> Result<Option<String>> {
    let resp = http
        .get(activity_url)
        .header(COOKIE, session.cookie_header())
        .send()
        .await
        .map_err(|e| SpofError::Network(format!("Erro ao resolver link externo: {}", e)))?;

    let final_url = resp.url().as_str().to_string();
    if final_url.contains("/login/") || final_url.contains("login.php") {
        return Ok(None);
    }

    if !final_url.contains("/mod/url/view.php") {
        return Ok(Some(final_url));
    }

    if let Ok(body) = resp.text().await {
        if let Some(url) = extract_workaround_url(&body) {
            return Ok(Some(url));
        }
    }

    Ok(None)
}

/// Resposta fora da faixa 2xx vira erro: o corpo é uma página de erro do Moodle/servidor e não
/// pode ser gravado como arquivo nem lido como conteúdo. Vem depois da checagem de login, que
/// trata o redirecionamento para `/login/` como sessão expirada.
pub(crate) fn ensure_http_success(status: reqwest::StatusCode, context: &str) -> Result<()> {
    if status.is_success() {
        return Ok(());
    }
    Err(SpofError::Network(format!(
        "HTTP {} {context}",
        status.as_u16()
    )))
}

pub async fn download_activity_resource(
    http: &reqwest::Client,
    session: &MoodleSession,
    activity_id: i64,
    activity_title: &str,
    activity_url: &str,
    cache_dir: &Path,
    allow_video: bool,
) -> Result<Option<(PathBuf, String)>> {
    let mut target_url = activity_url.to_string();
    if target_url.contains("/mod/resource/view.php") && !target_url.contains("redirect=1") {
        let sep = if target_url.contains('?') { "&" } else { "?" };
        target_url = format!("{}{}redirect=1", target_url, sep);
    }

    let resp = http
        .get(&target_url)
        .header(COOKIE, session.cookie_header())
        .send()
        .await
        .map_err(|e| SpofError::Network(format!("Erro ao baixar recurso: {}", e)))?;

    let content_type = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();
    let content_disposition = resp
        .headers()
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let final_url = resp.url().as_str().to_string();

    if final_url.contains("/login/") || final_url.contains("login.php") {
        return Err(SpofError::Authentication(
            "Sessão expirada ao acessar recurso".to_string(),
        ));
    }
    ensure_http_success(resp.status(), "ao baixar recurso")?;

    let classification =
        classify_download(&content_type, &final_url, content_disposition.as_deref());

    match classification {
        MediaClassification::ExplicitVideo { mime, extension } => {
            if !allow_video {
                return Ok(Some((PathBuf::new(), mime)));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| SpofError::Network(e.to_string()))?;
            std::fs::create_dir_all(cache_dir)?;
            let file_path =
                cache_dir.join(sanitize_filename(activity_title, activity_id, &extension));
            std::fs::write(&file_path, &bytes)?;
            Ok(Some((file_path, mime)))
        }
        MediaClassification::AutoDownload { mime, extension } => {
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| SpofError::Network(e.to_string()))?;

            if mime == "text/html" {
                let html_text = String::from_utf8_lossy(&bytes);
                if let Some((inner_url, is_video)) = extract_pluginfile_url(&html_text) {
                    if is_video && !allow_video {
                        return Ok(Some((PathBuf::new(), "video/mp4".to_string())));
                    }
                    if inner_url != final_url && inner_url != target_url {
                        return Box::pin(download_activity_resource(
                            http,
                            session,
                            activity_id,
                            activity_title,
                            &inner_url,
                            cache_dir,
                            allow_video,
                        ))
                        .await;
                    }
                }
            }

            std::fs::create_dir_all(cache_dir)?;
            let file_path =
                cache_dir.join(sanitize_filename(activity_title, activity_id, &extension));
            std::fs::write(&file_path, &bytes)?;
            Ok(Some((file_path, mime)))
        }
        MediaClassification::Other { mime, extension } => {
            if allow_video {
                let bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| SpofError::Network(e.to_string()))?;
                std::fs::create_dir_all(cache_dir)?;
                let file_path =
                    cache_dir.join(sanitize_filename(activity_title, activity_id, &extension));
                std::fs::write(&file_path, &bytes)?;
                Ok(Some((file_path, mime)))
            } else {
                Ok(None)
            }
        }
    }
}

#[path = "resource_tests.rs"]
#[cfg(test)]
mod tests;
