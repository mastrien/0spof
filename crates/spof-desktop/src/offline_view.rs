//! Leitura de páginas/livros HTML e SVG do cache para o visualizador offline.
//!
//! O comando NÃO abre nada no sistema: só devolve texto (HTML, que o front
//! sanitiza) ou um data URI base64 (SVG, mostrado apenas em `<img>`). Reaproveita
//! a contenção de [`crate::commands::resolve_cache_file`] e tem allowlist PRÓPRIA
//! de extensões, independente da de abertura externa (que continua recusando
//! HTML/SVG).

use crate::commands::{resolve_cache_file, safe_extension_in, ALLOWED_EXTENSIONS};
use serde::Serialize;
use std::io::Read;
use std::path::Path;

/// Extensões que o visualizador interno sabe mostrar.
pub const VIEWABLE_EXTENSIONS: &[&str] = &["html", "htm", "svg"];
/// Tamanho máximo lido (bytes). Acima disso a leitura é recusada.
pub const MAX_VIEW_BYTES: u64 = 5 * 1024 * 1024;
/// Tamanho máximo de PDF lido para o leitor embutido (50 MB).
pub const MAX_PDF_BYTES: u64 = 50 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OfflinePageDto {
    /// `"html"` ou `"svg"`.
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// HTML bruto (a sanitizar no front) ou `data:image/svg+xml;base64,...`.
    pub content: String,
}

/// Fonte única das extensões para o front (comando `get_open_capabilities`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenCapabilitiesDto {
    pub open_extensions: Vec<String>,
    pub view_extensions: Vec<String>,
    pub max_view_bytes: u64,
}

pub fn handle_get_open_capabilities() -> OpenCapabilitiesDto {
    OpenCapabilitiesDto {
        open_extensions: ALLOWED_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
        view_extensions: VIEWABLE_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
        max_view_bytes: MAX_VIEW_BYTES,
    }
}

/// Espelho (em Rust) da decisão do front (`ui/offline-caps.js`): `"view"`,
/// `"open"` ou `"unsupported"`. Usada pelo teste de paridade com as fixtures.
pub fn classify_local_file(file_name: &str) -> &'static str {
    if safe_extension_in(file_name, VIEWABLE_EXTENSIONS).is_some() {
        "view"
    } else if safe_extension_in(file_name, ALLOWED_EXTENSIONS).is_some() {
        "open"
    } else {
        "unsupported"
    }
}

pub fn handle_read_offline_page(path: &str) -> Result<OfflinePageDto, String> {
    let cwd = std::env::current_dir().unwrap_or_default();
    read_offline_page_in(
        path,
        &spof_core::crawler::default_cache_dir(),
        &cwd,
        MAX_VIEW_BYTES,
    )
}

/// Núcleo testável: cache, cwd e limite explícitos.
pub fn read_offline_page_in(
    target: &str,
    cache_dir: &Path,
    cwd: &Path,
    max_bytes: u64,
) -> Result<OfflinePageDto, String> {
    let (ext, bytes) = read_bounded_cache_file(
        target,
        cache_dir,
        cwd,
        max_bytes,
        VIEWABLE_EXTENSIONS,
        "Tipo de arquivo não suportado pelo visualizador offline",
        "Arquivo grande demais para o visualizador",
    )?;
    if ext == "svg" {
        return Ok(OfflinePageDto {
            kind: "svg".to_string(),
            title: None,
            content: format!("data:image/svg+xml;base64,{}", base64_encode(&bytes)),
        });
    }
    let content = decode_html(&bytes);
    let title = extract_title(&content);
    Ok(OfflinePageDto {
        kind: "html".to_string(),
        title,
        content,
    })
}

pub fn handle_read_offline_pdf(path: &str) -> Result<Vec<u8>, String> {
    let cwd = std::env::current_dir().unwrap_or_default();
    read_offline_pdf_in(
        path,
        &spof_core::crawler::default_cache_dir(),
        &cwd,
        MAX_PDF_BYTES,
    )
}

/// Lê um PDF do cache do app validando extensão, limites e cabeçalho `%PDF-`.
pub fn read_offline_pdf_in(
    target: &str,
    cache_dir: &Path,
    cwd: &Path,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    let (_ext, bytes) = read_bounded_cache_file(
        target,
        cache_dir,
        cwd,
        max_bytes,
        &["pdf"],
        "Tipo de arquivo não suportado pelo leitor de PDF",
        "PDF grande demais para o leitor interno",
    )?;
    if !bytes.starts_with(b"%PDF-") {
        return Err("O arquivo não parece ser um PDF válido".to_string());
    }
    Ok(bytes)
}

fn read_bounded_cache_file(
    target: &str,
    cache_dir: &Path,
    cwd: &Path,
    max_bytes: u64,
    allowed_exts: &[&str],
    unsupported_err: &str,
    too_big_prefix: &str,
) -> Result<(String, Vec<u8>), String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("Caminho vazio".to_string());
    }
    let (path, canonical) = resolve_cache_file(trimmed, cache_dir, cwd)?;
    let ext_of = |p: &Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| safe_extension_in(n, allowed_exts))
    };
    let (requested, real) = (ext_of(&path), ext_of(&canonical));
    let ext = match (requested, real) {
        (Some(_), Some(r)) => r,
        _ => return Err(unsupported_err.to_string()),
    };
    let too_big = || {
        format!(
            "{too_big_prefix} ({} MB no máximo)",
            max_bytes / (1024 * 1024)
        )
    };
    let file = std::fs::File::open(&canonical).map_err(|_| "Arquivo não encontrado".to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len > max_bytes {
        return Err(too_big());
    }
    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Erro ao ler arquivo: {e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err(too_big());
    }
    Ok((ext, bytes))
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Decodifica HTML: BOM (UTF-8/UTF-16) e `<meta charset>` para latin1/windows-1252;
/// o resto é UTF-8 com substituição de bytes inválidos.
fn decode_html(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    for (bom, be) in [(&[0xFF, 0xFE], false), (&[0xFE, 0xFF], true)] {
        if let Some(rest) = bytes.strip_prefix(bom) {
            // `as_chunks` descarta o byte sobrando de um comprimento ímpar.
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| {
                    if be {
                        u16::from_be_bytes(*c)
                    } else {
                        u16::from_le_bytes(*c)
                    }
                })
                .collect();
            return String::from_utf16_lossy(&units);
        }
    }
    if declared_latin1(bytes) {
        return bytes.iter().map(|&b| cp1252(b)).collect();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Índice do `>` que fecha a tag iniciada antes de `from`, ignorando `>` entre aspas.
fn tag_end(s: &str, from: usize) -> Option<usize> {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate().skip(from) {
        match (quote, b) {
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), _) if q == b => quote = None,
            (None, b'>') => return Some(i),
            _ => {}
        }
    }
    None
}

/// Há `<meta ... charset=latin1/windows-1252/ascii ...>` nos primeiros 1024 bytes?
/// Só vale a declaração DENTRO de uma tag `<meta>` (`charset=` ou
/// `http-equiv`/`content`); o texto "charset=iso-8859-1" no corpo não conta.
fn declared_latin1(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    let mut pos = 0;
    while let Some(rel) = head[pos..].find("<meta") {
        let start = pos + rel + 5;
        let end = tag_end(&head, start).unwrap_or(head.len());
        let tag = &head[start..end];
        pos = end;
        if !tag.starts_with(|c: char| c.is_ascii_whitespace() || c == '/') {
            continue; // `<metadata>` etc.
        }
        if let Some(i) = tag.find("charset") {
            let value: String = tag[i + 7..]
                .trim_start()
                .strip_prefix('=')
                .unwrap_or("")
                .trim_start_matches([' ', '"', '\''])
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            return matches!(
                value.as_str(),
                "iso-8859-1" | "iso8859-1" | "latin1" | "windows-1252" | "cp1252" | "us-ascii"
            );
        }
    }
    false
}

fn cp1252(b: u8) -> char {
    const HI: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž',
        '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => HI[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// Conteúdo do primeiro `<title>` (texto, entidades básicas decodificadas, até 200 chars).
fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    let open = loop {
        let o = from + lower[from..].find("<title")?;
        if lower[o + 6..].starts_with(|c: char| c == '>' || c == '/' || c.is_ascii_whitespace()) {
            break o;
        }
        from = o + 6;
    };
    // `>` dentro de aspas num atributo (`<title x='>'>`) não fecha a tag.
    let start = tag_end(&lower, open)? + 1;
    let end = start + lower[start..].find("</title")?;
    // `to_ascii_lowercase` preserva os índices de byte.
    let raw = html.get(start..end)?;
    let text = raw
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    let text: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
#[path = "offline_view_tests.rs"]
mod tests;
