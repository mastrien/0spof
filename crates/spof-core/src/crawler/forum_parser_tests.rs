use super::*;

#[test]
fn test_parse_forum_discussions_from_moodle_table() {
    let html = r##"
        <html>
            <table class="discussion-list">
                <tbody>
                    <tr class="discussion">
                        <th class="topic">
                            <a href="https://moodle.test/mod/forum/discuss.php?d=101#p1">Prova 1 adiada</a>
                        </th>
                        <td class="author">Prof. Silva</td>
                        <td class="lastpost"><time>2 dez 2026</time></td>
                    </tr>
                    <tr class="discussion">
                        <th class="topic">
                            <a href="https://moodle.test/mod/forum/discuss.php?d=99">Calendário de aulas</a>
                        </th>
                        <td class="author">Coordenação</td>
                        <td class="lastpost"><a href="#">28 nov 2026</a></td>
                    </tr>
                </tbody>
            </table>
        </html>
    "##;

    let list = parse_forum_discussions(html);
    assert_eq!(list.len(), 2);
    assert_eq!(
        list[0].url,
        "https://moodle.test/mod/forum/discuss.php?d=101"
    );
    assert_eq!(list[0].title, "Prova 1 adiada");
    assert_eq!(list[0].author.as_deref(), Some("Prof. Silva"));
    assert_eq!(list[0].date.as_deref(), Some("2 dez 2026"));
    assert_eq!(list[1].title, "Calendário de aulas");
    assert!(list[0].signature.is_some());
    assert_ne!(list[0].signature, list[1].signature);
}

fn one_row(lastpost: &str) -> String {
    format!(
        r##"<table><tr class="discussion">
            <th class="topic"><a href="https://moodle.test/mod/forum/discuss.php?d=101">Prova 1</a></th>
            <td class="author">Prof. Silva</td>
            <td class="lastpost">{lastpost}</td>
        </tr></table>"##
    )
}

#[test]
fn row_signature_is_stable_and_changes_with_last_post() {
    let a = parse_forum_discussions(&one_row(
        r##"<a href="discuss.php?d=101#p1">2 dez 2026</a>"##,
    ));
    let same = parse_forum_discussions(&one_row(
        "<a   href='discuss.php?d=101#p1'>
 2 dez   2026 </a>",
    ));
    assert_eq!(a[0].signature, same[0].signature, "espaços não contam");

    // resposta nova no mesmo dia: só a âncora do último post muda
    let reply = parse_forum_discussions(&one_row(
        r##"<a href="discuss.php?d=101#p7">2 dez 2026</a>"##,
    ));
    assert_ne!(a[0].signature, reply[0].signature);

    // horário em `datetime`, texto relativo igual
    let t1 = parse_forum_discussions(&one_row(r#"<time datetime="2026-12-02T10:00">hoje</time>"#));
    let t2 = parse_forum_discussions(&one_row(r#"<time datetime="2026-12-02T11:30">hoje</time>"#));
    assert_ne!(t1[0].signature, t2[0].signature);
}

#[test]
fn fallback_discussions_have_no_signature() {
    let html =
        r#"<div><a href="https://moodle.test/mod/forum/discuss.php?d=5">Aviso solto</a></div>"#;
    let list = parse_forum_discussions(html);
    assert_eq!(list.len(), 1);
    assert!(list[0].signature.is_none());
}

#[test]
fn test_parse_forum_discussion_posts_and_attachments() {
    let html = r##"
        <article class="forum-post-container">
            <header>
                <h3 data-region="post-subject">Prova 1 adiada</h3>
                <address><a href="#">Prof. Silva</a> - <time>2 dez 2026, 10:00</time></address>
            </header>
            <div class="post-content-container">
                <p>A prova foi movida para a próxima semana.</p>
                <script>alert(1)</script>
            </div>
            <div class="attachments">
                <a href="https://moodle.test/pluginfile.php/12/mod_forum/attachment/1/novo_cronograma.pdf">novo_cronograma.pdf</a>
            </div>
        </article>
    "##;

    let posts = parse_forum_discussion_posts(html);
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].subject, "Prova 1 adiada");
    assert_eq!(posts[0].author.as_deref(), Some("Prof. Silva"));
    assert!(posts[0]
        .body_html
        .contains("A prova foi movida para a próxima semana."));
    assert!(!posts[0].body_html.contains("<script"));
    assert_eq!(posts[0].attachments.len(), 1);
    assert_eq!(posts[0].attachments[0].label, "novo_cronograma.pdf");

    let summary = ForumDiscussionSummary {
        url: "https://moodle.test/mod/forum/discuss.php?d=101".into(),
        title: "Prova 1 adiada".into(),
        author: Some("Prof. Silva".into()),
        date: Some("2 dez 2026".into()),
        signature: None,
    };
    let rendered = format_forum_announcements_html(&[(summary, posts)]).unwrap();
    assert!(rendered.contains("spof-forum-posts"));
    assert!(rendered.contains("Prova 1 adiada"));
    assert!(rendered.contains("novo_cronograma.pdf"));
}

#[test]
fn row_signature_ignores_sesskey_in_links() {
    let row = |key: &str| {
        parse_forum_discussions(&one_row(&format!(
            r#"<a href="https://moodle.test/mod/forum/subscribe.php?id=5&sesskey={key}&d=101#x">Assinar</a>"#
        )))
    };
    assert_eq!(row("AAA")[0].signature, row("BBB")[0].signature);
    let sig = row("AAA")[0].signature.clone().unwrap();
    assert!(sig.contains("subscribe.php?id=5&d=101#x"), "{sig}");
}

#[test]
fn strip_sesskey_keeps_other_params_and_fragment() {
    assert_eq!(strip_sesskey("a.php?sesskey=x"), "a.php");
    assert_eq!(strip_sesskey("a.php?d=1&SESSKEY=x#p2"), "a.php?d=1#p2");
    assert_eq!(strip_sesskey("a.php?d=1#p2"), "a.php?d=1#p2");
    assert_eq!(strip_sesskey("a.php"), "a.php");
}
