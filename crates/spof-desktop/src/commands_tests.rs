use super::*;
use spof_core::models::{Activity, ActivityType, Course, Section};
use std::io::Write;
use tempfile::NamedTempFile;

#[tokio::test]
async fn test_desktop_handlers_flow() {
    let db = Database::open_in_memory().unwrap();
    let state = AppState::new(db.clone());

    // 1. Initial status and session info
    let status = handle_get_system_status(&db).unwrap();
    assert_eq!(status.courses_count, 0);
    assert_eq!(status.active_courses_count, 0);
    assert_eq!(status.muted_courses_count, 0);

    let sess_info = handle_get_session_info(&state);
    assert!(!sess_info.is_authenticated);
    assert!(sess_info.base_url.is_none());

    // 2. Save session
    let saved_sess = handle_save_session(
        &state,
        "https://moodle.ifsp.edu.br".to_string(),
        "cookie12345".to_string(),
    )
    .unwrap();
    assert!(saved_sess.is_authenticated);
    assert_eq!(
        saved_sess.base_url.as_deref(),
        Some("https://moodle.ifsp.edu.br")
    );

    let sess_after = handle_get_session_info(&state);
    assert!(sess_after.is_authenticated);

    // 3. Add course, section and activity, then verify
    let course = Course {
        id: 99,
        fullname: "Compiladores".to_string(),
        shortname: "COMP".to_string(),
        summary: None,
        last_synced_at: None,
        is_muted: false,
    };
    db.upsert_course(&course).unwrap();

    let section = Section {
        id: 990,
        course_id: 99,
        name: "Análise Léxica".to_string(),
        summary: Some("Introdução a autômatos".to_string()),
        activities: Vec::new(),
    };
    db.upsert_section(&section).unwrap();

    let activity = Activity {
        id: 9901,
        section_id: 990,
        title: "Implementar Lexer".to_string(),
        activity_type: ActivityType::Assign,
        url: Some("https://moodle.ifsp.edu.br/mod/assign/view.php?id=9901".to_string()),
        description: Some("Entregar arquivo .rs".to_string()),
        local_file_path: None,
        content_mime: None,
        due_date: None,
        is_submitted: false,
    };
    db.upsert_activity(&activity).unwrap();

    let course_details = handle_get_course_details(&db, 99).unwrap();
    assert_eq!(course_details.len(), 1);
    assert_eq!(course_details[0].activities.len(), 1);
    assert_eq!(course_details[0].activities[0].title, "Implementar Lexer");

    let courses = handle_get_courses(&db).unwrap();
    assert_eq!(courses.len(), 1);
    assert_eq!(courses[0].activities_count, 1);
    assert!(!courses[0].is_muted);

    // Unsubmitted assignment appears in deadlines
    let status_with_deadline = handle_get_system_status(&db).unwrap();
    assert_eq!(status_with_deadline.courses_count, 1);
    assert_eq!(status_with_deadline.active_courses_count, 1);
    assert_eq!(status_with_deadline.muted_courses_count, 0);
    assert_eq!(status_with_deadline.deadlines_count, 1);

    let deadlines = handle_get_upcoming_deadlines(&db).unwrap();
    assert_eq!(deadlines.len(), 1);
    assert_eq!(deadlines[0].id, 9901);
    assert_eq!(deadlines[0].title, "Implementar Lexer");

    // Silence course and verify deadline hiding
    handle_set_course_muted(&db, 99, true).unwrap();
    let status_muted = handle_get_system_status(&db).unwrap();
    assert_eq!(status_muted.active_courses_count, 0);
    assert_eq!(status_muted.muted_courses_count, 1);
    assert_eq!(status_muted.deadlines_count, 0);
    assert!(handle_get_upcoming_deadlines(&db).unwrap().is_empty());

    // Unsilence course
    handle_set_course_muted(&db, 99, false).unwrap();
    assert_eq!(handle_get_upcoming_deadlines(&db).unwrap().len(), 1);

    let mut temp = NamedTempFile::new().unwrap();
    temp.write_all(b"codigo do parser e lexer").unwrap();
    temp.flush().unwrap();

    let enqueue_res = handle_enqueue_submission(&db, 9901, temp.path().to_str().unwrap(), false)
        .await
        .unwrap();

    assert!(enqueue_res.outbox_id > 0);
    assert!(!enqueue_res.file_hash.is_empty());

    let outbox = handle_get_outbox_items(&db).unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].assign_id, 9901);

    let proof = handle_get_submission_proof(&db, enqueue_res.outbox_id).unwrap();
    assert_eq!(proof.assign_id, 9901);
    assert!(proof.formatted_report.contains("REGISTRO LOCAL DE ARQUIVO"));
}

#[tokio::test]
async fn test_desktop_enqueue_missing_file_error() {
    let db = Database::open_in_memory().unwrap();
    let res = handle_enqueue_submission(&db, 10, "C:/inexistente/arquivo.zip", false).await;
    assert!(res.is_err());
}

#[test]
fn test_desktop_save_session_validation_error() {
    let db = Database::open_in_memory().unwrap();
    let state = AppState::new(db);
    assert!(handle_save_session(&state, "".to_string(), "cookie".to_string()).is_err());
    assert!(handle_save_session(&state, "http://moodle".to_string(), "   ".to_string()).is_err());
}

#[tokio::test]
async fn test_desktop_sync_without_session_error() {
    let db = Database::open_in_memory().unwrap();
    let state = AppState::new(db);
    let res = handle_sync_moodle(&state).await;
    assert!(res.unwrap_err().contains("Nenhuma sessão configurada"));
}

#[tokio::test]
async fn test_desktop_download_without_session_error() {
    let db = Database::open_in_memory().unwrap();
    let state = AppState::new(db);
    let res = handle_download_activity_media(&state, 1, true).await;
    assert!(res.unwrap_err().contains("Sessão Moodle não configurada"));
}

#[test]
fn test_desktop_open_target_rejects_empty() {
    assert!(handle_open_target("   ").is_err());
}

#[test]
fn test_desktop_course_details_empty_course() {
    let db = Database::open_in_memory().unwrap();
    assert!(handle_get_course_details(&db, 404).unwrap().is_empty());
}

#[test]
fn test_desktop_sync_report_and_storage_info_handlers() {
    let db = Database::open_in_memory().unwrap();
    assert!(handle_get_last_sync_report(&db).unwrap().is_none());
    let info = handle_get_storage_info(&db).unwrap();
    assert!(info.database_bytes > 0);
    assert_eq!(info.files_count, 0);
    assert_eq!(info.total_bytes, info.database_bytes);
}

#[test]
fn test_desktop_search_handler() {
    let db = Database::open_in_memory().unwrap();
    db.upsert_course(&Course {
        id: 1,
        fullname: "Cálculo Diferencial".into(),
        shortname: "CDI".into(),
        summary: None,
        last_synced_at: None,
        is_muted: false,
    })
    .unwrap();
    let hits = handle_search(&db, "calculo", None).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].kind, "course");
    assert!(handle_search(&db, "", None).unwrap().is_empty());
}

#[test]
fn test_desktop_file_info_handler() {
    let mut temp = NamedTempFile::new().unwrap();
    temp.write_all(b"abc").unwrap();
    temp.flush().unwrap();
    let info = handle_file_info(temp.path().to_str().unwrap()).unwrap();
    assert_eq!(info.size_bytes, 3);
    assert!(handle_file_info("/definitivamente/nao/existe").is_err());
}

#[test]
fn test_desktop_outbox_handler_returns_history_including_delivered() {
    use spof_core::models::OutboxItem;
    let db = Database::open_in_memory().unwrap();
    let mut delivered = OutboxItem::new(1, "a.pdf".into(), "h1".into(), "/a".into());
    delivered.record_success();
    db.insert_outbox_item(&delivered).unwrap();
    db.insert_outbox_item(&OutboxItem::new(
        2,
        "b.pdf".into(),
        "h2".into(),
        "/b".into(),
    ))
    .unwrap();

    let items = handle_get_outbox_items(&db).unwrap();
    assert_eq!(items.len(), 2, "o desktop deve receber também os entregues");
    assert!(items.iter().any(|i| i.status == "delivered"));
    assert!(items.iter().any(|i| i.status == "pending"));
    // contador de pendentes segue contando só o que falta enviar
    assert_eq!(handle_get_system_status(&db).unwrap().outbox_count, 1);
}

#[test]
fn test_desktop_last_sync_report_carries_save_error() {
    use spof_core::api::dto::SyncReportDto;
    let db = Database::open_in_memory().unwrap();
    let report = SyncReportDto {
        synced_at: "2026-11-28T00:00:00+00:00".into(),
        courses_synced: 1,
        sections_synced: 1,
        activities_synced: 1,
        resources_cached: 0,
        changes_total: 0,
        changes: vec![],
        first_sync: true,
        comparison_failed: false,
        save_error: Some("disco cheio".into()),
    };
    db.set_unsaved_sync_report(Some(serde_json::to_string(&report).unwrap()));
    let read = handle_get_last_sync_report(&db).unwrap().unwrap();
    assert_eq!(read.save_error.as_deref(), Some("disco cheio"));
}

#[test]
fn test_open_target_accepts_http_urls() {
    let dir = tempfile::tempdir().unwrap();
    for ok in [
        "https://moodle.test/mod/page/view.php?id=1&x=2",
        "http://moodle.test/a",
        "  HTTPS://Moodle.Test/a  ",
    ] {
        assert!(
            matches!(validate_open_target(ok, dir.path()), Ok(OpenTarget::Url(_))),
            "{ok}"
        );
    }
}

#[test]
fn test_open_target_rejects_dangerous_schemes_and_urls() {
    let dir = tempfile::tempdir().unwrap();
    for bad in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "data:text/html;base64,AAAA",
        "file:///etc/passwd",
        "ftp://x.test/a",
        "vbscript:msgbox(1)",
        "ms-msdt:/id PCWDiagnostic",
        "https://",
        "https:///x",
        "https://a.test/ b",
        "https://a.test/\nx",
        "https://a.test/a\tb",
        "https://\"a.test/",
        "https://a<b.test/",
        "https://a`b.test/",
        "https://a.test\u{0}/",
        "calc.exe",
        "../etc/passwd",
        "",
    ] {
        assert!(validate_open_target(bad, dir.path()).is_err(), "{bad}");
    }
}

#[test]
fn test_open_target_url_metachars_are_normalized_not_refused() {
    let dir = tempfile::tempdir().unwrap();
    let url = |t: &str| match validate_open_target(t, dir.path()) {
        Ok(OpenTarget::Url(u)) => u,
        other => panic!("{t}: {other:?}"),
    };
    // Aspas/<>/crase são percent-codificadas pelo parser; nada crú vai ao processo.
    let u = url("https://a.test/p?q=\"x\"<y>&z=1#f\"g");
    assert!(!u.contains(['"', '<', '>']), "{u}");
    assert!(
        u.contains("%22") && u.contains("%3C") && u.contains("%3E"),
        "{u}"
    );
    assert!(u.contains("&z=1"));
    // `|`, `^` e crase em URLs legítimas passam (não há shell).
    for t in [
        "https://moodle.test/mod/x.php?a=b|c",
        "https://moodle.test/mod/x.php?a=b^c",
        "https://moodle.test/a/b?x=`y`",
    ] {
        assert!(url(t).starts_with("https://moodle.test/"), "{t}");
    }
    // `\` em http é separador de caminho; não muda o host.
    assert_eq!(url("https://a.test\\b"), "https://a.test/b");
    assert_eq!(
        url("https://a.test\\@evil.test/"),
        "https://a.test/@evil.test/"
    );
    // Host continua obrigatório e válido.
    for bad in [
        "https://?x",
        "https://#x",
        "https://:80/",
        "https://a b/",
        "https://%/",
    ] {
        assert!(validate_open_target(bad, dir.path()).is_err(), "{bad}");
    }
    // O link do banner de atualização segue aceito.
    assert!(
        url("https://github.com/mastrien/0spof/releases/download/v1/0spof_1_x64-setup.exe")
            .starts_with("https://github.com/")
    );
}

#[test]
fn test_strip_windows_verbatim_prefix() {
    for (input, want) in [
        (
            r"\\?\C:\Users\a\cache\aula.pdf",
            r"C:\Users\a\cache\aula.pdf",
        ),
        (r"\\?\d:\x", r"d:\x"),
        (r"\\?\UNC\srv\share\a.pdf", r"\\srv\share\a.pdf"),
        // já normais / formas que não devem ser tocadas
        (r"C:\Users\a.pdf", r"C:\Users\a.pdf"),
        (r"\\srv\share\a.pdf", r"\\srv\share\a.pdf"),
        ("/home/u/a.pdf", "/home/u/a.pdf"),
        (r"\\?\Volume{1234}\a.pdf", r"\\?\Volume{1234}\a.pdf"),
        (r"\\?\C:", r"\\?\C:"),
        (r"\\?\UNC\", r"\\?\UNC\"),
        (r"\\.\C:\x", r"\\.\C:\x"),
        (r"\\?\1:\x", r"\\?\1:\x"),
        ("", ""),
    ] {
        assert_eq!(strip_windows_verbatim_prefix(input), want, "{input}");
    }
}

#[test]
fn test_open_target_local_files_only_inside_cache() {
    let cache = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let inside_file = cache.path().join("aula.pdf");
    std::fs::write(&inside_file, b"x").unwrap();
    let outside_file = outside.path().join("segredo.pdf");
    std::fs::write(&outside_file, b"x").unwrap();
    let exe = cache.path().join("malware.EXE");
    std::fs::write(&exe, b"x").unwrap();
    std::fs::create_dir(cache.path().join("sub")).unwrap();

    assert!(matches!(
        validate_open_target(inside_file.to_str().unwrap(), cache.path()),
        Ok(OpenTarget::File(_))
    ));
    assert!(validate_open_target(outside_file.to_str().unwrap(), cache.path()).is_err());
    assert!(validate_open_target(exe.to_str().unwrap(), cache.path()).is_err());
    assert!(
        validate_open_target(cache.path().join("sub").to_str().unwrap(), cache.path()).is_err()
    );
    assert!(validate_open_target(
        cache.path().join("nao-existe.pdf").to_str().unwrap(),
        cache.path()
    )
    .is_err());
    // escape via ..
    let traversal = format!(
        "{}/sub/../../{}",
        cache.path().display(),
        outside_file.file_name().unwrap().to_string_lossy()
    );
    assert!(validate_open_target(&traversal, cache.path()).is_err());
}

#[test]
fn test_open_extension_allowlist() {
    for ok in [
        "a.pdf",
        "A.PDF",
        "x.png",
        "x.JPG",
        "x.jpeg",
        "x.gif",
        "x.webp",
        "x.bmp",
        "n.txt",
        "n.csv",
        "n.md",
        "o.doc",
        "o.docx",
        "o.xls",
        "o.xlsx",
        "o.ppt",
        "o.pptx",
        "o.odt",
        "o.ods",
        "o.odp",
        "z.zip",
        "a.mp3",
        "a.mp4",
        "a.m4a",
        "a.wav",
        "a.webm",
        "a.ogg",
        "a.exe.pdf",
        "a b.pdf",
    ] {
        assert!(is_safe_open_extension(ok), "{ok}");
    }
    for bad in [
        "a.exe",
        "a.scf",
        "a.chm",
        "a.jnlp",
        "a.application",
        "a.gadget",
        "a.msc",
        "a.wsc",
        "a.ps1xml",
        "a.py",
        "a.pl",
        "a.webloc",
        "a.terminal",
        "a.html",
        "a.htm",
        "a.xhtml",
        "a.svg",
        "a.mht",
        "a.docm",
        "a.xlsm",
        "a.pptm",
        "a.bat",
        "a.lnk",
        "a.url",
        "a.sh",
        "a.jar",
        "a.hta",
        "a.EXE",
        "a.Html",
        // ausente / só ponto
        "a",
        "README",
        ".pdf",
        ".",
        "",
        // espaço/ponto final (Windows os descarta)
        "a.exe ",
        "a.exe.",
        "a.pdf.",
        "a.pdf ",
        "a.exe. .",
        // ADS e extensão dupla
        "a.pdf:stream",
        "a.exe:x.pdf",
        "a.pdf:$DATA",
        "a.pdf.exe",
        "a.pdf.html",
        "a.pdf\0.exe",
        "a.pdf\n.exe",
    ] {
        assert!(!is_safe_open_extension(bad), "{bad:?}");
    }
}

#[test]
fn test_open_target_file_extension_allowlist_end_to_end() {
    let cache = tempfile::tempdir().unwrap();
    for (name, ok) in [
        ("a.pdf", true),
        ("a.mkv", true),
        ("a.htm", false),
        ("a.PNG", true),
        ("a.html", false),
        ("a.svg", false),
        ("a.scf", false),
        ("a.docm", false),
        ("semext", false),
        ("a.pdf.exe", false),
    ] {
        let f = cache.path().join(name);
        std::fs::write(&f, b"x").unwrap();
        let r = validate_open_target(f.to_str().unwrap(), cache.path());
        assert_eq!(r.is_ok(), ok, "{name}: {r:?}");
    }
    // Diretório com nome de extensão permitida: não é arquivo (recusado por is_file).
    let dir_pdf = cache.path().join("x.pdf");
    std::fs::create_dir(&dir_pdf).unwrap();
    let r = validate_open_target(dir_pdf.to_str().unwrap(), cache.path());
    assert_eq!(r, Err("O destino não é um arquivo".to_string()));
    // symlink com nome seguro apontando para extensão insegura. O alvo EXISTE
    // (gravado antes do link), então a recusa vem da allowlist e não de
    // "Arquivo não encontrado".
    #[cfg(unix)]
    {
        let target = cache.path().join("real.html");
        std::fs::write(&target, b"<p>x</p>").unwrap();
        std::os::unix::fs::symlink(&target, cache.path().join("link.pdf")).unwrap();
        let r = validate_open_target(
            cache.path().join("link.pdf").to_str().unwrap(),
            cache.path(),
        );
        assert_eq!(
            r,
            Err("Tipo de arquivo não permitido para abertura".to_string())
        );
    }
}

#[test]
fn test_open_target_relative_path_resolved_against_cwd() {
    let work = tempfile::tempdir().unwrap();
    let cache = work.path().join("0spof_cache");
    std::fs::create_dir_all(cache.join("sub")).unwrap();
    std::fs::write(cache.join("sub/aula.pdf"), b"x").unwrap();
    std::fs::write(work.path().join("fora.pdf"), b"x").unwrap();
    let cwd = work.path();

    // relativo ao cwd e dentro do cache: aceito
    assert!(matches!(
        validate_open_target_in("0spof_cache/sub/aula.pdf", &cache, cwd),
        Ok(OpenTarget::File(_))
    ));
    // relativo fora do cache ou com .. continua recusado
    assert!(validate_open_target_in("fora.pdf", &cache, cwd).is_err());
    assert!(validate_open_target_in("0spof_cache/../fora.pdf", &cache, cwd).is_err());
    assert!(validate_open_target_in("0spof_cache/sub/nada.pdf", &cache, cwd).is_err());
    // com cwd errado não acha
    assert!(validate_open_target_in(
        "0spof_cache/sub/aula.pdf",
        &cache,
        std::path::Path::new("/")
    )
    .is_err());
}

#[test]
fn test_tauri_conf_has_restrictive_csp() {
    let conf: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
    let csp = conf["app"]["security"]["csp"]
        .as_str()
        .expect("csp precisa estar definida (não null)");
    for required in [
        "default-src 'self'",
        "script-src 'self'",
        "object-src 'none'",
        "frame-src 'none'",
        "base-uri 'none'",
    ] {
        assert!(csp.contains(required), "CSP sem `{required}`: {csp}");
    }
    assert!(!csp.contains("script-src 'self' 'unsafe-inline'"));
    assert!(!csp.contains("unsafe-eval"));
}

#[test]
fn test_desktop_ui_supports_assign_and_forum_attachments() {
    let app_js = include_str!("../ui/app.js");
    assert!(
        app_js.contains(r#"act.activity_type === "assign" || act.activity_type === "forum""#)
            && app_js.contains("Baixar anexo")
            && app_js.contains(r#"act.activity_type === "folder""#)
            && app_js.contains("Baixar pasta")
            && app_js.contains(r#"act.activity_type === "book""#)
            && app_js.contains("Baixar livro"),
        "app.js deve exibir botão para baixar anexo em tarefas/fóruns, pasta em mod/folder e livro em mod/book"
    );
}

#[test]
fn test_desktop_ui_uses_official_logo_asset() {
    let logo_svg = include_str!("../ui/logo.svg");
    assert!(logo_svg.contains("<svg"), "logo.svg precisa conter um SVG");

    let html = include_str!("../ui/index.html");
    assert!(
        html.contains(r#"<link rel="icon" type="image/svg+xml" href="logo.svg">"#),
        "favicon deve apontar para logo.svg"
    );

    let brand_start = html
        .find(r#"<div class="brand">"#)
        .expect("bloco .brand ausente no index.html");
    let brand_end = html[brand_start..]
        .find("<button")
        .expect("fechamento de .brand antes do botão ausente");
    let brand = &html[brand_start..brand_start + brand_end];
    assert!(
        brand.contains(r#"<img src="logo.svg""#) && brand.contains(r#"class="logo-mark""#),
        "sidebar .brand deve renderizar <img src=\"logo.svg\" class=\"logo-mark\">"
    );
    assert!(
        !brand.contains(r#"<span class="logo-mark""#),
        "sidebar .brand não deve usar <span class=\"logo-mark\"> genérico"
    );

    let css = include_str!("../ui/style.css");
    let rule_start = css
        .find(".logo-mark {")
        .expect("regra .logo-mark ausente no style.css");
    let rule_end = css[rule_start..]
        .find('}')
        .expect("fechamento de .logo-mark ausente no style.css");
    let logo_rule = &css[rule_start..rule_start + rule_end];
    assert!(
        !logo_rule.contains("background: var(--action)"),
        ".logo-mark não deve pintar fundo azul atrás da borda transparente de logo.svg"
    );
}

#[test]
fn test_desktop_ui_constrains_moodle_icon_imgs() {
    let css = include_str!("../ui/style.css");
    assert!(
        css.contains(r#".section-summary img[src*="/theme/image.php"]"#)
            && css.contains(r#".activity-description img[src*="/theme/image.php"]"#)
            && css.contains(r#".section-summary img[src*="/pix/f/"]"#)
            && css.contains(r#".activity-description img[src*="/pix/f/"]"#),
        "style.css precisa limitar dimensões dos ícones do Moodle (theme/image.php e pix/f/)"
    );

    let sanitize = include_str!("../ui/sanitize.js");
    assert!(
        sanitize.contains("isMoodleIconImg")
            && sanitize.contains("stylePxDim")
            && sanitize.contains("/theme\\/image\\.php"),
        "sanitize.js precisa preservar/inferir dimensões em ícones do Moodle sem vazar class"
    );
}

#[test]
fn test_desktop_ui_integrates_pdf_viewer() {
    let pdf_min = include_str!("../ui/vendor/pdf.min.js");
    let pdf_worker = include_str!("../ui/vendor/pdf.worker.min.js");
    assert!(!pdf_min.is_empty() && !pdf_worker.is_empty());

    let viewer_js = include_str!("../ui/pdf-viewer.js");
    assert!(
        viewer_js.contains("read_offline_pdf")
            && viewer_js.contains("isEvalSupported: false")
            && viewer_js.contains("vendor/pdf.worker.min.js"),
        "pdf-viewer.js precisa usar read_offline_pdf, isEvalSupported: false e worker local"
    );

    let html = include_str!("../ui/index.html");
    assert!(
        html.contains(r#"id="pdf-viewer-modal""#)
            && html.contains(r#"src="vendor/pdf.min.js""#)
            && html.contains(r#"src="pdf-viewer.js""#),
        "index.html precisa incluir #pdf-viewer-modal e os scripts do leitor de PDF"
    );

    let app_js = include_str!("../ui/app.js");
    assert!(
        app_js.contains("btn-view-pdf") && app_js.contains("Ler PDF"),
        "app.js precisa abrir PDFs locais com o botão Ler PDF"
    );
}

#[test]
fn test_desktop_ui_supports_multiple_activity_files() {
    let app_js = include_str!("../ui/app.js");
    assert!(
        app_js.contains("function activityLocalFiles(")
            && app_js.contains("act.files")
            && app_js.contains("localFileButtonHtml(")
            && app_js.contains("arquivos offline"),
        "app.js precisa listar múltiplos arquivos offline por atividade usando act.files"
    );
    assert!(
        app_js.contains(r#"label: "DOC""#)
            && app_js.contains(r#"label: "XLS""#)
            && app_js.contains(r#"label: "PPT""#)
            && app_js.contains(r#"label: "ZIP""#)
            && app_js.contains(r#"label: "AUD""#),
        "activityKind deve rotular documentos Office, ZIP e áudio na UI desktop"
    );
    assert!(
        app_js.contains(r#"label: { label: "TXT""#)
            && app_js.contains(r#"else if (act.activity_type === "label")"#),
        "app.js deve exibir rótulos mod/label como disponíveis offline"
    );
    assert!(
        app_js.contains(r#"glossary: { label: "GLS""#)
            && app_js.contains("Baixar conteúdo"),
        "app.js deve rotular e oferecer download offline para módulos interativos (quiz/formulários/glossário/wiki)"
    );
}

#[tokio::test]
async fn test_check_moodle_connection_without_session() {
    let db = Database::open_in_memory().unwrap();
    let state = AppState::new(db);
    let conn = handle_check_moodle_connection(&state).await;
    assert!(!conn.has_session);
    assert!(!conn.reachable);
    assert!(!conn.session_valid);
    assert!(conn.base_url.is_none());
    assert!(conn.error.is_none());
}

#[test]
fn test_desktop_ui_wires_connectivity_ping_and_autosync() {
    let app_js = include_str!("../ui/app.js");
    assert!(
        app_js.contains("function shouldTriggerReconnectSync(")
            && app_js.contains("function describeSessionStatus(")
            && app_js.contains(r#"invoke("check_moodle_connection")"#)
            && app_js.contains("probeMoodleConnection(")
            && app_js.contains(r#"addEventListener("online""#),
        "app.js precisa sondar o retorno do Moodle via check_moodle_connection e disparar auto-sync"
    );
}

#[test]
fn test_sync_settings_handlers_round_trip() {
    let db = Database::open_in_memory().unwrap();
    assert!(handle_get_sync_settings(&db).unwrap().skip_muted_courses);

    handle_set_sync_settings(
        &db,
        &SyncSettingsDto {
            skip_muted_courses: false,
        },
    )
    .unwrap();
    assert!(!handle_get_sync_settings(&db).unwrap().skip_muted_courses);
}

#[test]
fn test_desktop_ui_wires_skip_muted_courses_setting() {
    let app_js = include_str!("../ui/app.js");
    let index_html = include_str!("../ui/index.html");
    assert!(
        index_html.contains(r#"id="check-skip-muted-sync""#),
        "Configurações precisam do interruptor para pular disciplinas silenciadas"
    );
    assert!(
        app_js.contains(r#"invoke("get_sync_settings")"#)
            && app_js.contains(r#"invoke("set_sync_settings""#),
        "app.js precisa ler e gravar a preferência de sync"
    );
}

#[tokio::test]
async fn test_sync_moodle_full_requires_session() {
    let state = AppState::new(Database::open_in_memory().unwrap());
    let err = handle_sync_moodle_full(&state).await.unwrap_err();
    assert!(err.contains("Nenhuma sessão configurada"));
}

#[test]
fn test_desktop_ui_wires_full_sync_button() {
    let app_js = include_str!("../ui/app.js");
    let index_html = include_str!("../ui/index.html");
    assert!(index_html.contains(r#"id="btn-sync-full""#));
    assert!(
        app_js.contains(r#"invoke(full ? "sync_moodle_full" : "sync_moodle")"#)
            && app_js.contains("runMoodleSync({ full: true })"),
        "o botão precisa disparar a sincronização completa"
    );
}
