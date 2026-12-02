use super::*;

fn setup() -> (tempfile::TempDir, std::path::PathBuf) {
    let work = tempfile::tempdir().unwrap();
    let cache = work.path().join("cache");
    std::fs::create_dir_all(cache.join("sub")).unwrap();
    (work, cache)
}

fn read(p: &Path, cache: &Path) -> Result<OfflinePageDto, String> {
    read_offline_page_in(p.to_str().unwrap(), cache, cache, MAX_VIEW_BYTES)
}

#[test]
fn test_reads_html_with_title_and_kind() {
    let (_w, cache) = setup();
    let f = cache.join("sub/p.html");
    std::fs::write(
        &f,
        "<html><head><title> Aula &amp; Livro\n 1 </title></head><body><p>olá</p></body></html>",
    )
    .unwrap();
    let r = read(&f, &cache).unwrap();
    assert_eq!(r.kind, "html");
    assert_eq!(r.title.as_deref(), Some("Aula & Livro 1"));
    assert!(r.content.contains("<p>olá</p>"));
    // .htm e caixa alta
    let g = cache.join("B.HTM");
    std::fs::write(&g, "<p>x</p>").unwrap();
    let r = read(&g, &cache).unwrap();
    assert_eq!((r.kind.as_str(), r.title), ("html", None));
}

#[test]
fn test_svg_is_returned_as_base64_data_uri() {
    let (_w, cache) = setup();
    let f = cache.join("a.svg");
    std::fs::write(&f, "<svg onload=\"alert(1)\"/>").unwrap();
    let r = read(&f, &cache).unwrap();
    assert_eq!(r.kind, "svg");
    assert_eq!(
        r.content,
        "data:image/svg+xml;base64,PHN2ZyBvbmxvYWQ9ImFsZXJ0KDEpIi8+"
    );
    assert!(!r.content.contains('<'));
}

#[test]
fn test_base64_padding() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
}

#[test]
fn test_rejects_other_extensions_even_if_openable() {
    let (_w, cache) = setup();
    for name in [
        "a.pdf", "a.txt", "a.md", "a.png", "a.exe", "a.js", "a.img", "a.bin", "semext", "a.html.",
        "a.html:s",
    ] {
        let f = cache.join(name);
        std::fs::write(&f, "x").unwrap();
        let r = read(&f, &cache);
        assert_eq!(
            r,
            Err("Tipo de arquivo não suportado pelo visualizador offline".to_string()),
            "{name}"
        );
    }
}

#[test]
fn test_rejects_outside_cache_urls_dirs_and_missing() {
    let (w, cache) = setup();
    let out = w.path().join("fora.html");
    std::fs::write(&out, "<p>segredo</p>").unwrap();
    assert!(read(&out, &cache).is_err());
    let trav = format!("{}/../fora.html", cache.display());
    assert!(read_offline_page_in(&trav, &cache, &cache, MAX_VIEW_BYTES).is_err());
    for bad in [
        "",
        "  ",
        "https://example.com/a.html",
        "file:///etc/passwd.html",
        "javascript:alert(1).html",
    ] {
        assert!(
            read_offline_page_in(bad, &cache, &cache, MAX_VIEW_BYTES).is_err(),
            "{bad}"
        );
    }
    // diretório com extensão permitida
    let d = cache.join("d.html");
    std::fs::create_dir(&d).unwrap();
    assert_eq!(
        read(&d, &cache),
        Err("O destino não é um arquivo".to_string())
    );
    assert!(read(&cache.join("nada.html"), &cache).is_err());
}

#[cfg(unix)]
#[test]
fn test_symlinks_out_of_cache_or_to_other_types_are_refused() {
    let (w, cache) = setup();
    let secret = w.path().join("secret.html");
    std::fs::write(&secret, "<p>segredo</p>").unwrap();
    std::os::unix::fs::symlink(&secret, cache.join("link.html")).unwrap();
    assert_eq!(
        read(&cache.join("link.html"), &cache),
        Err("Arquivo fora da pasta de cache do 0spof".to_string())
    );
    // symlink dentro do cache, mas para tipo não visualizável
    let txt = cache.join("nota.txt");
    std::fs::write(&txt, "x").unwrap();
    std::os::unix::fs::symlink(&txt, cache.join("l2.html")).unwrap();
    assert!(read(&cache.join("l2.html"), &cache).is_err());
    // e o inverso: nome .txt apontando para html
    let h = cache.join("ok.html");
    std::fs::write(&h, "<p>x</p>").unwrap();
    std::os::unix::fs::symlink(&h, cache.join("l3.txt")).unwrap();
    assert!(read(&cache.join("l3.txt"), &cache).is_err());
}

#[test]
fn test_relative_legacy_path_resolves_against_cwd() {
    let (w, cache) = setup();
    std::fs::write(cache.join("sub/p.html"), "<p>x</p>").unwrap();
    std::fs::write(w.path().join("fora.html"), "<p>x</p>").unwrap();
    let ok = read_offline_page_in("cache/sub/p.html", &cache, w.path(), MAX_VIEW_BYTES);
    assert!(ok.is_ok(), "{ok:?}");
    assert!(read_offline_page_in("fora.html", &cache, w.path(), MAX_VIEW_BYTES).is_err());
}

#[test]
fn test_size_limit() {
    let (_w, cache) = setup();
    let f = cache.join("big.html");
    std::fs::write(&f, vec![b'a'; 101]).unwrap();
    let r = read_offline_page_in(f.to_str().unwrap(), &cache, &cache, 100);
    assert!(r.unwrap_err().contains("grande demais"));
    let r = read_offline_page_in(f.to_str().unwrap(), &cache, &cache, 101);
    assert!(r.is_ok());
    // limite real de 5 MB
    assert_eq!(MAX_VIEW_BYTES, 5 * 1024 * 1024);
}

#[test]
fn test_decoding() {
    let (_w, cache) = setup();
    let w = |n: &str, b: &[u8]| {
        let f = cache.join(n);
        std::fs::write(&f, b).unwrap();
        read(&f, &cache).unwrap().content
    };
    // BOM UTF-8 removido
    assert_eq!(w("a.html", b"\xEF\xBB\xBF<p>\xC3\xA7</p>"), "<p>ç</p>");
    // UTF-16LE com BOM
    let mut u16le = vec![0xFF, 0xFE];
    for u in "<p>é</p>".encode_utf16() {
        u16le.extend(u.to_le_bytes());
    }
    assert_eq!(w("b.html", &u16le), "<p>é</p>");
    // latin1 declarado
    assert_eq!(
        w("c.html", b"<meta charset=\"iso-8859-1\"><p>\xE7\x93</p>"),
        "<meta charset=\"iso-8859-1\"><p>ç“</p>"
    );
    // UTF-8 inválido sem declaração: substituição, sem erro
    assert_eq!(w("d.html", b"<p>\xFF</p>"), "<p>\u{FFFD}</p>");
}

#[test]
fn test_capabilities_expose_single_source() {
    let c = handle_get_open_capabilities();
    assert_eq!(c.view_extensions, ["html", "htm", "svg"]);
    assert_eq!(c.max_view_bytes, MAX_VIEW_BYTES);
    assert_eq!(c.open_extensions.len(), ALLOWED_EXTENSIONS.len());
    assert!(c.open_extensions.contains(&"mkv".to_string()));
    // HTML/SVG nunca na abertura externa; visualizáveis nunca fora da lista própria.
    for e in &c.view_extensions {
        assert!(!c.open_extensions.contains(e), "{e} abriria externamente");
    }
    for e in ["img", "bin"] {
        assert!(!c.open_extensions.contains(&e.to_string()));
        assert!(!c.view_extensions.contains(&e.to_string()));
    }
}

/// Fixtures compartilhadas com o teste JS (`ui-tests/offline.test.js`): a lista de
/// extensões do backend e a decisão por nome têm de bater com o que o front testa.
#[test]
fn test_parity_with_frontend_fixtures() {
    let fx: serde_json::Value =
        serde_json::from_str(include_str!("../ui-tests/offline-fixtures.json")).unwrap();
    let caps = serde_json::to_value(handle_get_open_capabilities()).unwrap();
    assert_eq!(
        fx["caps"], caps,
        "offline-fixtures.json divergiu de get_open_capabilities"
    );
    for case in fx["cases"].as_array().unwrap() {
        let (path, want) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        let name = path.rsplit(['/', '\\']).next().unwrap();
        assert_eq!(classify_local_file(name), want, "{path:?}");
    }
}

#[test]
fn test_utf16_bom_le_be_and_odd_length() {
    let enc = |s: &str, be: bool, extra: &[u8]| {
        let mut v = if be {
            vec![0xFE, 0xFF]
        } else {
            vec![0xFF, 0xFE]
        };
        for u in s.encode_utf16() {
            v.extend(if be { u.to_be_bytes() } else { u.to_le_bytes() });
        }
        v.extend(extra);
        decode_html(&v)
    };
    assert_eq!(enc("<p>é ç</p>", false, &[]), "<p>é ç</p>");
    assert_eq!(enc("<p>é ç</p>", true, &[]), "<p>é ç</p>");
    // byte sobrando (comprimento ímpar) é descartado sem pânico
    assert_eq!(enc("<p>é</p>", false, &[0x41]), "<p>é</p>");
    assert_eq!(enc("<p>é</p>", true, &[0x41]), "<p>é</p>");
    assert_eq!(decode_html(&[0xFF, 0xFE, 0x41]), "");
}

#[test]
fn test_charset_only_counts_inside_meta_tag() {
    let d = |s: &str| decode_html(s.as_bytes());
    // texto "charset=iso-8859-1" no corpo de página UTF-8 não vira mojibake
    assert_eq!(
        d("<p>use charset=iso-8859-1 aqui: ç</p>"),
        "<p>use charset=iso-8859-1 aqui: ç</p>"
    );
    assert!(!declared_latin1(b"<p>charset=iso-8859-1</p>"));
    assert!(!declared_latin1(b"<metadata charset=latin1></metadata>"));
    assert!(!declared_latin1(
        b"<meta charset=\"utf-8\"><p>charset=latin1</p>"
    ));
    // formas válidas
    assert!(declared_latin1(b"<META CHARSET=ISO-8859-1>"));
    assert!(declared_latin1(b"<meta charset='windows-1252'>"));
    assert!(declared_latin1(
        b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=iso-8859-1\">"
    ));
    assert!(!declared_latin1(
        b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\">"
    ));
}

#[test]
fn test_title_with_quoted_gt_and_lookalike_tags() {
    assert_eq!(
        extract_title("<title x='>'>Olá</title>").as_deref(),
        Some("Olá")
    );
    assert_eq!(
        extract_title("<title x=\"a>b\">T</title>").as_deref(),
        Some("T")
    );
    assert_eq!(
        extract_title("<titlex>no</titlex><title>ok</title>").as_deref(),
        Some("ok")
    );
    assert_eq!(extract_title("<title></title>"), None);
    assert_eq!(extract_title("<p>sem título</p>"), None);
}

#[test]
fn test_read_offline_pdf_valid_bytes() {
    let (_w, cache) = setup();
    let pdf = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n";
    let f = cache.join("sub/apostila.pdf");
    std::fs::write(&f, pdf).unwrap();
    let got = read_offline_pdf_in(f.to_str().unwrap(), &cache, &cache, MAX_PDF_BYTES).unwrap();
    assert_eq!(got, pdf);

    let upper = cache.join("SLIDES.PDF");
    std::fs::write(&upper, pdf).unwrap();
    assert_eq!(
        read_offline_pdf_in(upper.to_str().unwrap(), &cache, &cache, MAX_PDF_BYTES).unwrap(),
        pdf
    );
}

#[test]
fn test_read_offline_pdf_rejects_non_pdf_and_invalid_magic() {
    let (_w, cache) = setup();
    for name in ["a.html", "a.txt", "a.pdf.exe", "a.pdf.", "a.pdf:s"] {
        let f = cache.join(name);
        std::fs::write(&f, b"%PDF-1.7\n").unwrap();
        assert_eq!(
            read_offline_pdf_in(f.to_str().unwrap(), &cache, &cache, MAX_PDF_BYTES),
            Err("Tipo de arquivo não suportado pelo leitor de PDF".to_string()),
            "{name}"
        );
    }

    let fake = cache.join("falso.pdf");
    std::fs::write(&fake, b"<html>nao e pdf</html>").unwrap();
    assert_eq!(
        read_offline_pdf_in(fake.to_str().unwrap(), &cache, &cache, MAX_PDF_BYTES),
        Err("O arquivo não parece ser um PDF válido".to_string())
    );
}

#[test]
fn test_read_offline_pdf_rejects_outside_cache_and_size_limit() {
    let (w, cache) = setup();
    let outside = w.path().join("fora.pdf");
    std::fs::write(&outside, b"%PDF-1.7\n").unwrap();
    assert!(read_offline_pdf_in(outside.to_str().unwrap(), &cache, &cache, MAX_PDF_BYTES).is_err());

    let trav = format!("{}/../fora.pdf", cache.display());
    assert!(read_offline_pdf_in(&trav, &cache, &cache, MAX_PDF_BYTES).is_err());

    let big = cache.join("grande.pdf");
    let mut data = b"%PDF-1.7\n".to_vec();
    data.resize(120, b'0');
    std::fs::write(&big, &data).unwrap();
    let err = read_offline_pdf_in(big.to_str().unwrap(), &cache, &cache, 100).unwrap_err();
    assert!(err.contains("PDF grande demais"), "{err}");
    assert!(read_offline_pdf_in(big.to_str().unwrap(), &cache, &cache, 120).is_ok());
    assert_eq!(MAX_PDF_BYTES, 50 * 1024 * 1024);
}

#[cfg(unix)]
#[test]
fn test_read_offline_pdf_rejects_symlink_escape_or_type_swap() {
    let (w, cache) = setup();
    let outside = w.path().join("segredo.pdf");
    std::fs::write(&outside, b"%PDF-1.7\n").unwrap();
    std::os::unix::fs::symlink(&outside, cache.join("link.pdf")).unwrap();
    assert_eq!(
        read_offline_pdf_in(
            cache.join("link.pdf").to_str().unwrap(),
            &cache,
            &cache,
            MAX_PDF_BYTES
        ),
        Err("Arquivo fora da pasta de cache do 0spof".to_string())
    );

    let html = cache.join("page.html");
    std::fs::write(&html, b"%PDF-1.7\n").unwrap();
    std::os::unix::fs::symlink(&html, cache.join("disfarce.pdf")).unwrap();
    assert_eq!(
        read_offline_pdf_in(
            cache.join("disfarce.pdf").to_str().unwrap(),
            &cache,
            &cache,
            MAX_PDF_BYTES
        ),
        Err("Tipo de arquivo não suportado pelo leitor de PDF".to_string())
    );
}
