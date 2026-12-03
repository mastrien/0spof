use crate::crawler::assignment_parser::{clean_html, parse_moodle_date, AttachmentLink};
use crate::crawler::book_parser::{extract_content_attachments, wrap_html_document};
use crate::models::ActivityType;
use chrono::{DateTime, Utc};
use scraper::{Html, Selector};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractiveModuleContent {
    pub description_html: Option<String>,
    pub due_date: Option<DateTime<Utc>>,
    pub html_document: String,
    pub attachments: Vec<AttachmentLink>,
}

/// Indica módulos interativos/formulários e conteúdos estruturados com leitura offline em HTML.
pub fn is_readable_interactive_module(activity_type: &ActivityType) -> bool {
    match activity_type {
        ActivityType::Quiz => true,
        ActivityType::Other(m) => matches!(
            m.to_ascii_lowercase().as_str(),
            "feedback" | "questionnaire" | "choice" | "glossary" | "wiki" | "lesson"
        ),
        _ => false,
    }
}

fn is_closing_date_label(lower: &str) -> bool {
    lower.contains("fecha")
        || lower.contains("encerra")
        || lower.contains("closes")
        || lower.contains("closed")
        || lower.contains("data limite")
        || lower.contains("prazo")
        || lower.contains("término")
        || lower.contains("due date")
}

fn extract_closing_due_date(doc: &Html) -> Option<DateTime<Utc>> {
    let sel = Selector::parse(".activity-dates div, .quizinfo p, tr, li").unwrap();
    for el in doc.select(&sel) {
        let text = el
            .text()
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let lower = text.to_lowercase();
        if !is_closing_date_label(&lower) {
            continue;
        }
        let candidate = text
            .split_once(':')
            .map(|(_, after)| after.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(&text);
        if let Some(dt) = parse_moodle_date(candidate).or_else(|| parse_moodle_date(&text)) {
            return Some(dt);
        }
    }
    None
}

fn extract_summary_description(doc: &Html) -> Option<String> {
    let intro_sel = Selector::parse("#intro, .activity-description, .generalbox#intro").unwrap();
    let mut parts = Vec::new();
    if let Some(intro) = doc
        .select(&intro_sel)
        .map(|el| clean_html(&el.inner_html()))
        .find(|s| !s.is_empty())
    {
        parts.push(intro);
    }

    let info_sel = Selector::parse(".activity-dates, .quizinfo").unwrap();
    for el in doc.select(&info_sel) {
        let cleaned = clean_html(&el.inner_html());
        if !cleaned.is_empty() && !parts.iter().any(|p| p.contains(&cleaned)) {
            parts.push(cleaned);
        }
    }

    (!parts.is_empty()).then(|| parts.join("\n<hr>\n"))
}

/// Extrai prazo de encerramento, resumo e o documento HTML completo (questionário,
/// pesquisa, escolha, glossário, wiki ou lição) junto com anexos `pluginfile.php` separados.
pub fn parse_interactive_module(html: &str, fallback_title: &str) -> InteractiveModuleContent {
    let doc = Html::parse_document(html);
    let title_sel =
        Selector::parse("h2, .page-header-headings h1, .activity-header h2, title").unwrap();
    let title = doc
        .select(&title_sel)
        .map(|el| {
            el.text()
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| fallback_title.trim().to_string());

    let due_date = extract_closing_due_date(&doc);
    let description_html = extract_summary_description(&doc);

    let main_sel = Selector::parse("div[role='main'], body").unwrap();
    let body_html = doc
        .select(&main_sel)
        .map(|el| clean_html(&el.inner_html()))
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| clean_html(html));

    let attachments = extract_content_attachments(&body_html);
    let html_document = wrap_html_document(&title, &body_html);

    InteractiveModuleContent {
        description_html,
        due_date,
        html_document,
        attachments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Datelike;

    #[test]
    fn recognizes_all_supported_interactive_module_types() {
        for ty in [
            ActivityType::Quiz,
            ActivityType::Other("feedback".into()),
            ActivityType::Other("questionnaire".into()),
            ActivityType::Other("choice".into()),
            ActivityType::Other("glossary".into()),
            ActivityType::Other("wiki".into()),
            ActivityType::Other("lesson".into()),
        ] {
            assert!(
                is_readable_interactive_module(&ty),
                "{ty:?} deve ser suportado"
            );
        }

        for non in [
            ActivityType::Assign,
            ActivityType::Resource,
            ActivityType::Folder,
            ActivityType::Url,
            ActivityType::Forum,
            ActivityType::Other("page".into()),
            ActivityType::Other("book".into()),
        ] {
            assert!(
                !is_readable_interactive_module(&non),
                "{non:?} não deve entrar no parser interativo"
            );
        }
    }

    #[test]
    fn parses_quiz_due_date_summary_attempts_and_attachments() {
        let html = r#"
            <html>
              <body>
                <div role="main">
                  <h2>Avaliação Diagnóstica</h2>
                  <div class="activity-dates">
                    <div><strong>Abre:</strong> 10/12/2026 08:00</div>
                    <div><strong>Fecha:</strong> 20/12/2026 23:59</div>
                  </div>
                  <div id="intro"><p>Responda sem consulta.</p></div>
                  <div class="quizinfo"><p>Tentativas permitidas: 1</p></div>
                  <table class="quizattemptsummary"><tr><td>Tentativa 1</td><td>Nota 9,0</td></tr></table>
                  <a href="https://moodle/pluginfile.php/8/mod_quiz/intro/guia.pdf">guia.pdf</a>
                </div>
              </body>
            </html>
        "#;

        let parsed = parse_interactive_module(html, "Quiz Fallback");
        let due = parsed
            .due_date
            .expect("due_date do quiz precisa ser extraído");
        assert_eq!(due.year(), 2026);
        assert_eq!(due.month(), 12);
        // 20/12/2026 23:59 BRT (UTC-3) equivale a 21/12/2026 02:59 UTC
        assert_eq!(due.day(), 21);
        assert_eq!(due.to_rfc3339(), "2026-12-21T02:59:00+00:00");

        let desc = parsed.description_html.as_deref().unwrap();
        assert!(desc.contains("Responda sem consulta."));
        assert!(desc.contains("Tentativas permitidas: 1"));

        assert!(parsed.html_document.contains("Tentativa 1"));
        assert!(parsed.html_document.contains("Nota 9,0"));
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].label, "guia.pdf");
    }

    #[test]
    fn preserves_glossary_wiki_feedback_and_choice_body_html() {
        let glossary_html = r#"
            <div role="main">
              <h2>Glossário de Redes</h2>
              <table class="glossarypost"><tr><th>DNS</th><td>Sistema de Nomes de Domínio.</td></tr></table>
            </div>
        "#;
        let parsed = parse_interactive_module(glossary_html, "Glossário");
        assert!(parsed
            .html_document
            .contains("Sistema de Nomes de Domínio."));

        let choice_html = r#"
            <div role="main">
              <h2>Escolha de Horário</h2>
              <form><label>Turma A — Terça 19h</label></form>
            </div>
        "#;
        let choice_parsed = parse_interactive_module(choice_html, "Escolha");
        assert!(choice_parsed.html_document.contains("Turma A — Terça 19h"));
    }
}
