use crate::auth::MoodleSession;
use crate::crawler::folder_parser::is_ignored_folder_url;
use crate::crawler::resource::extract_url_extension;
use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, COOKIE};
use scraper::{Html, Selector};
use std::collections::{HashMap, HashSet};

pub const MAX_INLINE_IMAGE_BYTES: usize = 1_500_000;
pub const MAX_TOTAL_INLINE_BYTES: usize = 4_500_000;
pub const MAX_INLINE_IMAGES_PER_HTML: usize = 20;

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Codifica bytes em Base64 padrão (RFC 4648 com padding `=`).
pub fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;

        out.push(B64_TABLE[b0 >> 2] as char);
        out.push(B64_TABLE[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[b2 & 0x3f] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Retorna o MIME raster seguro aceito por `sanitize.js` (`data:image/(png|jpeg|gif|webp|bmp|avif);base64,...`),
/// rejeitando `image/svg+xml`, HTML ou tipos desconhecidos.
pub fn safe_raster_image_mime(content_type: &str, url: &str) -> Option<&'static str> {
    let lower = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    match lower.as_str() {
        "image/png" => Some("image/png"),
        "image/jpeg" | "image/jpg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        "image/bmp" | "image/x-ms-bmp" => Some("image/bmp"),
        "image/avif" => Some("image/avif"),
        "" | "application/octet-stream" | "application/forcedownload" => {
            match extract_url_extension(url).as_deref() {
                Some("png") => Some("image/png"),
                Some("jpg" | "jpeg") => Some("image/jpeg"),
                Some("gif") => Some("image/gif"),
                Some("webp") => Some("image/webp"),
                Some("bmp") => Some("image/bmp"),
                Some("avif") => Some("image/avif"),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Coleta URLs únicas de `<img src="...pluginfile.php...">` ignorando ícones padrão do Moodle e SVGs.
pub fn extract_pluginfile_image_urls(html: &str) -> Vec<String> {
    let frag = Html::parse_fragment(html);
    let sel = Selector::parse("img[src]").unwrap();

    let mut urls = Vec::new();
    let mut seen = HashSet::new();

    for img in frag.select(&sel) {
        let Some(raw) = img.value().attr("src") else {
            continue;
        };
        let src = raw.trim();
        let lower = src.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://")) {
            continue;
        }
        if !lower.contains("pluginfile.php")
            || is_ignored_folder_url(src)
            || extract_url_extension(src).as_deref() == Some("svg")
        {
            continue;
        }
        if seen.insert(src.to_string()) {
            urls.push(src.to_string());
        }
    }

    urls
}

fn rewrite_img_tag_src(tag: &str, replacements: &HashMap<String, String>) -> String {
    let lower = tag.to_ascii_lowercase();
    let mut cursor = 0usize;

    while let Some(rel) = lower[cursor..].find("src") {
        let src_start = cursor + rel;
        // Garante fronteira antes de `src` (evita casar `data-src=`)
        if src_start > 0 {
            let prev = lower.as_bytes()[src_start - 1];
            if !prev.is_ascii_whitespace() {
                cursor = src_start + 3;
                continue;
            }
        }
        let mut after_src = src_start + 3;
        while after_src < tag.len() && tag.as_bytes()[after_src].is_ascii_whitespace() {
            after_src += 1;
        }
        if tag.as_bytes().get(after_src) != Some(&b'=') {
            cursor = src_start + 3;
            continue;
        }
        after_src += 1;
        while after_src < tag.len() && tag.as_bytes()[after_src].is_ascii_whitespace() {
            after_src += 1;
        }
        let Some(&quote) = tag.as_bytes().get(after_src) else {
            break;
        };
        if quote != b'"' && quote != b'\'' {
            cursor = after_src;
            continue;
        }
        let val_start = after_src + 1;
        let Some(rel_end) = tag[val_start..].find(quote as char) else {
            break;
        };
        let val_end = val_start + rel_end;
        let attr_val = &tag[val_start..val_end];
        let unescaped = attr_val.trim().replace("&amp;", "&");
        if let Some(data_uri) = replacements
            .get(attr_val.trim())
            .or_else(|| replacements.get(&unescaped))
        {
            let mut out = String::with_capacity(tag.len() + data_uri.len());
            out.push_str(&tag[..val_start]);
            out.push_str(data_uri);
            out.push_str(&tag[val_end..]);
            return out;
        }
        cursor = val_end + 1;
    }

    tag.to_string()
}

/// Substitui apenas atributos `src="..."`/`src='...'` dentro de tags `<img>`,
/// mantendo `<a href="...">` e outros elementos intactos.
pub fn replace_image_srcs_with_data_uris(
    html: &str,
    replacements: &HashMap<String, String>,
) -> String {
    if replacements.is_empty() {
        return html.to_string();
    }

    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0usize;

    while let Some(rel) = lower[cursor..].find("<img") {
        let tag_start = cursor + rel;
        let after_name = tag_start + 4;
        let boundary_ok = lower
            .as_bytes()
            .get(after_name)
            .is_some_and(|b| b.is_ascii_whitespace() || *b == b'/' || *b == b'>');
        if !boundary_ok {
            out.push_str(&html[cursor..after_name]);
            cursor = after_name;
            continue;
        }

        let Some(rel_gt) = html[tag_start..].find('>') else {
            break;
        };
        let tag_end = tag_start + rel_gt + 1;
        out.push_str(&html[cursor..tag_start]);
        out.push_str(&rewrite_img_tag_src(
            &html[tag_start..tag_end],
            replacements,
        ));
        cursor = tag_end;
    }

    out.push_str(&html[cursor..]);
    out
}

/// Baixa imagens raster referenciadas por `pluginfile.php` e embute como `data:image/...;base64,...`.
pub async fn inline_pluginfile_images(
    http: &reqwest::Client,
    session: &MoodleSession,
    html: &str,
) -> String {
    let urls = extract_pluginfile_image_urls(html);
    if urls.is_empty() {
        return html.to_string();
    }

    let mut replacements = HashMap::new();
    let mut total_bytes = 0usize;

    for url in urls.into_iter().take(MAX_INLINE_IMAGES_PER_HTML) {
        if total_bytes >= MAX_TOTAL_INLINE_BYTES {
            break;
        }
        let Ok(resp) = http
            .get(&url)
            .header(COOKIE, session.cookie_header())
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let final_url = resp.url().as_str().to_string();
        if final_url.contains("/login/") || final_url.contains("login.php") {
            continue;
        }
        if let Some(len) = resp
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<usize>().ok())
        {
            if len == 0
                || len > MAX_INLINE_IMAGE_BYTES
                || total_bytes + len > MAX_TOTAL_INLINE_BYTES
            {
                continue;
            }
        }
        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let Some(mime) = safe_raster_image_mime(content_type, &url)
            .or_else(|| safe_raster_image_mime(content_type, &final_url))
        else {
            continue;
        };
        let Ok(bytes) = resp.bytes().await else {
            continue;
        };
        if bytes.is_empty()
            || bytes.len() > MAX_INLINE_IMAGE_BYTES
            || total_bytes + bytes.len() > MAX_TOTAL_INLINE_BYTES
        {
            continue;
        }

        total_bytes += bytes.len();
        replacements.insert(url, format!("data:{mime};base64,{}", encode_base64(&bytes)));
    }

    replace_image_srcs_with_data_uris(html, &replacements)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_base64_matches_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn safe_raster_image_mime_allows_raster_and_rejects_svg_or_html() {
        assert_eq!(
            safe_raster_image_mime("image/png; charset=binary", "https://moodle/a"),
            Some("image/png")
        );
        assert_eq!(
            safe_raster_image_mime("application/octet-stream", "https://moodle/foto.webp?x=1"),
            Some("image/webp")
        );
        assert_eq!(
            safe_raster_image_mime("image/svg+xml", "https://moodle/fig.svg"),
            None
        );
        assert_eq!(
            safe_raster_image_mime("text/html", "https://moodle/login"),
            None
        );
        assert_eq!(
            safe_raster_image_mime("application/octet-stream", "https://moodle/fig.svg"),
            None
        );
    }

    #[test]
    fn extract_pluginfile_image_urls_filters_icons_svgs_and_data_uris() {
        let html = r#"
            <div>
                <img src="https://moodle/theme/image.php/boost/core/1/f/pdf" alt="ícone">
                <img src="https://moodle/pix/i/tick.png" alt="ok">
                <img src="https://moodle/pluginfile.php/1/user/icon/boost/f1" alt="avatar">
                <img src="https://moodle/pluginfile.php/1/mod_page/content/0/vetorial.svg" alt="svg">
                <img src="data:image/png;base64,AAAA" alt="inline">
                <img src="https://moodle/pluginfile.php/1/mod_page/content/0/diagrama.png?forcedownload=1" alt="ok">
                <img src="https://moodle/pluginfile.php/1/mod_page/content/0/diagrama.png?forcedownload=1" alt="dup">
            </div>
        "#;
        let urls = extract_pluginfile_image_urls(html);
        assert_eq!(
            urls,
            vec!["https://moodle/pluginfile.php/1/mod_page/content/0/diagrama.png?forcedownload=1"]
        );
    }

    #[test]
    fn replace_image_srcs_with_data_uris_preserves_links_and_handles_amp_escaping() {
        let url_q = "https://moodle/pluginfile.php/1/mod_label/intro/foto.png?a=1&b=2";
        let html = concat!(
            r#"<p><a href="https://moodle/pluginfile.php/1/mod_label/intro/foto.png?a=1&amp;b=2">Baixar foto</a></p>"#,
            r#"<img data-src="ignored" src="https://moodle/pluginfile.php/1/mod_label/intro/foto.png?a=1&amp;b=2" alt="foto">"#,
            r#"<img SRC='https://moodle/pluginfile.php/1/mod_label/intro/foto.png?a=1&b=2'>"#,
        );
        let mut map = HashMap::new();
        map.insert(url_q.to_string(), "data:image/png;base64,AAAA".to_string());

        let out = replace_image_srcs_with_data_uris(html, &map);
        assert!(
            out.contains(r#"<a href="https://moodle/pluginfile.php/1/mod_label/intro/foto.png?a=1&amp;b=2">Baixar foto</a>"#),
            "links <a href> nunca podem ser alterados"
        );
        assert!(out.contains(r#"data-src="ignored" src="data:image/png;base64,AAAA""#));
        assert!(out.contains(r#"<img SRC='data:image/png;base64,AAAA'>"#));
    }
}
