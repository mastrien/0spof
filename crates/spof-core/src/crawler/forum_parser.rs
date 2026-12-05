use crate::crawler::assignment_parser::{
    clean_html, escape_html, render_attachments_html, AttachmentLink,
};
use scraper::{Html, Selector};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForumDiscussionSummary {
    pub url: String,
    pub title: String,
    pub author: Option<String>,
    pub date: Option<String>,
    /// Assinatura da linha na lista do fórum (texto visível + links, como a âncora do último
    /// post). Muda quando entra resposta ou edição. `None` quando o tópico veio do fallback
    /// sem linha (aí não dá para saber se mudou e ele é sempre reaberto).
    pub signature: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ForumPost {
    pub subject: String,
    pub author: Option<String>,
    pub date: Option<String>,
    pub body_html: String,
    pub attachments: Vec<AttachmentLink>,
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_discussion_url(raw: &str) -> String {
    raw.split('#').next().unwrap_or(raw).trim().to_string()
}

/// Remove o parâmetro `sesskey` (muda a cada login) de uma URL, mantendo o resto igual.
fn strip_sesskey(url: &str) -> String {
    let (before_frag, frag) = match url.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (url, None),
    };
    let Some((path, query)) = before_frag.split_once('?') else {
        return url.to_string();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|kv| {
            let key = kv.split('=').next().unwrap_or("");
            !key.eq_ignore_ascii_case("sesskey")
        })
        .collect();
    let mut out = path.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Texto visível da linha + `href`/`datetime` dos elementos, normalizados (sem `sesskey`).
fn row_signature(row: &scraper::ElementRef) -> String {
    let mut sig = collapse_ws(&row.text().collect::<Vec<_>>().join(" "));
    for el in row.descendants().filter_map(scraper::ElementRef::wrap) {
        for attr in ["href", "datetime"] {
            if let Some(v) = el.value().attr(attr) {
                sig.push('|');
                sig.push_str(&strip_sesskey(v.trim()));
            }
        }
    }
    sig
}

/// Extrai tópicos/avisos listados em `/mod/forum/view.php?id=...`.
pub fn parse_forum_discussions(html: &str) -> Vec<ForumDiscussionSummary> {
    let document = Html::parse_document(html);
    let row_sel = Selector::parse("tr.discussion, [data-region='discussion-list-item']").unwrap();
    let topic_link_sel = Selector::parse(
        "th.topic a[href*='/mod/forum/discuss.php?d='], \
         td.topic a[href*='/mod/forum/discuss.php?d='], \
         .topic a[href*='/mod/forum/discuss.php?d='], \
         a[href*='/mod/forum/discuss.php?d=']",
    )
    .unwrap();
    let author_sel = Selector::parse("td.author, .author-info, [data-region='author']").unwrap();
    let date_sel = Selector::parse("td.lastpost time, td.lastpost a, time").unwrap();

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for row in document.select(&row_sel) {
        let Some(link) = row.select(&topic_link_sel).next() else {
            continue;
        };
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let url = normalize_discussion_url(href);
        if url.is_empty() || !seen.insert(url.clone()) {
            continue;
        }
        let title = collapse_ws(&link.text().collect::<Vec<_>>().join(" "));
        let title = if title.is_empty() {
            "Aviso".to_string()
        } else {
            title
        };
        let author = row
            .select(&author_sel)
            .next()
            .map(|el| collapse_ws(&el.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty());
        let date = row
            .select(&date_sel)
            .next()
            .map(|el| collapse_ws(&el.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty());
        let signature = Some(row_signature(&row));

        out.push(ForumDiscussionSummary {
            url,
            title,
            author,
            date,
            signature,
        });
    }

    if out.is_empty() {
        let fallback_sel = Selector::parse("a[href*='/mod/forum/discuss.php?d=']").unwrap();
        for link in document.select(&fallback_sel) {
            let Some(href) = link.value().attr("href") else {
                continue;
            };
            let url = normalize_discussion_url(href);
            if url.is_empty() || !seen.insert(url.clone()) {
                continue;
            }
            let title = collapse_ws(&link.text().collect::<Vec<_>>().join(" "));
            if title.is_empty() {
                continue;
            }
            out.push(ForumDiscussionSummary {
                url,
                title,
                author: None,
                date: None,
                signature: None,
            });
        }
    }

    out
}

/// Extrai postagens de uma discussão `/mod/forum/discuss.php?d=...`.
pub fn parse_forum_discussion_posts(html: &str) -> Vec<ForumPost> {
    let document = Html::parse_document(html);
    let container_selectors = [
        "article.forum-post-container",
        "div.forumpost",
        "[data-region='post']",
    ];

    let mut matched = Vec::new();
    for pat in container_selectors {
        let sel = Selector::parse(pat).unwrap();
        let nodes: Vec<_> = document.select(&sel).collect();
        if !nodes.is_empty() {
            matched = nodes;
            break;
        }
    }

    let subject_sel =
        Selector::parse("[data-region='post-subject'], h3.discussionname, .subject").unwrap();
    let author_sel =
        Selector::parse(".author a, address a, [data-region='author-name'], header a").unwrap();
    let date_sel = Selector::parse("time, .author .date, address time").unwrap();
    let body_sel =
        Selector::parse(".post-content-container, [data-region='post-content'], .posting").unwrap();
    let att_sel = Selector::parse(
        ".attachments a[href*='pluginfile.php'], [data-region='attachments'] a[href*='pluginfile.php']",
    )
    .unwrap();

    let mut posts = Vec::new();
    for node in matched {
        let subject = node
            .select(&subject_sel)
            .next()
            .map(|el| collapse_ws(&el.text().collect::<Vec<_>>().join(" ")))
            .unwrap_or_default();
        let author = node
            .select(&author_sel)
            .next()
            .map(|el| collapse_ws(&el.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty());
        let date = node
            .select(&date_sel)
            .next()
            .map(|el| collapse_ws(&el.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty());
        let body_html = node
            .select(&body_sel)
            .next()
            .map(|el| clean_html(&el.inner_html()))
            .unwrap_or_default();

        let mut attachments = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for link in node.select(&att_sel) {
            let Some(href) = link.value().attr("href") else {
                continue;
            };
            let url = href.trim();
            if url.is_empty() || !seen.insert(url.to_string()) {
                continue;
            }
            let raw_label = collapse_ws(&link.text().collect::<Vec<_>>().join(" "));
            let label = if raw_label.is_empty() {
                url.split('/')
                    .next_back()
                    .and_then(|s| s.split('?').next())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Anexo")
                    .to_string()
            } else {
                raw_label
            };
            attachments.push(AttachmentLink {
                url: url.to_string(),
                label,
            });
        }

        if subject.is_empty() && body_html.is_empty() && attachments.is_empty() {
            continue;
        }
        posts.push(ForumPost {
            subject,
            author,
            date,
            body_html,
            attachments,
        });
    }
    posts
}

pub fn collect_forum_attachments(
    discussions: &[(ForumDiscussionSummary, Vec<ForumPost>)],
) -> Vec<AttachmentLink> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (_, posts) in discussions {
        for post in posts {
            for att in &post.attachments {
                if seen.insert(att.url.clone()) {
                    out.push(att.clone());
                }
            }
        }
    }
    out
}

/// Formata os avisos/postagens de um fórum em HTML seguro para exibição offline.
pub fn format_forum_announcements_html(
    discussions: &[(ForumDiscussionSummary, Vec<ForumPost>)],
) -> Option<String> {
    if discussions.is_empty() {
        return None;
    }

    let mut out = String::from("<div class=\"spof-forum-posts\">");
    for (idx, (summary, posts)) in discussions.iter().enumerate() {
        if idx > 0 {
            out.push_str("<hr>");
        }
        out.push_str("<div>");
        let first_post = posts.first();
        let author = summary
            .author
            .as_deref()
            .or_else(|| first_post.and_then(|p| p.author.as_deref()));
        let date = summary
            .date
            .as_deref()
            .or_else(|| first_post.and_then(|p| p.date.as_deref()));
        let meta: Vec<&str> = [author, date].into_iter().flatten().collect();
        let meta_html = if meta.is_empty() {
            String::new()
        } else {
            format!(" — <small>{}</small>", escape_html(&meta.join(" · ")))
        };
        out.push_str(&format!(
            "<p><strong>{}</strong>{}</p>",
            escape_html(&summary.title),
            meta_html
        ));

        if posts.is_empty() {
            out.push_str(&format!(
                "<p><a href=\"{}\">Abrir aviso no Moodle</a></p>",
                escape_html(&summary.url)
            ));
        } else {
            for post in posts {
                if !post.body_html.is_empty() {
                    out.push_str("<div>");
                    out.push_str(&post.body_html);
                    out.push_str("</div>");
                }
                let missing: Vec<AttachmentLink> = post
                    .attachments
                    .iter()
                    .filter(|att| {
                        !post.body_html.contains(&att.url)
                            && !post.body_html.contains(&escape_html(&att.url))
                    })
                    .cloned()
                    .collect();
                if !missing.is_empty() {
                    out.push_str(&render_attachments_html(&missing));
                }
            }
        }
        out.push_str("</div>");
    }
    out.push_str("</div>");
    Some(out)
}

#[path = "forum_parser_tests.rs"]
#[cfg(test)]
mod tests;
