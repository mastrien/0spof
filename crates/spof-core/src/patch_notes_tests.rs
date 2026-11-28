use super::*;
use crate::models::Course;
use std::cmp::Ordering::{Equal, Greater, Less};

fn note(version: &str) -> PatchNote {
    PatchNote {
        version: version.to_string(),
        date: "2026-01-01".to_string(),
        title: format!("Versão {version}"),
        highlights: vec![Highlight {
            kind: HighlightKind::Novo,
            text: "algo".to_string(),
        }],
    }
}

fn notes() -> Vec<PatchNote> {
    parse_notes(&serde_json::to_string(&vec![note("0.5.0"), note("0.6.0"), note("0.7.0")]).unwrap())
}

fn versions(n: &[PatchNote]) -> Vec<&str> {
    n.iter().map(|x| x.version.as_str()).collect()
}

#[test]
fn compara_versoes_semanticamente() {
    assert_eq!(compare_versions("0.9.0", "0.10.0"), Some(Less));
    assert_eq!(compare_versions("v0.5.0", "0.5.0"), Some(Equal));
    assert_eq!(compare_versions("V1.0.0", "0.99.99"), Some(Greater));
    assert_eq!(compare_versions("0.6.0-rc.1", "0.6.0"), Some(Less));
    assert_eq!(compare_versions("0.6.0-rc.2", "0.6.0-rc.10"), Some(Less));
    assert_eq!(compare_versions("0.6.0-alpha", "0.6.0-1"), Some(Greater));
    assert_eq!(compare_versions("0.6.0+build5", "0.6.0"), Some(Equal));
    assert_eq!(compare_versions(" 0.6.0 ", "0.6.0"), Some(Equal));
}

#[test]
fn versao_invalida_nao_compara() {
    for bad in [
        "",
        "abc",
        "1.2",
        "1.2.3.4",
        "1..3",
        "1.2.x",
        "-1.2.3",
        "1.2.3-",
        "1.2.3-a..b",
    ] {
        assert!(
            Version::parse(bad).is_none(),
            "{bad:?} deveria ser inválida"
        );
        assert_eq!(compare_versions(bad, "0.5.0"), None);
    }
}

#[test]
fn instalacao_nova_nao_abre_e_grava_em_silencio() {
    let d = decide("0.6.0", None, false, &notes());
    assert!(!d.open);
    assert!(d.show.is_empty());
    assert_eq!(d.record.as_deref(), Some("0.6.0"));
}

#[test]
fn usuario_antigo_sem_registro_abre_acumulado() {
    let d = decide("0.6.0", None, true, &notes());
    assert!(d.open);
    assert_eq!(versions(&d.show), ["0.6.0", "0.5.0"]);
    assert_eq!(d.record, None);
}

#[test]
fn atualizacao_mostra_so_o_que_nao_foi_visto() {
    let d = decide("0.7.0", Some("0.5.0"), true, &notes());
    assert!(d.open);
    assert_eq!(versions(&d.show), ["0.7.0", "0.6.0"]);
}

#[test]
fn notas_alem_da_versao_atual_ficam_de_fora() {
    let d = decide("0.6.0", Some("0.4.0"), true, &notes());
    assert_eq!(versions(&d.show), ["0.6.0", "0.5.0"]);
}

#[test]
fn mesma_versao_nao_abre() {
    assert_eq!(
        decide("0.6.0", Some("0.6.0"), true, &notes()),
        Decision::nothing()
    );
    assert_eq!(
        decide("v0.6.0", Some("0.6.0"), true, &notes()),
        Decision::nothing()
    );
}

#[test]
fn downgrade_nao_abre_nem_regride() {
    assert_eq!(
        decide("0.5.0", Some("0.6.0"), true, &notes()),
        Decision::nothing()
    );
}

#[test]
fn versao_atual_invalida_nao_faz_nada() {
    assert_eq!(decide("lixo", None, true, &notes()), Decision::nothing());
    assert_eq!(decide("lixo", None, false, &notes()), Decision::nothing());
}

#[test]
fn registro_corrompido_vale_como_ausente() {
    assert!(decide("0.6.0", Some("???"), true, &notes()).open);
    assert_eq!(
        decide("0.6.0", Some("???"), false, &notes())
            .record
            .as_deref(),
        Some("0.6.0")
    );
}

#[test]
fn versao_nova_sem_notas_so_grava() {
    let d = decide("0.8.0", Some("0.7.0"), true, &[]);
    assert!(!d.open);
    assert_eq!(d.record.as_deref(), Some("0.8.0"));
}

#[test]
fn limite_de_versoes_acumuladas() {
    let many: Vec<PatchNote> = (1..=9).map(|i| note(&format!("0.{i}.0"))).collect();
    let sorted = parse_notes(&serde_json::to_string(&many).unwrap());
    let d = decide("0.9.0", None, true, &sorted);
    assert_eq!(d.show.len(), 5);
    assert_eq!(d.show[0].version, "0.9.0");
}

#[test]
fn json_ilegivel_vira_lista_vazia() {
    assert!(parse_notes("{").is_empty());
}

// ---- com banco

#[test]
fn banco_vazio_instalacao_nova_grava_e_nao_abre() {
    let db = Database::open_in_memory().unwrap();
    let s = state_with_notes(&db, "0.6.0", false, &notes()).unwrap();
    assert!(!s.should_open && !s.has_unseen);
    assert_eq!(
        db.meta_get(LAST_SEEN_KEY).unwrap().as_deref(),
        Some("0.6.0")
    );
    assert_eq!(versions(&s.featured), ["0.6.0"]);
}

#[test]
fn banco_com_dados_sem_registro_abre_ate_fechar() {
    let db = Database::open_in_memory().unwrap();
    db.upsert_course(&Course {
        id: 1,
        fullname: "Cálculo".into(),
        shortname: "CALC".into(),
        summary: None,
        last_synced_at: None,
        is_muted: false,
    })
    .unwrap();
    assert!(db.has_user_data().unwrap());
    let s = state_with_notes(&db, "0.6.0", false, &notes()).unwrap();
    assert!(s.should_open && s.has_unseen);
    // Sem fechar, continua pendente.
    assert!(
        state_with_notes(&db, "0.6.0", false, &notes())
            .unwrap()
            .should_open
    );
    mark_seen(&db, "0.6.0").unwrap();
    let s = state_with_notes(&db, "0.6.0", false, &notes()).unwrap();
    assert!(!s.should_open && !s.has_unseen);
    assert_eq!(versions(&s.featured), ["0.6.0"]);
}

#[test]
fn sessao_conta_como_dado() {
    let db = Database::open_in_memory().unwrap();
    assert!(
        state_with_notes(&db, "0.6.0", true, &notes())
            .unwrap()
            .should_open
    );
}

#[test]
fn mark_seen_nao_regride_e_rejeita_invalida() {
    let db = Database::open_in_memory().unwrap();
    db.meta_set(LAST_SEEN_KEY, "0.7.0").unwrap();
    mark_seen(&db, "0.6.0").unwrap();
    assert_eq!(
        db.meta_get(LAST_SEEN_KEY).unwrap().as_deref(),
        Some("0.7.0")
    );
    assert!(mark_seen(&db, "x").is_err());
    let s = state_with_notes(&db, "0.6.0", true, &notes()).unwrap();
    assert!(!s.should_open);
}

#[test]
fn mark_seen_concorrente_nunca_regride() {
    use std::sync::mpsc;
    use std::time::Duration;
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("spof.db");
    let a = Database::open(&path).unwrap();
    let b = Database::open(&path).unwrap();
    let (tx, rx) = mpsc::channel::<()>();
    std::thread::scope(|s| {
        // Instância antiga (0.6.0): depois de ler, espera a nova (0.7.0) terminar. Com a
        // transação imediata a nova fica bloqueada e a espera expira; sem ela, a antiga
        // gravaria por cima.
        let a = &a;
        let b = &b;
        let old = s.spawn(move || {
            mark_seen_with_hook(a, "0.6.0", || {
                let _ = rx.recv_timeout(Duration::from_millis(400));
            })
        });
        std::thread::sleep(Duration::from_millis(100));
        let new = s.spawn(move || {
            let r = mark_seen(b, "0.7.0");
            let _ = tx.send(());
            r
        });
        old.join().unwrap().unwrap();
        new.join().unwrap().unwrap();
    });
    assert_eq!(
        a.meta_get(LAST_SEEN_KEY).unwrap().as_deref(),
        Some("0.7.0"),
        "o marcador regrediu"
    );
}

#[test]
fn mark_seen_sequencial_entre_conexoes_fica_na_maior() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("spof.db");
    let a = Database::open(&path).unwrap();
    let b = Database::open(&path).unwrap();
    mark_seen(&b, "0.7.0").unwrap();
    mark_seen(&a, "0.6.0").unwrap();
    assert_eq!(a.meta_get(LAST_SEEN_KEY).unwrap().as_deref(), Some("0.7.0"));
}

// ---- guarda de release e conteúdo do JSON

#[test]
fn existe_nota_para_a_versao_do_workspace() {
    let current = Version::parse(env!("CARGO_PKG_VERSION")).expect("versão do workspace");
    let found = embedded_notes()
        .iter()
        .any(|n| Version::parse(&n.version).as_ref() == Some(&current));
    assert!(
        found,
        "Falta a entrada {} em crates/spof-core/src/patch_notes.json. Escreva as notas antes de lançar.",
        env!("CARGO_PKG_VERSION")
    );
}

/// Minúsculas e sem acentos, para a guarda de palavras proibidas.
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// Afirmações que o app não pode fazer (validação, reenvio automático, comprovação de
/// entrega). Substring sobre texto já passado por `fold`. É conservadora de propósito: também
/// barra negações ("não é validada"); reescreva a frase em vez de afrouxar a lista. Formas
/// como "não valida a assinatura" (3ª pessoa, sem "-ada/-ar") não são barradas.
const FORBIDDEN: &[&str] = &[
    "enviado ao moodle",
    "reenvio automatico",
    "reenvia",
    "retentativa",
    "atesta",
    "validado",
    "validada",
    "validar",
    "validacao",
    "comprova a entrega",
    "confirmado pelo moodle",
];

fn forbidden_hit(folded: &str) -> Option<&'static str> {
    FORBIDDEN.iter().copied().find(|w| folded.contains(w))
}

#[test]
fn guarda_de_palavras_proibidas_cobre_validada_e_validar() {
    for bad in [
        "Entrega validada pelo app",
        "O app vai validar o arquivo",
        "Arquivo VALIDADO",
        "Validação do arquivo",
        "Reenvio automático",
    ] {
        assert!(
            forbidden_hit(&fold(bad)).is_some(),
            "{bad:?} deveria barrar"
        );
    }
}

#[test]
fn guarda_nao_barra_texto_legitimo() {
    for ok in [
        "O app não valida a assinatura do Moodle",
        "Novo painel de novidades ao atualizar",
        "Prazos mais claros na lista",
        "Você envia de novo quando quiser, manualmente",
    ] {
        assert_eq!(forbidden_hit(&fold(ok)), None, "{ok:?} não deveria barrar");
    }
}

#[test]
fn fold_ignora_caixa_e_acentos() {
    assert_eq!(
        fold("Validação do ARQUIVO, Reenvio Automático"),
        "validacao do arquivo, reenvio automatico"
    );
    assert!(fold("com retentativa automática e validação do arquivo").contains("retentativa"));
    assert!(fold("com retentativa automática e validação do arquivo").contains("validacao"));
}

#[test]
fn ordem_de_prerelease_segue_o_semver() {
    // Mesmo prefixo: quem tem mais campos é maior.
    assert_eq!(
        compare_versions("0.6.0-rc.1.1", "0.6.0-rc.1"),
        Some(Greater)
    );
    assert_eq!(compare_versions("0.6.0-rc.1", "0.6.0-rc.1.1"), Some(Less));
    assert_eq!(compare_versions("0.6.0", "0.6.0-rc.1"), Some(Greater));
    assert_eq!(compare_versions("0.6.0-rc.1", "0.6.0"), Some(Less));
    assert_eq!(compare_versions("0.6.0-rc.2", "0.6.0-rc.1"), Some(Greater));
    assert_eq!(compare_versions("0.6.0-rc.1", "0.6.0-rc.2"), Some(Less));
    // Identificador numérico < alfanumérico, nos dois sentidos.
    assert_eq!(compare_versions("0.6.0-1", "0.6.0-alpha"), Some(Less));
    assert_eq!(compare_versions("0.6.0-alpha", "0.6.0-1"), Some(Greater));
}

#[test]
fn json_embutido_e_valido() {
    let raw: Vec<PatchNote> = serde_json::from_str(PATCH_NOTES_JSON).expect("JSON válido");
    assert!(!raw.is_empty());
    let mut seen = std::collections::HashSet::new();
    for n in &raw {
        let v =
            Version::parse(&n.version).unwrap_or_else(|| panic!("versão inválida {}", n.version));
        assert!(seen.insert(v), "versão repetida: {}", n.version);
        assert!(
            n.version.chars().next().unwrap().is_ascii_digit(),
            "use versão sem prefixo v: {}",
            n.version
        );
        assert!(
            chrono::NaiveDate::parse_from_str(&n.date, "%Y-%m-%d").is_ok(),
            "data inválida em {}",
            n.version
        );
        assert!(!n.title.trim().is_empty(), "título vazio em {}", n.version);
        assert!(!n.highlights.is_empty(), "sem destaques em {}", n.version);
        for h in &n.highlights {
            assert!(!h.text.trim().is_empty(), "texto vazio em {}", n.version);
            let lower = fold(&format!("{} {}", n.title, h.text));
            assert_eq!(
                forbidden_hit(&lower),
                None,
                "texto proibido em {}",
                n.version
            );
        }
    }
    let ordered = embedded_notes();
    assert_eq!(ordered.len(), raw.len());
    assert!(ordered
        .windows(2)
        .all(|w| compare_versions(&w[0].version, &w[1].version) == Some(Greater)));
}

#[test]
fn historico_vai_ate_a_versao_atual() {
    let h = history("0.6.0");
    assert_eq!(versions(&h), ["0.6.0"]);
    // Notas de versões futuras não vazam para quem ainda está numa versão anterior.
    assert!(history("0.5.0").is_empty());
    assert!(history("lixo").is_empty());
}
