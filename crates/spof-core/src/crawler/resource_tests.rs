use super::*;

#[test]
fn test_classify_content_type() {
    assert_eq!(
        classify_content_type("application/pdf; charset=binary", "https://moodle/file"),
        MediaClassification::AutoDownload {
            mime: "application/pdf".to_string(),
            extension: "pdf".to_string()
        }
    );
    assert_eq!(
        classify_content_type("image/png", "https://moodle/img.png"),
        MediaClassification::AutoDownload {
            mime: "image/png".to_string(),
            extension: "png".to_string()
        }
    );
    assert_eq!(
        classify_content_type("video/mp4", "https://moodle/aula.mp4"),
        MediaClassification::ExplicitVideo {
            mime: "video/mp4".to_string(),
            extension: "mp4".to_string()
        }
    );
}

#[test]
fn test_classify_html_webm_and_other() {
    assert_eq!(
        classify_content_type("text/html; charset=utf-8", "https://moodle/mod/page"),
        MediaClassification::AutoDownload {
            mime: "text/html".to_string(),
            extension: "html".to_string()
        }
    );
    assert_eq!(
        classify_content_type("application/octet-stream", "https://moodle/aula.webm"),
        MediaClassification::ExplicitVideo {
            mime: "video/webm".to_string(),
            extension: "webm".to_string()
        }
    );
    assert_eq!(
        classify_content_type("image/jpeg", "https://moodle/foto"),
        MediaClassification::AutoDownload {
            mime: "image/jpeg".to_string(),
            extension: "jpg".to_string()
        }
    );
    assert_eq!(
        classify_content_type("", "https://moodle/arquivo.zip"),
        MediaClassification::AutoDownload {
            mime: "application/zip".to_string(),
            extension: "zip".to_string()
        }
    );
    assert_eq!(
        classify_content_type("", "https://moodle/executavel.exe"),
        MediaClassification::Other {
            mime: "application/octet-stream".to_string(),
            extension: "bin".to_string()
        }
    );
}

#[test]
fn test_classify_office_archives_text_and_audio() {
    assert_eq!(
        classify_content_type(
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "https://moodle/pluginfile.php/1/texto.docx?forcedownload=1"
        ),
        MediaClassification::AutoDownload {
            mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                .to_string(),
            extension: "docx".to_string()
        }
    );
    assert_eq!(
        classify_content_type(
            "application/octet-stream",
            "https://moodle/pluginfile.php/1/slides.pptx?forcedownload=1"
        ),
        MediaClassification::AutoDownload {
            mime: "application/vnd.openxmlformats-officedocument.presentationml.presentation"
                .to_string(),
            extension: "pptx".to_string()
        }
    );
    assert_eq!(
        classify_content_type(
            "application/zip",
            "https://moodle/pluginfile.php/1/planilha.xlsx?forcedownload=1"
        ),
        MediaClassification::AutoDownload {
            mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
            extension: "xlsx".to_string()
        }
    );
    assert_eq!(
        classify_content_type("application/msword", "https://moodle/file"),
        MediaClassification::AutoDownload {
            mime: "application/msword".to_string(),
            extension: "doc".to_string()
        }
    );
    assert_eq!(
        classify_content_type("text/plain; charset=utf-8", "https://moodle/dados.csv"),
        MediaClassification::AutoDownload {
            mime: "text/csv".to_string(),
            extension: "csv".to_string()
        }
    );
    assert_eq!(
        classify_content_type("text/plain; charset=utf-8", "https://moodle/notas.txt"),
        MediaClassification::AutoDownload {
            mime: "text/plain".to_string(),
            extension: "txt".to_string()
        }
    );
    assert_eq!(
        classify_content_type(
            "audio/mpeg",
            "https://moodle/pluginfile.php/1/podcast.mp3?forcedownload=1"
        ),
        MediaClassification::AutoDownload {
            mime: "audio/mpeg".to_string(),
            extension: "mp3".to_string()
        }
    );
    assert_eq!(
        classify_content_type(
            "application/octet-stream",
            "https://moodle/pluginfile.php/1/aula.mp4?forcedownload=1"
        ),
        MediaClassification::ExplicitVideo {
            mime: "video/mp4".to_string(),
            extension: "mp4".to_string()
        }
    );
}

#[test]
fn test_classify_download_with_content_disposition_and_security_rejections() {
    assert_eq!(
        classify_download(
            "application/octet-stream",
            "https://moodle/download.php?id=99",
            Some("attachment; filename*=UTF-8''Relat%C3%B3rio%20Final.docx")
        ),
        MediaClassification::AutoDownload {
            mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                .to_string(),
            extension: "docx".to_string()
        }
    );
    assert_eq!(
        classify_download(
            "application/zip",
            "https://moodle/download.php?id=100",
            Some("attachment; filename=\"codigo_fonte.zip\"")
        ),
        MediaClassification::AutoDownload {
            mime: "application/zip".to_string(),
            extension: "zip".to_string()
        }
    );
    assert_eq!(
        extract_content_disposition_filename("attachment; filename=\"../evil/planilha.xlsx\""),
        Some("planilha.xlsx".to_string())
    );
    // Macros, executáveis e scripts não podem entrar no AutoDownload
    for bad in [
        "https://moodle/macro.docm",
        "https://moodle/macro.xlsm",
        "https://moodle/run.exe",
        "https://moodle/script.js",
    ] {
        assert!(
            matches!(
                classify_content_type("application/octet-stream", bad),
                MediaClassification::Other { ref extension, .. } if extension == "bin"
            ),
            "{bad} deve continuar como Other (.bin)"
        );
    }
}

#[test]
fn test_sanitize_filename() {
    assert_eq!(
        sanitize_filename("Slides: Aula 01/SQL", 2971, "pdf"),
        "2971_Slides__Aula_01_SQL.pdf"
    );
    assert_eq!(sanitize_filename("???", 7, "html"), "resource_7.html");
}

#[test]
fn test_sanitize_filename_avoids_duplicated_extension() {
    assert_eq!(
        sanitize_filename("roteiro.pdf", 10, "pdf"),
        "10_roteiro.pdf"
    );
    assert_eq!(
        sanitize_filename("ROTEIRO.PDF", 10, "pdf"),
        "10_ROTEIRO.pdf"
    );
    assert_eq!(sanitize_filename(".pdf", 10, "pdf"), "resource_10.pdf");
}

#[test]
fn test_extract_pluginfile_url_absent() {
    assert_eq!(extract_pluginfile_url("<p>Sem anexos</p>"), None);
}

#[test]
fn test_extract_pluginfile_url() {
    let html = r#"
        <div class="resourceworkaround">
            Clique em <a href="https://moodle/pluginfile.php/123/mod_resource/content/1/slides.pdf">slides.pdf</a>
        </div>
    "#;
    assert_eq!(
        extract_pluginfile_url(html),
        Some((
            "https://moodle/pluginfile.php/123/mod_resource/content/1/slides.pdf".to_string(),
            false
        ))
    );

    let video_html = r#"<video><source src="https://moodle/pluginfile.php/55/video.mp4" type="video/mp4"></video>"#;
    assert_eq!(
        extract_pluginfile_url(video_html),
        Some((
            "https://moodle/pluginfile.php/55/video.mp4".to_string(),
            true
        ))
    );
}

#[test]
fn test_extract_workaround_url() {
    let html_with_workaround = r#"
        <div class="urlworkaround">
            <a href="https://meet.google.com/abc-defg-hij">Clique para acessar a sala de aula virtual</a>
        </div>
    "#;
    assert_eq!(
        extract_workaround_url(html_with_workaround),
        Some("https://meet.google.com/abc-defg-hij".to_string())
    );

    let html_with_generic_moodle = r#"
        <div class="urlworkaround">
            <a href="https://moodle.edu.br/mod/url/view.php?id=99">Tentar novamente</a>
        </div>
    "#;
    assert_eq!(extract_workaround_url(html_with_generic_moodle), None);
}

/// Regressão #327: resposta de erro (404/500 em HTML) não pode virar "arquivo baixado".
#[tokio::test]
async fn download_activity_resource_rejects_http_error_pages() {
    use crate::test_support::FakeMoodle;
    let fake = FakeMoodle::start(vec![]);
    fake.set_route_status(
        "/pluginfile.php/9/erro500.pdf",
        500,
        "<html><body>Erro interno</body></html>".to_string(),
    );
    let session = MoodleSession::new(fake.base_url.clone(), "abc".to_string());
    let http = reqwest::Client::new();
    let tmp = tempfile::tempdir().unwrap();

    for path in [
        "/pluginfile.php/9/sumiu.pdf",
        "/pluginfile.php/9/erro500.pdf",
    ] {
        let url = format!("{}{path}", fake.base_url);
        let res =
            download_activity_resource(&http, &session, 9, "Apostila", &url, tmp.path(), false)
                .await;
        let err = res.expect_err(&format!("{path} deveria falhar"));
        assert!(err.to_string().contains("HTTP"), "{path}: {err}");
    }
    assert_eq!(
        std::fs::read_dir(tmp.path()).unwrap().count(),
        0,
        "nenhum arquivo pode ter sido gravado"
    );
}
