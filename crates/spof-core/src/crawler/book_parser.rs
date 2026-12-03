use crate::crawler::assignment_parser::{clean_html, escape_html, AttachmentLink};
use crate::crawler::folder_parser::collect_pluginfile_links;
use reqwest::Url;
use scraper::{Html, Selector};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookChapter {
    pub title: String,
    pub content_html: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageContent {
    pub title: String,
    pub html_document: String,
    pub attachments: Vec<AttachmentLink>,
}

/// Constrói a URL de impressão do livro (`/mod/book/tool/print/index.php?id=<N>`)
/// a partir de uma URL `/mod/book/view.php?id=<N>...`.
pub fn build_print_book_url(book_url: &str) -> Option<String> {
    let mut parsed = Url::parse(book_url).ok()?;
    let path = parsed.path().to_string();
    let prefix = path.strip_suffix("/mod/book/view.php")?;
    let id = parsed
        .query_pairs()
        .find(|(k, _)| k == "id")
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty())?;
    parsed.set_path(&format!("{prefix}/mod/book/tool/print/index.php"));
    parsed.set_query(None);
    parsed.query_pairs_mut().append_pair("id", &id);
    parsed.set_fragment(None);
    Some(parsed.into())
}

/// Verifica se a resposta de `/mod/book/tool/print/index.php` contém um livro imprimível válido
/// (sem página de login ou mensagem de permissão negada).
pub fn is_valid_printable_book(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    if html.trim().is_empty()
        || lower.contains("name=\"logintoken\"")
        || lower.contains("id=\"login\"")
        || lower.contains("login/index.php")
        || lower.contains("errormessage")
        || lower.contains("nopermission")
        || lower.contains("cannotview")
    {
        return false;
    }

    let doc = Html::parse_document(html);
    let sel = Selector::parse(".book_chapter, .book_info, .book_content, .book").unwrap();
    doc.select(&sel)
        .any(|el| !el.text().collect::<String>().trim().is_empty())
}

fn normalize_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn wrap_html_document(title: &str, body_html: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"pt-BR\">\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n</head>\n<body>\n<h1>{}</h1>\n{}\n</body>\n</html>\n",
        escape_html(title),
        escape_html(title),
        body_html
    )
}

/// Extrai pares `(título, url_absoluta)` de todos os capítulos listados no sumário (TOC) do livro.
pub fn parse_book_toc(html: &str, base_book_url: &str) -> Vec<(String, String)> {
    let Ok(base_url) = Url::parse(base_book_url) else {
        return Vec::new();
    };
    let doc = Html::parse_document(html);
    let toc_sel = Selector::parse(
        ".book_toc a[href*='chapterid='], \
         #mod_book_toc a[href*='chapterid='], \
         .block_book_toc a[href*='chapterid='], \
         a[href*='/mod/book/view.php'][href*='chapterid=']",
    )
    .unwrap();

    let mut out = Vec::new();
    let mut seen_keys = HashSet::new();

    for link in doc.select(&toc_sel) {
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let Ok(abs_url) = base_url.join(href.trim()) else {
            continue;
        };
        let chapter_key = abs_url
            .query_pairs()
            .find(|(k, _)| k == "chapterid")
            .map(|(_, v)| format!("chapter:{v}"))
            .unwrap_or_else(|| abs_url.as_str().to_string());
        if !seen_keys.insert(chapter_key) {
            continue;
        }

        let title = normalize_text(&link.text().collect::<Vec<_>>().join(" "));
        let label = if title.is_empty() {
            format!("Capítulo {}", out.len() + 1)
        } else {
            title
        };
        out.push((label, abs_url.into()));
    }

    out
}

/// Extrai título e corpo HTML de um capítulo individual do livro (`/mod/book/view.php?id=...&chapterid=...`).
pub fn extract_book_chapter(html: &str, fallback_title: &str) -> Option<BookChapter> {
    let doc = Html::parse_document(html);
    let heading_sel = Selector::parse(
        ".book_content h3, .book_content h2, div[role='main'] h2, div[role='main'] h3",
    )
    .unwrap();
    let title = doc
        .select(&heading_sel)
        .map(|el| normalize_text(&el.text().collect::<Vec<_>>().join(" ")))
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| fallback_title.trim().to_string());

    let body_sel =
        Selector::parse(".book_content, div[role='main'] .generalbox, div[role='main']").unwrap();
    let content_html = doc
        .select(&body_sel)
        .map(|el| clean_html(&el.inner_html()))
        .find(|s| !s.is_empty())?;

    Some(BookChapter {
        title,
        content_html,
    })
}

/// Junta todos os capítulos em um único documento HTML offline legível.
pub fn assemble_book_html(book_title: &str, chapters: &[BookChapter]) -> String {
    let mut body = String::new();
    for ch in chapters {
        body.push_str("<article>\n<h2>");
        body.push_str(&escape_html(&ch.title));
        body.push_str("</h2>\n");
        body.push_str(&ch.content_html);
        body.push_str("\n</article>\n<hr>\n");
    }
    wrap_html_document(book_title, body.trim())
}

/// Embrulha o conteúdo da visão de impressão de um livro em documento HTML UTF-8 com título.
pub fn wrap_printable_book_html(book_title: &str, print_html: &str) -> String {
    let doc = Html::parse_document(print_html);
    let body_sel = Selector::parse("div[role='main'], body").unwrap();
    let inner = doc
        .select(&body_sel)
        .map(|el| clean_html(&el.inner_html()))
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| clean_html(print_html));
    wrap_html_document(book_title, &inner)
}

/// Coleta links de documentos (`pluginfile.php`) em páginas e capítulos de livros.
pub fn extract_content_attachments(html: &str) -> Vec<AttachmentLink> {
    let doc = Html::parse_document(html);
    let sel =
        Selector::parse("div[role='main'] a[href*='pluginfile.php'], a[href*='pluginfile.php']")
            .unwrap();
    collect_pluginfile_links(&doc, &sel)
}

/// Extrai o HTML completo de uma página (`/mod/page/view.php?id=...`) sem substituí-la
/// por anexos `pluginfile.php` contidos no corpo, retornando os anexos separadamente.
pub fn extract_page_content(page_html: &str, fallback_title: &str) -> PageContent {
    let doc = Html::parse_document(page_html);
    let title_sel =
        Selector::parse("h2, .page-header-headings h1, .activity-header h2, title").unwrap();
    let title = doc
        .select(&title_sel)
        .map(|el| normalize_text(&el.text().collect::<Vec<_>>().join(" ")))
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| fallback_title.trim().to_string());

    let body_sel = Selector::parse(
        "div[role='main'] .generalbox, div[role='main'] #intro, div[role='main'], .activity-description, body",
    )
    .unwrap();
    let body_html = doc
        .select(&body_sel)
        .map(|el| clean_html(&el.inner_html()))
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| clean_html(page_html));

    let attachments = extract_content_attachments(&body_html);
    let html_document = wrap_html_document(&title, &body_html);

    PageContent {
        title,
        html_document,
        attachments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_print_book_url_from_standard_and_subpath_urls() {
        assert_eq!(
            build_print_book_url("https://moodle.edu.br/mod/book/view.php?id=42&chapterid=7"),
            Some("https://moodle.edu.br/mod/book/tool/print/index.php?id=42".to_string())
        );
        assert_eq!(
            build_print_book_url("https://inst.edu.br/ava/mod/book/view.php?id=99"),
            Some("https://inst.edu.br/ava/mod/book/tool/print/index.php?id=99".to_string())
        );
        assert_eq!(
            build_print_book_url("https://moodle.edu.br/mod/page/view.php?id=42"),
            None
        );
    }

    #[test]
    fn validates_printable_book_vs_login_or_error() {
        let valid =
            r#"<div class="book"><div class="book_chapter"><h2>Cap 1</h2><p>Texto</p></div></div>"#;
        assert!(is_valid_printable_book(valid));

        let login = r#"<form id="login"><input name="logintoken" value="abc"></form>"#;
        assert!(!is_valid_printable_book(login));

        let err = r#"<div class="errormessage">Sem permissão para imprimir</div>"#;
        assert!(!is_valid_printable_book(err));
    }

    #[test]
    fn parses_book_toc_resolving_relative_links_and_deduplicating() {
        let html = r#"
            <div class="book_toc">
                <ul>
                    <li><a href="view.php?id=10&amp;chapterid=101">1. Introdução</a></li>
                    <li><a href="https://moodle.edu.br/mod/book/view.php?id=10&amp;chapterid=102">2. Desenvolvimento</a></li>
                    <li><a href="/mod/book/view.php?id=10&amp;chapterid=101">Repetido</a></li>
                </ul>
            </div>
        "#;
        let toc = parse_book_toc(html, "https://moodle.edu.br/mod/book/view.php?id=10");
        assert_eq!(
            toc,
            vec![
                (
                    "1. Introdução".to_string(),
                    "https://moodle.edu.br/mod/book/view.php?id=10&chapterid=101".to_string()
                ),
                (
                    "2. Desenvolvimento".to_string(),
                    "https://moodle.edu.br/mod/book/view.php?id=10&chapterid=102".to_string()
                ),
            ]
        );
    }

    #[test]
    fn extracts_chapters_and_assembles_single_offline_book() {
        let ch1_html = r#"
            <div role="main">
                <div class="book_content">
                    <h3>Capítulo 1: Conceitos</h3>
                    <p>Conteúdo inicial.</p>
                </div>
            </div>
        "#;
        let ch2_html = r#"
            <div role="main">
                <div class="book_content">
                    <h3>Capítulo 2: Prática</h3>
                    <p>Veja o <a href="https://moodle/pluginfile.php/1/ex.pdf">exercício.pdf</a>.</p>
                </div>
            </div>
        "#;

        let ch1 = extract_book_chapter(ch1_html, "Fallback 1").unwrap();
        let ch2 = extract_book_chapter(ch2_html, "Fallback 2").unwrap();
        let assembled = assemble_book_html("Apostila Completa", &[ch1, ch2]);
        assert!(assembled.contains("<title>Apostila Completa</title>"));
        assert!(assembled.contains("Capítulo 1: Conceitos"));
        assert!(assembled.contains("Conteúdo inicial."));
        assert!(assembled.contains("Capítulo 2: Prática"));
        assert!(assembled.contains("exercício.pdf"));
    }

    #[test]
    fn extracts_page_html_without_overwriting_and_separates_pluginfile_attachments() {
        let page_html = r#"
            <html>
              <body>
                <h2>Roteiro da Aula 3</h2>
                <div role="main">
                  <div class="box generalbox">
                    <p>Leia os slides com atenção antes da aula prática.</p>
                    <p>Anexo: <a href="https://moodle/pluginfile.php/7/mod_page/content/1/slides.pdf">slides.pdf</a></p>
                  </div>
                </div>
              </body>
            </html>
        "#;

        let parsed = extract_page_content(page_html, "Aula 3");
        assert_eq!(parsed.title, "Roteiro da Aula 3");
        assert!(parsed
            .html_document
            .contains("Leia os slides com atenção antes da aula prática."));
        assert!(parsed.html_document.contains("<meta charset=\"utf-8\">"));
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(
            parsed.attachments[0].url,
            "https://moodle/pluginfile.php/7/mod_page/content/1/slides.pdf"
        );
        assert_eq!(parsed.attachments[0].label, "slides.pdf");
    }
}
