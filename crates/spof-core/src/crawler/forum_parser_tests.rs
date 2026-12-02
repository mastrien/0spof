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
    };
    let rendered = format_forum_announcements_html(&[(summary, posts)]).unwrap();
    assert!(rendered.contains("spof-forum-posts"));
    assert!(rendered.contains("Prova 1 adiada"));
    assert!(rendered.contains("novo_cronograma.pdf"));
}
