use crate::crawler::assignment_parser::{clean_html, AttachmentLink};
use crate::crawler::resource::decode_percent_utf8;
use scraper::{Html, Selector};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderDetails {
    pub description_html: Option<String>,
    pub files: Vec<AttachmentLink>,
}

pub(crate) fn is_ignored_folder_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.is_empty()
        || lower.contains("/user/icon/")
        || lower.contains("/theme/image.php")
        || lower.contains("/pix/")
}

fn extract_link_label(link: &scraper::ElementRef, url: &str) -> String {
    if let Ok(fp_sel) = Selector::parse(".fp-filename") {
        if let Some(el) = link.select(&fp_sel).next() {
            let text = el
                .text()
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !text.is_empty() {
                return text;
            }
        }
    }

    let text = link
        .text()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !text.is_empty() {
        return text;
    }

    let raw_seg = url
        .split(['?', '#'])
        .next()
        .and_then(|u| u.rsplit('/').next())
        .map(str::trim)
        .unwrap_or("");
    let decoded = decode_percent_utf8(raw_seg);
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        "Arquivo".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Coleta links deduplicados para `pluginfile.php` filtrando ícones e avatares do Moodle.
pub(crate) fn collect_pluginfile_links(
    document: &Html,
    link_sel: &Selector,
) -> Vec<AttachmentLink> {
    let mut files = Vec::new();
    let mut seen = HashSet::new();

    for link in document.select(link_sel) {
        let Some(raw_href) = link.value().attr("href") else {
            continue;
        };
        let url = raw_href.trim();
        if is_ignored_folder_url(url) || !seen.insert(url.to_string()) {
            continue;
        }
        let label = extract_link_label(&link, url);
        files.push(AttachmentLink {
            url: url.to_string(),
            label,
        });
    }

    files
}

/// Extrai descrição opcional e todos os links de arquivo (`pluginfile.php`) de uma pasta (`/mod/folder/view.php?id=...`).
pub fn parse_folder_details(html: &str) -> FolderDetails {
    let document = Html::parse_document(html);

    let intro_sel = Selector::parse("#intro, .activity-description, .generalbox#intro").unwrap();
    let description_html = document
        .select(&intro_sel)
        .map(|el| clean_html(&el.inner_html()))
        .find(|s| !s.is_empty());

    let link_sel = Selector::parse(
        ".foldertree a[href*='pluginfile.php'], \
         [id^='folder_tree'] a[href*='pluginfile.php'], \
         .fp-filename-icon a[href*='pluginfile.php'], \
         #intro a[href*='pluginfile.php'], \
         div[role='main'] a[href*='pluginfile.php']",
    )
    .unwrap();

    let files = collect_pluginfile_links(&document, &link_sel);

    FolderDetails {
        description_html,
        files,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_moodle_folder_tree_and_ignores_non_file_links() {
        let html = r#"
            <html>
              <body>
                <div role="main">
                  <div id="intro"><p>Materiais complementares da unidade.</p></div>
                  <a href="https://moodle.edu.br/user/profile.php?id=5">Prof. Silva</a>
                  <a href="https://moodle.edu.br/pluginfile.php/1/user/icon/boost/f1">Avatar</a>
                  <div id="folder_tree0" class="foldertree">
                    <ul>
                      <li>
                        <span class="fp-filename-icon">
                          <a href="https://moodle.edu.br/pluginfile.php/10/mod_folder/content/0/aula1.pdf?forcedownload=1">
                            <span class="fp-icon"><img src="https://moodle.edu.br/theme/image.php/boost/core/1/f/pdf"></span>
                            <span class="fp-filename">aula1.pdf</span>
                          </a>
                        </span>
                      </li>
                      <li>
                        <span>Subpasta</span>
                        <ul>
                          <li>
                            <a href="https://moodle.edu.br/pluginfile.php/10/mod_folder/content/0/sub/roteiro.docx?forcedownload=1">
                              <span class="fp-filename">roteiro.docx</span>
                            </a>
                          </li>
                          <li>
                            <a href="https://moodle.edu.br/pluginfile.php/10/mod_folder/content/0/sub/exemplos.zip?forcedownload=1">
                              <span class="fp-filename">exemplos.zip</span>
                            </a>
                          </li>
                          <li>
                            <a href="https://moodle.edu.br/pluginfile.php/10/mod_folder/content/0/aula1.pdf?forcedownload=1">
                              Duplicado
                            </a>
                          </li>
                        </ul>
                      </li>
                    </ul>
                  </div>
                </div>
              </body>
            </html>
        "#;

        let details = parse_folder_details(html);
        assert!(details
            .description_html
            .as_deref()
            .unwrap()
            .contains("Materiais complementares"));
        assert_eq!(details.files.len(), 3);
        assert_eq!(details.files[0].label, "aula1.pdf");
        assert_eq!(details.files[1].label, "roteiro.docx");
        assert_eq!(details.files[2].label, "exemplos.zip");
    }

    #[test]
    fn falls_back_to_percent_decoded_url_segment_when_link_text_empty() {
        let html = r#"
            <div role="main">
              <div class="foldertree">
                <a href="https://moodle/pluginfile.php/9/mod_folder/content/0/Guia%20R%C3%A1pido.pdf?forcedownload=1"></a>
              </div>
            </div>
        "#;
        let details = parse_folder_details(html);
        assert_eq!(details.files.len(), 1);
        assert_eq!(details.files[0].label, "Guia Rápido.pdf");
        assert!(details.description_html.is_none());
    }
}
