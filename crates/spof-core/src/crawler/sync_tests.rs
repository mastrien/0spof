use super::*;
use crate::test_support::{dashboard_with, FakeMoodle};

#[test]
fn test_sync_from_html_flow() {
    let db = Database::open_in_memory().unwrap();
    let client = MoodleClient::new("https://moodle.if.edu.br".to_string()).unwrap();
    let crawler = CourseCrawler::new(db.clone(), client);

    let dashboard_html = r#"
        <html>
            <div class="dashboard-card">
                <a href="https://moodle.if.edu.br/course/view.php?id=99" class="coursename">
                    Compiladores
                </a>
            </div>
        </html>
    "#;

    let synced_count = crawler.sync_from_dashboard_html(dashboard_html).unwrap();
    assert_eq!(synced_count, 1);

    let courses = db.get_courses().unwrap();
    assert_eq!(courses.len(), 1);
    assert_eq!(courses[0].id, 99);

    let course_html = r#"
        <html>
            <li id="section-10" class="section" data-id="9910">
                <span class="sectionname">Módulo 1</span>
                <ul class="section img-text">
                    <li id="module-1" class="activity assign">
                        <a href="https://moodle.if.edu.br/mod/assign/view.php?id=1"><span class="instancename">Trabalho</span></a>
                    </li>
                </ul>
            </li>
        </html>
    "#;

    let (secs, acts) = crawler.sync_from_course_html(99, course_html).unwrap();
    assert_eq!(secs, 1);
    assert_eq!(acts, 1);

    let sections = db.get_sections_by_course(99).unwrap();
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].name, "Módulo 1");

    let activities = db.get_activities_by_section(9910).unwrap();
    assert_eq!(activities.len(), 1);
    assert_eq!(activities[0].title, "Trabalho");
}

#[test]
fn test_sync_from_ajax_json_flow() {
    let db = Database::open_in_memory().unwrap();
    let client = MoodleClient::new("https://moodle2.jcr.ifsp.edu.br".to_string()).unwrap();
    let crawler = CourseCrawler::new(db.clone(), client);

    let ajax_json = r#"[{"error":false,"data":{"courses":[{"id":86,"fullname":"BANCO DE DADOS 1","shortname":"JCRBDD1","summary":""}]}}]"#;
    let synced = crawler.sync_from_ajax_courses_json(ajax_json).unwrap();
    assert_eq!(synced, 1);

    let courses = db.get_courses().unwrap();
    assert_eq!(courses.len(), 1);
    assert_eq!(courses[0].id, 86);
    assert_eq!(courses[0].fullname, "BANCO DE DADOS 1");
}

/// Regressão: com sessão expirada, `/my/` redireciona ao login mas a raiz `/` responde 200
/// como visitante. Isso não pode ser tratado como "sincronização bem-sucedida com 0 cursos".
#[test]
fn test_session_rejected_when_only_public_root_answers() {
    assert!(is_session_rejected(true, 1, 0));
    assert!(is_session_rejected(true, 0, 0));
    assert!(!is_session_rejected(false, 1, 0));
    assert!(!is_session_rejected(true, 1, 3));
}

#[tokio::test]
async fn test_sync_all_without_session_fails() {
    let db = Database::open_in_memory().unwrap();
    let client = MoodleClient::new("https://moodle.if.edu.br".to_string()).unwrap();
    let crawler = CourseCrawler::new(db, client);
    let result = crawler.sync_all().await;
    assert!(matches!(result, Err(SpofError::Authentication(_))));
}

#[tokio::test]
async fn test_download_activity_requires_session_and_existing_activity() {
    let db = Database::open_in_memory().unwrap();
    let anonymous_client = MoodleClient::new("https://moodle.if.edu.br".to_string()).unwrap();
    let anonymous_crawler = CourseCrawler::new(db.clone(), anonymous_client);
    let no_session = anonymous_crawler.download_activity(1, false).await;
    assert!(matches!(no_session, Err(SpofError::Authentication(_))));

    let session =
        crate::auth::MoodleSession::new("https://moodle.if.edu.br".to_string(), "abc".to_string());
    let authed_client = MoodleClient::new("https://moodle.if.edu.br".to_string())
        .unwrap()
        .with_session(session);
    let authed_crawler = CourseCrawler::new(db, authed_client)
        .with_cache_dir(std::env::temp_dir().join("0spof_test_cache"));
    let missing = authed_crawler.download_activity(424242, false).await;
    assert!(matches!(missing, Err(SpofError::Validation(_))));
}

#[test]
fn test_default_cache_dir_is_always_absolute() {
    use std::ffi::OsString;
    let cwd = || Some(PathBuf::from("/work/dir"));
    // SPOF_CACHE_DIR relativo é resolvido contra o cwd.
    let env = |k: &str| (k == "SPOF_CACHE_DIR").then(|| OsString::from("rel"));
    assert_eq!(
        cache_dir_from_env(env, cwd()),
        PathBuf::from("/work/dir/rel")
    );
    // Ambiente vazio: fallback relativo `0spof_cache` também é absolutizado.
    assert_eq!(
        cache_dir_from_env(|_| None, cwd()),
        PathBuf::from("/work/dir/0spof_cache")
    );
    // SPOF_CACHE_DIR absoluto passa intacto.
    let env = |k: &str| (k == "SPOF_CACHE_DIR").then(|| OsString::from("/abs/c"));
    assert_eq!(cache_dir_from_env(env, cwd()), PathBuf::from("/abs/c"));
    // Sem cwd: devolve o valor como veio (sem pânico).
    assert_eq!(
        cache_dir_from_env(|_| None, None),
        PathBuf::from("0spof_cache")
    );
    // A função real continua absoluta.
    assert!(default_cache_dir().is_absolute());
}

#[test]
fn test_apply_assignment_html_updates_existing_description_and_returns_pdf_attachment() {
    let db = Database::open_in_memory().unwrap();
    let client = MoodleClient::new("https://moodle.if.edu.br".to_string()).unwrap();
    let crawler = CourseCrawler::new(db.clone(), client);
    crawler
        .sync_from_dashboard_html(
            r#"<a href="https://moodle.if.edu.br/course/view.php?id=1">Disciplina 1</a>"#,
        )
        .unwrap();

    let course_html = r#"
        <html>
            <li id="section-1" class="section" data-id="1001">
                <span class="sectionname">Semana 1</span>
                <ul class="section">
                    <li id="module-10" class="activity assign">
                        <a href="https://moodle.if.edu.br/mod/assign/view.php?id=10"><span class="instancename">Projeto 1</span></a>
                        <div class="activity-altcontent"><p>Resumo parcial</p></div>
                    </li>
                </ul>
            </li>
        </html>
    "#;
    crawler.sync_from_course_html(1, course_html).unwrap();

    let assign_html = r#"
        <html>
            <h2>Projeto 1</h2>
            <div id="intro"><p>Enunciado completo atualizado.</p></div>
            <div class="introattachments">
                <a href="https://moodle.if.edu.br/pluginfile.php/9/mod_assign/introattachment/0/roteiro.pdf">roteiro.pdf</a>
            </div>
        </html>
    "#;
    let attachments = crawler.apply_assignment_html(10, assign_html);
    assert_eq!(attachments.len(), 1);
    assert_eq!(
        assignment_parser::select_primary_attachment_url(&attachments),
        Some("https://moodle.if.edu.br/pluginfile.php/9/mod_assign/introattachment/0/roteiro.pdf")
    );

    let act = db.get_activity(10).unwrap().unwrap();
    let desc = act.description.unwrap();
    assert!(desc.contains("Enunciado completo atualizado."));
    assert!(desc.contains("roteiro.pdf"));
    assert!(!desc.contains("Resumo parcial"));
}

#[test]
fn test_apply_forum_discussions_saves_announcements_and_pdf_attachments() {
    let db = Database::open_in_memory().unwrap();
    let client = MoodleClient::new("https://moodle.if.edu.br".to_string()).unwrap();
    let crawler = CourseCrawler::new(db.clone(), client);
    crawler
        .sync_from_dashboard_html(
            r#"<a href="https://moodle.if.edu.br/course/view.php?id=1">Disciplina 1</a>"#,
        )
        .unwrap();

    let course_html = r#"
        <html>
            <li id="section-0" class="section" data-id="1000">
                <span class="sectionname">Geral</span>
                <ul class="section">
                    <li id="module-20" class="activity forum">
                        <a href="https://moodle.if.edu.br/mod/forum/view.php?id=20"><span class="instancename">Avisos</span></a>
                    </li>
                </ul>
            </li>
        </html>
    "#;
    crawler.sync_from_course_html(1, course_html).unwrap();

    let forum_html = r#"
        <table class="discussion-list"><tbody>
            <tr class="discussion">
                <th class="topic"><a href="https://moodle.if.edu.br/mod/forum/discuss.php?d=501">Semana de provas</a></th>
                <td class="author">Prof. Ana</td>
                <td class="lastpost"><time>1 dez 2026</time></td>
            </tr>
        </tbody></table>
    "#;
    let disc_html = r#"
        <article class="forum-post-container">
            <div class="post-content-container"><p>Confira as salas no anexo.</p></div>
            <div class="attachments">
                <a href="https://moodle.if.edu.br/pluginfile.php/5/mod_forum/attachment/9/salas.pdf">salas.pdf</a>
            </div>
        </article>
    "#;
    let discussions = forum_parser::parse_forum_discussions(forum_html);
    let posts = forum_parser::parse_forum_discussion_posts(disc_html);
    let attachments = crawler.apply_forum_discussions(20, &[(discussions[0].clone(), posts)]);
    assert_eq!(attachments.len(), 1);
    assert_eq!(
        assignment_parser::select_primary_attachment_url(&attachments),
        Some("https://moodle.if.edu.br/pluginfile.php/5/mod_forum/attachment/9/salas.pdf")
    );

    let act = db.get_activity(20).unwrap().unwrap();
    let desc = act.description.unwrap();
    assert!(desc.contains("Semana de provas"));
    assert!(desc.contains("Confira as salas no anexo."));
    assert!(desc.contains("salas.pdf"));
}

#[test]
fn test_order_attachments_pdf_first_and_distinct_titles() {
    let links = vec![
        AttachmentLink {
            url: "https://moodle/a/anexo.png".into(),
            label: "anexo.png".into(),
        },
        AttachmentLink {
            url: "https://moodle/a/roteiro.pdf?forcedownload=1".into(),
            label: "roteiro.pdf".into(),
        },
        AttachmentLink {
            url: "https://moodle/b/anexo.png".into(),
            label: "anexo.png".into(),
        },
    ];

    let ordered = order_attachments_pdf_first(&links);
    assert_eq!(
        ordered.iter().map(|a| a.url.as_str()).collect::<Vec<_>>(),
        vec![
            "https://moodle/a/roteiro.pdf?forcedownload=1",
            "https://moodle/a/anexo.png",
            "https://moodle/b/anexo.png",
        ]
    );

    let mut used = std::collections::HashSet::new();
    let t1 = distinct_attachment_title(&ordered[0].label, &ordered[0].url, "Tarefa", &mut used);
    let t2 = distinct_attachment_title(&ordered[1].label, &ordered[1].url, "Tarefa", &mut used);
    let t3 = distinct_attachment_title(&ordered[2].label, &ordered[2].url, "Tarefa", &mut used);
    assert_eq!(t1, "roteiro");
    assert_eq!(t2, "anexo");
    assert_eq!(t3, "anexo_2");
}

#[test]
fn test_apply_folder_html_saves_intro_and_returns_all_files() {
    let db = Database::open_in_memory().unwrap();
    let client = MoodleClient::new("https://moodle.if.edu.br".to_string()).unwrap();
    let crawler = CourseCrawler::new(db.clone(), client);
    crawler
        .sync_from_dashboard_html(
            r#"<a href="https://moodle.if.edu.br/course/view.php?id=1">Disciplina 1</a>"#,
        )
        .unwrap();

    let course_html = r#"
        <html>
            <li id="section-1" class="section" data-id="1001">
                <span class="sectionname">Semana 1</span>
                <ul class="section">
                    <li id="module-30" class="activity folder">
                        <a href="https://moodle.if.edu.br/mod/folder/view.php?id=30"><span class="instancename">Pasta de Slides</span></a>
                    </li>
                </ul>
            </li>
        </html>
    "#;
    crawler.sync_from_course_html(1, course_html).unwrap();

    let folder_html = r#"
        <div role="main">
            <div id="intro"><p>Slides e códigos das aulas.</p></div>
            <div class="foldertree">
                <a href="https://moodle.if.edu.br/pluginfile.php/1/mod_folder/content/0/aula1.pdf"><span class="fp-filename">aula1.pdf</span></a>
                <a href="https://moodle.if.edu.br/pluginfile.php/1/mod_folder/content/0/aula2.pdf"><span class="fp-filename">aula2.pdf</span></a>
                <a href="https://moodle.if.edu.br/pluginfile.php/1/mod_folder/content/0/codigos.zip"><span class="fp-filename">codigos.zip</span></a>
            </div>
        </div>
    "#;
    let files = crawler.apply_folder_html(30, folder_html);
    assert_eq!(files.len(), 3);
    assert_eq!(files[0].label, "aula1.pdf");
    assert_eq!(files[1].label, "aula2.pdf");
    assert_eq!(files[2].label, "codigos.zip");

    let act = db.get_activity(30).unwrap().unwrap();
    assert!(act
        .description
        .as_deref()
        .unwrap()
        .contains("Slides e códigos das aulas."));
}

#[test]
fn test_apply_page_html_saves_html_file_even_when_pluginfile_link_exists() {
    let dir = tempfile::TempDir::new().unwrap();
    let db = Database::open_in_memory().unwrap();
    let client = MoodleClient::new("https://moodle.if.edu.br".to_string()).unwrap();
    let crawler = CourseCrawler::new(db.clone(), client).with_cache_dir(dir.path().to_path_buf());
    crawler
        .sync_from_dashboard_html(
            r#"<a href="https://moodle.if.edu.br/course/view.php?id=1">Disciplina 1</a>"#,
        )
        .unwrap();

    let course_html = r#"
        <html>
            <li id="section-1" class="section" data-id="1001">
                <span class="sectionname">Semana 1</span>
                <ul class="section">
                    <li id="module-40" class="activity page">
                        <a href="https://moodle.if.edu.br/mod/page/view.php?id=40"><span class="instancename">Leitura Obrigatória</span></a>
                    </li>
                </ul>
            </li>
        </html>
    "#;
    crawler.sync_from_course_html(1, course_html).unwrap();

    let act = db.get_activity(40).unwrap().unwrap();
    let page_html = r#"
        <html>
            <div role="main">
                <h2>Leitura Obrigatória</h2>
                <div class="box generalbox">
                    <p>Texto completo da página que nunca deve ser descartado.</p>
                    <a href="https://moodle.if.edu.br/pluginfile.php/1/mod_page/content/0/apoio.pdf">apoio.pdf</a>
                </div>
            </div>
        </html>
    "#;

    let (saved_path, attachments) = crawler.apply_page_html(&act, page_html).unwrap();
    assert!(saved_path.ends_with(".html"));
    let disk_html = std::fs::read_to_string(&saved_path).unwrap();
    assert!(disk_html.contains("Texto completo da página que nunca deve ser descartado."));
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0].label, "apoio.pdf");

    let updated = db.get_activity(40).unwrap().unwrap();
    assert_eq!(
        updated.local_file_path.as_deref(),
        Some(saved_path.as_str())
    );
    assert_eq!(updated.content_mime.as_deref(), Some("text/html"));
}

#[test]
fn test_apply_interactive_module_html_saves_quiz_due_date_description_and_html() {
    let dir = tempfile::TempDir::new().unwrap();
    let db = Database::open_in_memory().unwrap();
    let client = MoodleClient::new("https://moodle.if.edu.br".to_string()).unwrap();
    let crawler = CourseCrawler::new(db.clone(), client).with_cache_dir(dir.path().to_path_buf());
    crawler
        .sync_from_dashboard_html(
            r#"<a href="https://moodle.if.edu.br/course/view.php?id=1">Disciplina 1</a>"#,
        )
        .unwrap();

    let course_html = r#"
        <html>
            <li id="section-1" class="section" data-id="1001">
                <span class="sectionname">Semana 1</span>
                <ul class="section">
                    <li id="module-60" class="activity quiz">
                        <a href="https://moodle.if.edu.br/mod/quiz/view.php?id=60"><span class="instancename">Prova 1</span></a>
                    </li>
                </ul>
            </li>
        </html>
    "#;
    crawler.sync_from_course_html(1, course_html).unwrap();

    let act = db.get_activity(60).unwrap().unwrap();
    let quiz_html = r#"
        <html>
            <div role="main">
                <h2>Prova 1</h2>
                <div class="activity-dates">
                    <div><strong>Fecha:</strong> 22/12/2026 23:59</div>
                </div>
                <div id="intro"><p>Leia o enunciado com calma.</p></div>
                <table class="quizattemptsummary"><tr><td>Tentativa 1</td><td>Finalizada</td></tr></table>
            </div>
        </html>
    "#;

    let (saved_path, _) = crawler
        .apply_interactive_module_html(&act, quiz_html)
        .unwrap();
    assert!(saved_path.ends_with(".html"));
    let disk_html = std::fs::read_to_string(&saved_path).unwrap();
    assert!(disk_html.contains("Tentativa 1"));

    let updated = db.get_activity(60).unwrap().unwrap();
    assert!(updated.due_date.is_some());
    assert!(updated
        .description
        .as_deref()
        .unwrap()
        .contains("Leia o enunciado com calma."));
    assert_eq!(updated.content_mime.as_deref(), Some("text/html"));
}

fn course(id: i64, is_muted: bool) -> Course {
    Course {
        id,
        fullname: format!("Disciplina {id}"),
        shortname: format!("D{id}"),
        summary: None,
        last_synced_at: None,
        is_muted,
    }
}

#[test]
fn sync_options_default_skips_muted_courses() {
    assert!(SyncOptions::default().skip_muted_courses);
}

#[test]
fn courses_to_crawl_skips_muted_only_when_enabled() {
    let all = vec![course(1, false), course(2, true), course(3, false)];

    let skipping = courses_to_crawl(
        all.clone(),
        &SyncOptions {
            skip_muted_courses: true,
            ..SyncOptions::default()
        },
    );
    let ids: Vec<i64> = skipping.iter().map(|c| c.id).collect();
    assert_eq!(ids, vec![1, 3]);

    let everything = courses_to_crawl(
        all,
        &SyncOptions {
            skip_muted_courses: false,
            ..SyncOptions::default()
        },
    );
    let ids: Vec<i64> = everything.iter().map(|c| c.id).collect();
    assert_eq!(ids, vec![1, 2, 3]);
}

#[test]
fn crawler_with_options_keeps_the_given_options() {
    let db = Database::open_in_memory().unwrap();
    let client = MoodleClient::new("https://moodle.if.edu.br".to_string()).unwrap();
    let opts = SyncOptions {
        skip_muted_courses: false,
        full: true,
    };
    let crawler = CourseCrawler::new(db, client).with_options(opts);
    assert_eq!(crawler.options, opts);
}

async fn run_sync_with_muted_course(skip_muted_courses: bool) -> FakeMoodle {
    // o parser do painel só lê o id da URL; o host dos links não importa
    let fake = FakeMoodle::start(vec![
        (
            "/my/courses.php".to_string(),
            dashboard_with("https://moodle.invalid", &[1, 2]),
        ),
        (
            "/course/view.php?id=1".to_string(),
            "<html></html>".to_string(),
        ),
        (
            "/course/view.php?id=2".to_string(),
            "<html></html>".to_string(),
        ),
    ]);

    let db = Database::open_in_memory().unwrap();
    db.upsert_course(&course(2, false)).unwrap();
    db.set_course_muted(2, true).unwrap();

    let session = MoodleSession::new(fake.base_url.clone(), "abc".to_string());
    let client = MoodleClient::new(fake.base_url.clone())
        .unwrap()
        .with_session(session);
    let tmp = tempfile::tempdir().unwrap();
    let crawler = CourseCrawler::new(db.clone(), client)
        .with_cache_dir(tmp.path().to_path_buf())
        .with_options(SyncOptions {
            skip_muted_courses,
            ..SyncOptions::default()
        });
    let summary = crawler.sync_all().await.unwrap();
    assert_eq!(
        summary.courses_synced, 2,
        "o painel continua atualizando as duas"
    );
    assert!(
        db.get_course(2).unwrap().unwrap().is_muted,
        "sync não desfaz o silêncio"
    );
    fake
}

#[tokio::test]
async fn sync_all_does_not_open_muted_course_when_skipping() {
    let fake = run_sync_with_muted_course(true).await;
    assert!(fake.hit("/course/view.php?id=1"));
    assert!(
        !fake.hit("/course/view.php?id=2"),
        "disciplina silenciada não deve ser aberta: {:?}",
        fake.hits.lock().unwrap()
    );
}

#[tokio::test]
async fn sync_all_opens_muted_course_when_option_disabled() {
    let fake = run_sync_with_muted_course(false).await;
    assert!(fake.hit("/course/view.php?id=1"));
    assert!(fake.hit("/course/view.php?id=2"));
}

fn forum_list_html(base: &str, rows: &[(i64, &str)]) -> String {
    let rows: String = rows
        .iter()
        .map(|(d, lastpost)| {
            format!(
                r#"<tr class="discussion"><th class="topic"><a href="{base}/mod/forum/discuss.php?d={d}">Aviso {d}</a></th><td class="author">Prof</td><td class="lastpost"><a href="{base}/mod/forum/discuss.php?d={d}{lastpost}">2 dez 2026</a></td></tr>"#
            )
        })
        .collect();
    format!("<html><table>{rows}</table></html>")
}

fn discussion_html(text: &str) -> String {
    format!(
        r#"<article class="forum-post-container"><h3 data-region="post-subject">Aviso</h3><div class="post-content-container"><p>{text}</p></div></article>"#
    )
}

/// Painel com a disciplina 1, cuja página tem um fórum (atividade 50) com dois tópicos.
fn forum_moodle() -> FakeMoodle {
    let fake = FakeMoodle::start(vec![]);
    let base = fake.base_url.clone();
    fake.set_route("/my/courses.php", dashboard_with(&base, &[1]));
    fake.set_route(
        "/course/view.php?id=1",
        format!(
            r#"<html><li id="section-1" class="section" data-id="10"><span class="sectionname">S1</span><ul><li id="module-50" class="activity forum"><a href="{base}/mod/forum/view.php?id=50"><span class="instancename">Avisos</span></a></li></ul></li></html>"#
        ),
    );
    fake.set_route(
        "/mod/forum/view.php?id=50",
        forum_list_html(&base, &[(1, "#p1"), (2, "#p2")]),
    );
    fake.set_route("/mod/forum/discuss.php?d=1", discussion_html("primeiro"));
    fake.set_route("/mod/forum/discuss.php?d=2", discussion_html("segundo"));
    fake
}

fn forum_crawler(db: &Database, fake: &FakeMoodle, cache: &std::path::Path) -> CourseCrawler {
    let session = MoodleSession::new(fake.base_url.clone(), "abc".to_string());
    let client = MoodleClient::new(fake.base_url.clone())
        .unwrap()
        .with_session(session);
    CourseCrawler::new(db.clone(), client).with_cache_dir(cache.to_path_buf())
}

#[tokio::test]
async fn sync_does_not_reopen_unchanged_forum_discussions() {
    let fake = forum_moodle();
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&db, &fake, tmp.path());

    crawler.sync_all().await.unwrap();
    assert!(fake.hit("/mod/forum/discuss.php?d=1"));
    assert!(fake.hit("/mod/forum/discuss.php?d=2"));

    // nada mudou: a lista é relida, os tópicos não
    fake.clear_hits();
    crawler.sync_all().await.unwrap();
    assert!(fake.hit("/mod/forum/view.php?id=50"));
    assert!(!fake.hit("/mod/forum/discuss.php?d=1"));
    assert!(!fake.hit("/mod/forum/discuss.php?d=2"));
    let desc = db.get_activity(50).unwrap().unwrap().description.unwrap();
    assert!(
        desc.contains("primeiro") && desc.contains("segundo"),
        "o aviso continua montado com os posts do cache: {desc}"
    );

    // resposta nova no tópico 2 (âncora do último post muda): só ele é reaberto
    let base = fake.base_url.clone();
    fake.set_route(
        "/mod/forum/view.php?id=50",
        forum_list_html(&base, &[(1, "#p1"), (2, "#p9")]),
    );
    fake.set_route(
        "/mod/forum/discuss.php?d=2",
        discussion_html("segundo editado"),
    );
    fake.clear_hits();
    crawler.sync_all().await.unwrap();
    assert!(!fake.hit("/mod/forum/discuss.php?d=1"));
    assert!(fake.hit("/mod/forum/discuss.php?d=2"));
    let desc = db.get_activity(50).unwrap().unwrap().description.unwrap();
    assert!(desc.contains("segundo editado"), "{desc}");
}

#[tokio::test]
async fn failed_discussion_is_reopened_next_sync() {
    let fake = forum_moodle();
    fake.set_route("/mod/forum/discuss.php?d=2", String::new());
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&db, &fake, tmp.path());

    // tópico 2 veio vazio (nenhum post lido): não pode ficar no cache
    crawler.sync_all().await.unwrap();
    fake.set_route("/mod/forum/discuss.php?d=2", discussion_html("segundo"));
    fake.clear_hits();
    crawler.sync_all().await.unwrap();
    assert!(!fake.hit("/mod/forum/discuss.php?d=1"));
    assert!(fake.hit("/mod/forum/discuss.php?d=2"));
}

#[tokio::test]
async fn manual_forum_download_always_reopens_discussions() {
    let fake = forum_moodle();
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&db, &fake, tmp.path());
    crawler.sync_all().await.unwrap();

    fake.clear_hits();
    // sem anexos o download manual devolve erro, mas os tópicos precisam ter sido reabertos
    let _ = crawler.download_activity(50, false).await;
    assert!(fake.hit("/mod/forum/discuss.php?d=1"));
    assert!(fake.hit("/mod/forum/discuss.php?d=2"));
}

fn assign(is_submitted: bool, due_date: Option<chrono::DateTime<chrono::Utc>>) -> Activity {
    Activity {
        id: 60,
        section_id: 10,
        title: "Trabalho".into(),
        activity_type: ActivityType::Assign,
        url: None,
        description: None,
        local_file_path: None,
        content_mime: None,
        due_date,
        is_submitted,
    }
}

#[test]
fn can_skip_assignment_only_submitted_closed_and_checked_here_in_standard_sync() {
    let now = chrono::Utc::now();
    let past = Some(now - chrono::Duration::days(1));
    let future = Some(now + chrono::Duration::days(1));
    let std_opts = SyncOptions::default();
    let full = SyncOptions {
        full: true,
        ..SyncOptions::default()
    };

    assert!(can_skip_assignment(
        &assign(true, past),
        now,
        &std_opts,
        true
    ));
    assert!(
        !can_skip_assignment(&assign(true, past), now, &std_opts, false),
        "nunca aberta neste aparelho (pareamento/backup)"
    );
    assert!(
        !can_skip_assignment(&assign(true, past), now, &full, true),
        "completa recheca"
    );
    assert!(
        !can_skip_assignment(&assign(false, past), now, &std_opts, true),
        "não entregue"
    );
    assert!(
        !can_skip_assignment(&assign(true, future), now, &std_opts, true),
        "ainda aberta"
    );
    assert!(
        !can_skip_assignment(&assign(true, None), now, &std_opts, true),
        "sem prazo"
    );
    let mut forum = assign(true, past);
    forum.activity_type = ActivityType::Forum;
    assert!(
        !can_skip_assignment(&forum, now, &std_opts, true),
        "só tarefas"
    );
}

/// Disciplina 1 com a tarefa 60 (entregue, prazo em 2020) e a tarefa 61 (não entregue, 2020).
fn assign_moodle() -> FakeMoodle {
    let fake = FakeMoodle::start(vec![]);
    let base = fake.base_url.clone();
    fake.set_route("/my/courses.php", dashboard_with(&base, &[1]));
    fake.set_route(
        "/course/view.php?id=1",
        format!(
            r#"<html><li id="section-1" class="section" data-id="10"><span class="sectionname">S1</span><ul>
            <li id="module-60" class="activity assign"><a href="{base}/mod/assign/view.php?id=60"><span class="instancename">Entregue</span></a></li>
            <li id="module-61" class="activity assign"><a href="{base}/mod/assign/view.php?id=61"><span class="instancename">Pendente</span></a></li>
            </ul></li></html>"#
        ),
    );
    let page = |status: &str| {
        format!(
            r#"<html><h2>Tarefa</h2><div class="submissionstatustable"><table class="generaltable">
            <tr><th>Status de envio</th><td>{status}</td></tr>
            <tr><th>Data de entrega</th><td>quarta, 12 nov. 2020, 23:59</td></tr>
            </table></div></html>"#
        )
    };
    fake.set_route(
        "/mod/assign/view.php?id=60",
        page("Submetido para avaliação"),
    );
    fake.set_route("/mod/assign/view.php?id=61", page("Nenhum envio"));
    fake
}

#[tokio::test]
async fn standard_sync_skips_submitted_closed_assignment_full_sync_rechecks() {
    let fake = assign_moodle();
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&db, &fake, tmp.path());

    // 1ª sync: ainda não se sabe que foi entregue, então abre as duas
    crawler.sync_all().await.unwrap();
    assert!(fake.hit("/mod/assign/view.php?id=60"));
    assert!(fake.hit("/mod/assign/view.php?id=61"));
    let stored = db.get_activity(60).unwrap().unwrap();
    assert!(stored.is_submitted && stored.due_date.is_some());

    // padrão: a entregue e encerrada fica de fora; a pendente continua sendo checada
    fake.clear_hits();
    crawler.sync_all().await.unwrap();
    assert!(!fake.hit("/mod/assign/view.php?id=60"));
    assert!(fake.hit("/mod/assign/view.php?id=61"));

    // completa: recheca a entregue também
    fake.clear_hits();
    let full = forum_crawler(&db, &fake, tmp.path()).with_options(SyncOptions {
        full: true,
        ..SyncOptions::default()
    });
    full.sync_all().await.unwrap();
    assert!(fake.hit("/mod/assign/view.php?id=60"));
    assert!(fake.hit("/mod/assign/view.php?id=61"));
}

#[tokio::test]
async fn full_sync_reopens_unchanged_forum_discussions() {
    let fake = forum_moodle();
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    forum_crawler(&db, &fake, tmp.path())
        .sync_all()
        .await
        .unwrap();

    fake.clear_hits();
    forum_crawler(&db, &fake, tmp.path())
        .with_options(SyncOptions {
            full: true,
            ..SyncOptions::default()
        })
        .sync_all()
        .await
        .unwrap();
    assert!(fake.hit("/mod/forum/discuss.php?d=1"));
    assert!(fake.hit("/mod/forum/discuss.php?d=2"));
}

const ENUNCIADO: &str = "/pluginfile.php/1/mod_assign/introattachment/0/enunciado.pdf";

/// Tarefa 60 entregue e encerrada, com um PDF de enunciado servido em `host`.
fn assign_with_attachment(fake: &FakeMoodle, host: &str) {
    fake.set_route(
        "/mod/assign/view.php?id=60",
        format!(
            r#"<html><h2>T</h2><table class="generaltable"><tr><th>Status de envio</th><td>Submetido para avaliação</td></tr><tr><th>Data de entrega</th><td>quarta, 12 nov. 2020, 23:59</td></tr></table><div id="intro"><a href="{host}{ENUNCIADO}">enunciado.pdf</a></div></html>"#
        ),
    );
}

#[tokio::test]
async fn paired_device_downloads_closed_assignment_once_then_skips() {
    let fake = assign_moodle();
    let base = fake.base_url.clone();
    assign_with_attachment(&fake, &base);
    fake.set_route(ENUNCIADO, "%PDF-1.4 x".into());

    // o PC já sabe que a tarefa foi entregue e encerrou; o celular recebe isso pelo pareamento
    let pc = Database::open_in_memory().unwrap();
    pc.upsert_course(&course(1, false)).unwrap();
    pc.upsert_section(&crate::models::Section {
        id: 10,
        course_id: 1,
        name: "S1".into(),
        summary: None,
        activities: vec![],
    })
    .unwrap();
    let mut a = assign(true, Some(chrono::Utc::now() - chrono::Duration::days(400)));
    a.url = Some(format!("{base}/mod/assign/view.php?id=60"));
    pc.upsert_activity(&a).unwrap();
    let phone = Database::open_in_memory().unwrap();
    phone
        .apply_snapshot(&pc.sync_snapshot("PC").unwrap())
        .unwrap();

    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&phone, &fake, tmp.path());
    crawler.sync_all().await.unwrap();
    assert!(
        fake.hit("/mod/assign/view.php?id=60"),
        "1ª vez neste aparelho abre"
    );
    assert_eq!(
        phone.get_activity_files(60).unwrap().len(),
        1,
        "e baixa o anexo"
    );

    fake.clear_hits();
    crawler.sync_all().await.unwrap();
    assert!(
        !fake.hit("/mod/assign/view.php?id=60"),
        "depois disso, pula"
    );
}

#[tokio::test]
async fn failed_attachment_download_keeps_closed_assignment_in_standard_sync() {
    let fake = assign_moodle();
    // na 1ª sync o servidor do PDF recusa a conexão (porta fechada): o download falha
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_host = format!("http://{}", dead.local_addr().unwrap());
    drop(dead);
    assign_with_attachment(&fake, &dead_host);
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&db, &fake, tmp.path());
    crawler.sync_all().await.unwrap();
    assert!(db.get_activity_files(60).unwrap().is_empty());

    // o PDF volta ao ar
    let base = fake.base_url.clone();
    assign_with_attachment(&fake, &base);
    fake.set_route(ENUNCIADO, "%PDF-1.4 x".into());
    fake.clear_hits();
    crawler.sync_all().await.unwrap();
    assert!(
        fake.hit("/mod/assign/view.php?id=60"),
        "anexo falhou: reabre"
    );
    assert_eq!(db.get_activity_files(60).unwrap().len(), 1);

    fake.clear_hits();
    crawler.sync_all().await.unwrap();
    assert!(!fake.hit("/mod/assign/view.php?id=60"));
}

#[test]
fn wipe_all_data_forgets_assignment_marks() {
    let db = Database::open_in_memory().unwrap();
    db.meta_set(&assign_checked_key(60), "1").unwrap();
    db.wipe_all_data().unwrap();
    assert!(db.meta_get(&assign_checked_key(60)).unwrap().is_none());
}

/// Disciplina 1 com uma página (70) e a tarefa 60, as duas respondendo com erro HTTP.
fn error_pages_moodle() -> FakeMoodle {
    let fake = FakeMoodle::start(vec![]);
    let base = fake.base_url.clone();
    fake.set_route("/my/courses.php", dashboard_with(&base, &[1]));
    fake.set_route(
        "/course/view.php?id=1",
        format!(
            r#"<html><li id="section-1" class="section" data-id="10"><span class="sectionname">S1</span><ul>
            <li id="module-70" class="activity page"><a href="{base}/mod/page/view.php?id=70"><span class="instancename">Leitura</span></a></li>
            <li id="module-60" class="activity assign"><a href="{base}/mod/assign/view.php?id=60"><span class="instancename">Tarefa</span></a></li>
            </ul></li></html>"#
        ),
    );
    fake.set_route_status(
        "/mod/page/view.php?id=70",
        500,
        "<html><body><div class=\"errorbox\">Erro interno do Moodle</div></body></html>".into(),
    );
    fake.set_route_status(
        "/mod/assign/view.php?id=60",
        503,
        "<html><body>Manutenção</body></html>".into(),
    );
    fake
}

/// Regressão #327: página de erro não vira conteúdo offline nem "desfaz" a entrega.
#[tokio::test]
async fn sync_ignores_http_error_pages() {
    let fake = error_pages_moodle();
    let db = Database::open_in_memory().unwrap();
    db.upsert_course(&course(1, false)).unwrap();
    db.upsert_section(&crate::models::Section {
        id: 10,
        course_id: 1,
        name: "S1".into(),
        summary: None,
        activities: vec![],
    })
    .unwrap();
    // tarefa que este aparelho já sabe entregue, prazo ainda aberto (precisa ser checada)
    let mut a = assign(true, Some(chrono::Utc::now() + chrono::Duration::days(3)));
    a.url = Some(format!("{}/mod/assign/view.php?id=60", fake.base_url));
    db.upsert_activity(&a).unwrap();

    let tmp = tempfile::tempdir().unwrap();
    forum_crawler(&db, &fake, tmp.path())
        .sync_all()
        .await
        .unwrap();
    assert!(fake.hit("/mod/page/view.php?id=70"));
    assert!(fake.hit("/mod/assign/view.php?id=60"));

    assert!(
        db.get_activity_files(70).unwrap().is_empty(),
        "página de erro não pode ser salva como conteúdo offline"
    );
    assert!(
        db.get_activity(60).unwrap().unwrap().is_submitted,
        "a página de manutenção não pode marcar a tarefa como não entregue"
    );
}

#[tokio::test]
async fn manual_download_reports_http_error() {
    let fake = error_pages_moodle();
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&db, &fake, tmp.path());
    crawler.sync_all().await.unwrap();

    let err = crawler.download_activity(70, false).await.unwrap_err();
    assert!(err.to_string().contains("HTTP 500"), "{err}");
    assert!(db.get_activity_files(70).unwrap().is_empty());
}

/// Tarefa 60 (entregue, prazo em 2020) com dois anexos: `sumiu.pdf` e `ok.pdf`.
fn assign_two_attachments(fake: &FakeMoodle) {
    let base = fake.base_url.clone();
    fake.set_route(
        "/mod/assign/view.php?id=60",
        format!(
            r#"<html><h2>T</h2><table class="generaltable"><tr><th>Status de envio</th><td>Submetido para avaliação</td></tr><tr><th>Data de entrega</th><td>quarta, 12 nov. 2020, 23:59</td></tr></table><div id="intro"><a href="{base}/pluginfile.php/1/a/sumiu.pdf">sumiu.pdf</a> <a href="{base}/pluginfile.php/1/a/ok.pdf">ok.pdf</a></div></html>"#
        ),
    );
}

/// Revisão do #68: um anexo com erro HTTP não pode impedir os outros.
#[tokio::test]
async fn broken_attachment_does_not_block_the_others() {
    let fake = assign_moodle();
    assign_two_attachments(&fake);
    fake.set_route("/pluginfile.php/1/a/ok.pdf", "%PDF-1.4 x".into());
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&db, &fake, tmp.path());

    crawler.sync_all().await.unwrap();
    let labels: Vec<String> = db
        .get_activity_files(60)
        .unwrap()
        .into_iter()
        .map(|f| f.label)
        .collect();
    assert_eq!(
        labels,
        vec!["ok.pdf".to_string()],
        "só o válido, sem lixo do 404"
    );
    assert!(
        db.meta_get(&assign_checked_key(60)).unwrap().is_none(),
        "com anexo falhando, a tarefa encerrada não é marcada (será reaberta)"
    );

    // o anexo volta: próxima sync reabre, baixa e só então marca
    fake.set_route("/pluginfile.php/1/a/sumiu.pdf", "%PDF-1.4 y".into());
    fake.clear_hits();
    crawler.sync_all().await.unwrap();
    assert!(fake.hit("/mod/assign/view.php?id=60"));
    assert_eq!(db.get_activity_files(60).unwrap().len(), 2);
    assert!(db.meta_get(&assign_checked_key(60)).unwrap().is_some());
}

#[tokio::test]
async fn manual_download_uses_good_attachment_and_reports_when_all_fail() {
    let fake = assign_moodle();
    assign_two_attachments(&fake);
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&db, &fake, tmp.path());
    crawler.sync_all().await.unwrap();

    // os dois fora do ar: o erro diz o status
    let err = crawler.download_activity(60, false).await.unwrap_err();
    assert!(err.to_string().contains("HTTP 404"), "{err}");

    // um volta: o download manual entrega esse
    fake.set_route("/pluginfile.php/1/a/ok.pdf", "%PDF-1.4 x".into());
    let path = crawler.download_activity(60, false).await.unwrap();
    // o falso serve tudo como text/html, então a extensão sai .html; o que importa é ser o `ok`
    assert!(path.contains("60_ok."), "{path}");
}

#[tokio::test]
async fn expired_session_still_aborts_attachment_list() {
    let fake = assign_moodle();
    assign_two_attachments(&fake);
    let login = format!("{}/login/index.php", fake.base_url);
    fake.set_route_status("/pluginfile.php/1/a/sumiu.pdf", 303, login);
    fake.set_route("/login/index.php", "<html>login</html>".into());
    fake.set_route("/pluginfile.php/1/a/ok.pdf", "%PDF-1.4 x".into());
    let db = Database::open_in_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let crawler = forum_crawler(&db, &fake, tmp.path());
    crawler.sync_all().await.unwrap();

    fake.clear_hits();
    let err = crawler.download_activity(60, false).await.unwrap_err();
    assert!(matches!(err, SpofError::Authentication(_)), "{err}");
    assert!(
        !fake.hit("/pluginfile.php/1/a/ok.pdf"),
        "sessão expirada: não adianta tentar os próximos"
    );
}
