use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone, Utc};
use scraper::{Html, Selector};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AttachmentLink {
    pub url: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssignmentDetails {
    pub assign_id: i64,
    pub title: String,
    pub is_submitted: bool,
    pub due_date: Option<DateTime<Utc>>,
    pub time_remaining: Option<String>,
    pub description_html: Option<String>,
    pub attachments: Vec<AttachmentLink>,
}

/// Parses the assignment details page (`/mod/assign/view.php?id=...`).
pub fn parse_assignment_details(html: &str, assign_id: i64) -> AssignmentDetails {
    let document = Html::parse_document(html);
    let title_selector =
        Selector::parse("h2, .page-header-headings h1, .activity-header h2").unwrap();

    let title = document
        .select(&title_selector)
        .next()
        .map(|heading| {
            heading
                .text()
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_string()
        })
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| format!("Tarefa #{}", assign_id));

    let mut is_submitted = false;
    let mut due_date = None;
    let mut time_remaining = None;

    let row_selector = Selector::parse("tr").unwrap();
    let cell_selector = Selector::parse("th, td").unwrap();

    for row in document.select(&row_selector) {
        let cells: Vec<_> = row.select(&cell_selector).collect();
        if cells.len() >= 2 {
            let label = cells[0].text().collect::<Vec<_>>().join(" ").to_lowercase();
            let value = cells[1]
                .text()
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_string();
            let value_lower = value.to_lowercase();

            if label.contains("status") && (label.contains("envio") || label.contains("submiss")) {
                if is_positive_submission(&value_lower) {
                    is_submitted = true;
                } else if is_negative_submission(&value_lower) {
                    is_submitted = false;
                }
            } else if label.contains("entrega")
                || label.contains("limite")
                || label.contains("due date")
            {
                if let Some(parsed) = parse_moodle_date(&value) {
                    due_date = Some(parsed);
                }
            } else if (label.contains("tempo restante") || label.contains("time remaining"))
                && !value.is_empty()
            {
                time_remaining = Some(value);
            }
        }
    }

    if !is_submitted {
        let submitted_class =
            Selector::parse(".submissionstatussubmitted, .submissiongraded").unwrap();
        if document.select(&submitted_class).next().is_some() {
            is_submitted = true;
        } else {
            let body_text = document.root_element().text().collect::<Vec<_>>().join(" ");
            if body_text.contains("Submetido para avaliação")
                || body_text.contains("Submitted for grading")
                || body_text.contains("Envio concluído")
            {
                is_submitted = true;
            }
        }
    }

    let intro_selector =
        Selector::parse("#intro, .activity-description, .generalbox#intro, .intro").unwrap();
    let intro_html = document
        .select(&intro_selector)
        .map(|el| clean_html(&el.inner_html()))
        .find(|s| !s.is_empty());

    let attachments = extract_assign_attachments(&document);
    let description_html = merge_intro_and_attachments(intro_html, &attachments);

    AssignmentDetails {
        assign_id,
        title,
        is_submitted,
        due_date,
        time_remaining,
        description_html,
        attachments,
    }
}

pub(crate) fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(crate) fn is_pdf_url(url: &str) -> bool {
    let base = url.split(['?', '#']).next().unwrap_or(url);
    base.to_ascii_lowercase().ends_with(".pdf")
}

/// Escolhe o primeiro anexo em PDF (ou o primeiro anexo disponível) para cache offline.
pub fn select_primary_attachment_url(attachments: &[AttachmentLink]) -> Option<&str> {
    attachments
        .iter()
        .find(|a| is_pdf_url(&a.url))
        .or_else(|| attachments.first())
        .map(|a| a.url.as_str())
}

pub(crate) fn render_attachments_html(attachments: &[AttachmentLink]) -> String {
    let mut items = String::new();
    for att in attachments {
        items.push_str(&format!(
            "<li><a href=\"{}\">{}</a></li>",
            escape_html(&att.url),
            escape_html(&att.label)
        ));
    }
    format!(
        "<div class=\"spof-attachments\"><p><strong>Anexos:</strong></p><ul>{}</ul></div>",
        items
    )
}

fn is_submission_or_feedback_node(el: &scraper::ElementRef) -> bool {
    let mut cur = Some(*el);
    while let Some(node) = cur {
        let id = node.value().attr("id").unwrap_or("").to_ascii_lowercase();
        let cls = node
            .value()
            .attr("class")
            .unwrap_or("")
            .to_ascii_lowercase();
        if id.contains("submission")
            || cls.contains("submissionstatustable")
            || cls.contains("assignsubmission")
            || cls.contains("assignfeedback")
        {
            return true;
        }
        cur = node.parent().and_then(scraper::ElementRef::wrap);
    }
    false
}

fn extract_assign_attachments(document: &Html) -> Vec<AttachmentLink> {
    let sel = Selector::parse(
        "#intro a[href*='pluginfile.php'], \
         .activity-description a[href*='pluginfile.php'], \
         .intro a[href*='pluginfile.php'], \
         .introattachments a[href*='pluginfile.php'], \
         [data-region='introattachments'] a[href*='pluginfile.php'], \
         .fileuploadsubmission a[href*='pluginfile.php'], \
         a[href*='pluginfile.php'][href*='introattachment'], \
         a[href*='pluginfile.php'][href*='/mod_assign/intro/']",
    )
    .unwrap();

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for link in document.select(&sel) {
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let url = href.trim();
        let lower = url.to_ascii_lowercase();
        if url.is_empty()
            || lower.contains("/assignsubmission_file/")
            || lower.contains("/assignfeedback_file/")
            || is_submission_or_feedback_node(&link)
        {
            continue;
        }
        if !seen.insert(url.to_string()) {
            continue;
        }
        let raw_label = link.text().collect::<Vec<_>>().join(" ");
        let label = raw_label.split_whitespace().collect::<Vec<_>>().join(" ");
        let label = if label.is_empty() {
            url.split('/')
                .next_back()
                .and_then(|s| s.split('?').next())
                .filter(|s| !s.is_empty())
                .unwrap_or("Anexo")
                .to_string()
        } else {
            label
        };
        out.push(AttachmentLink {
            url: url.to_string(),
            label,
        });
    }
    out
}

fn merge_intro_and_attachments(
    intro_html: Option<String>,
    attachments: &[AttachmentLink],
) -> Option<String> {
    match intro_html {
        Some(mut intro) => {
            let missing: Vec<AttachmentLink> = attachments
                .iter()
                .filter(|att| !intro.contains(&att.url) && !intro.contains(&escape_html(&att.url)))
                .cloned()
                .collect();
            if !missing.is_empty() {
                intro.push_str(&render_attachments_html(&missing));
            }
            Some(intro)
        }
        None if !attachments.is_empty() => Some(render_attachments_html(attachments)),
        None => None,
    }
}

fn is_positive_submission(text: &str) -> bool {
    (text.contains("submetido") || text.contains("submitted") || text.contains("concluído"))
        && !is_negative_submission(text)
}

fn is_negative_submission(text: &str) -> bool {
    text.contains("nenhum")
        || text.contains("no attempt")
        || text.contains("não enviado")
        || text.contains("rascunho")
        || text.contains("draft")
        || text.contains("não submetido")
}

/// Cleans raw HTML while preserving formatting tags and links.
pub fn clean_html(raw: &str) -> String {
    let mut cleaned = raw.trim().to_string();
    if cleaned.is_empty() {
        return String::new();
    }
    cleaned = strip_tag_block(&cleaned, "script");
    cleaned = strip_tag_block(&cleaned, "style");
    cleaned.trim().to_string()
}

fn strip_tag_block(input: &str, tag: &str) -> String {
    let mut result = input.to_string();
    let open_tag = format!("<{}", tag);
    let close_tag = format!("</{}>", tag);

    while let Some(start) = result.to_lowercase().find(&open_tag) {
        if let Some(end_rel) = result[start..].to_lowercase().find(&close_tag) {
            let end = start + end_rel + close_tag.len();
            result.replace_range(start..end, "");
        } else {
            break;
        }
    }
    result
}

/// Parses Moodle date formats (PT-BR, EN, ISO) into `DateTime<Utc>`.
pub fn parse_moodle_date(raw: &str) -> Option<DateTime<Utc>> {
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return None;
    }

    if let Ok(dt) = DateTime::parse_from_rfc3339(cleaned) {
        return Some(dt.with_timezone(&Utc));
    }

    parse_ptbr_date(cleaned)
}

fn parse_ptbr_date(raw: &str) -> Option<DateTime<Utc>> {
    let lower = raw.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "de" && *s != "-")
        .collect();

    let mut found_day = None;
    let mut found_month = None;
    let mut found_year = None;
    let mut found_hour = None;
    let mut found_min = None;

    for token in tokens {
        if token.contains('/') {
            let parts: Vec<&str> = token.split('/').collect();
            if parts.len() == 3 {
                found_day = parts[0].parse::<u32>().ok();
                found_month = parts[1].parse::<u32>().ok();
                found_year = parts[2].parse::<i32>().ok();
            }
        } else if token.contains(':') {
            let time_parts: Vec<&str> = token.split(':').collect();
            if time_parts.len() >= 2 {
                found_hour = time_parts[0].parse::<u32>().ok();
                found_min = time_parts[1].parse::<u32>().ok();
            }
        } else if let Ok(num) = token.parse::<i32>() {
            if (2000..=2100).contains(&num) {
                found_year = Some(num);
            } else if (1..=31).contains(&num) && found_day.is_none() {
                found_day = Some(num as u32);
            }
        } else if let Some(m) = match_month_name(token) {
            found_month = Some(m);
        }
    }

    let year = found_year?;
    let month = found_month?;
    let day = found_day?;
    let hour = found_hour.unwrap_or(23);
    let min = found_min.unwrap_or(59);

    make_utc_datetime(year, month, day, hour, min)
}

fn make_utc_datetime(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    min: u32,
) -> Option<DateTime<Utc>> {
    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    let naive_dt = date.and_hms_opt(hour, min, 0)?;
    let tz_offset = FixedOffset::west_opt(3 * 3600)?;
    let local_dt = tz_offset.from_local_datetime(&naive_dt).single()?;
    Some(local_dt.with_timezone(&Utc))
}

fn match_month_name(name: &str) -> Option<u32> {
    let n = name.trim_end_matches('.');
    if n.starts_with("jan") {
        Some(1)
    } else if n.starts_with("fev") || n.starts_with("feb") {
        Some(2)
    } else if n.starts_with("mar") {
        Some(3)
    } else if n.starts_with("abr") || n.starts_with("apr") {
        Some(4)
    } else if n.starts_with("mai") || n.starts_with("may") {
        Some(5)
    } else if n.starts_with("jun") {
        Some(6)
    } else if n.starts_with("jul") {
        Some(7)
    } else if n.starts_with("ago") || n.starts_with("aug") {
        Some(8)
    } else if n.starts_with("set") || n.starts_with("sep") {
        Some(9)
    } else if n.starts_with("out") || n.starts_with("oct") {
        Some(10)
    } else if n.starts_with("nov") {
        Some(11)
    } else if n.starts_with("dez") || n.starts_with("dec") {
        Some(12)
    } else {
        None
    }
}

#[path = "assignment_parser_tests.rs"]
#[cfg(test)]
mod tests;
