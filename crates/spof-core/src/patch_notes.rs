//! Notas de versão ("Novidades") embutidas no binário.
//!
//! As entradas ficam em `patch_notes.json` (versionado no repositório). A decisão de abrir o
//! painel é uma função pura (`decide`), testada; o estado "última versão vista" fica em
//! `app_meta` (por aparelho, nunca sincronizado).

use crate::storage::Database;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

pub const PATCH_NOTES_JSON: &str = include_str!("patch_notes.json");
/// Chave em `app_meta` com a última versão cujas notas o usuário já viu.
pub const LAST_SEEN_KEY: &str = "patch_notes_last_seen";
/// Máximo de versões acumuladas mostradas de uma vez no painel.
pub const MAX_UNSEEN: usize = 5;
/// Máximo de versões no histórico.
pub const MAX_HISTORY: usize = 20;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum HighlightKind {
    Novo,
    Melhoria,
    Correcao,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Highlight {
    pub kind: HighlightKind,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchNote {
    pub version: String,
    pub date: String,
    pub title: String,
    pub highlights: Vec<Highlight>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchNotesStateDto {
    pub current_version: String,
    /// O painel deve abrir sozinho agora.
    pub should_open: bool,
    /// Há notas que o usuário ainda não viu (liga a bolinha da barra lateral).
    pub has_unseen: bool,
    /// Notas a destaque: as não vistas (mais nova primeiro) ou, sem novidades, a da versão atual.
    pub featured: Vec<PatchNote>,
}

// ---------------------------------------------------------------- versões

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum PreId {
    Num(u64),
    Text(String),
}

/// Versão semântica mínima: `MAJOR.MINOR.PATCH[-pré-release][+build]`, com `v` opcional.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<PreId>,
}

impl Version {
    pub fn parse(input: &str) -> Option<Version> {
        let s = input.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut parts = core.split('.');
        let mut num = || -> Option<u64> {
            let p = parts.next()?;
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p.parse().ok()
        };
        let (major, minor, patch) = (num()?, num()?, num()?);
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(p) => p
                .split('.')
                .map(|id| {
                    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    {
                        None
                    } else if id.bytes().all(|b| b.is_ascii_digit()) {
                        id.parse().ok().map(PreId::Num)
                    } else {
                        Some(PreId::Text(id.to_string()))
                    }
                })
                .collect::<Option<Vec<_>>>()?,
        };
        Some(Version {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (PreId::Num(a), PreId::Num(b)) => a.cmp(b),
            (PreId::Num(_), PreId::Text(_)) => Ordering::Less,
            (PreId::Text(_), PreId::Num(_)) => Ordering::Greater,
            (PreId::Text(a), PreId::Text(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Compara duas versões; `None` se alguma for inválida.
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    Some(Version::parse(a)?.cmp(&Version::parse(b)?))
}

// ---------------------------------------------------------------- notas

/// Notas embutidas, da mais nova para a mais antiga. Entradas com versão inválida são ignoradas
/// (os testes garantem que não existem); JSON ilegível vira lista vazia, sem derrubar o app.
pub fn embedded_notes() -> Vec<PatchNote> {
    parse_notes(PATCH_NOTES_JSON)
}

pub fn parse_notes(json: &str) -> Vec<PatchNote> {
    let mut notes: Vec<(Version, PatchNote)> = serde_json::from_str::<Vec<PatchNote>>(json)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|n| Version::parse(&n.version).map(|v| (v, n)))
        .collect();
    notes.sort_by(|a, b| b.0.cmp(&a.0));
    notes.into_iter().map(|(_, n)| n).collect()
}

/// Resultado da regra de abertura automática.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub open: bool,
    /// Notas a mostrar (mais nova primeiro), só quando `open`.
    pub show: Vec<PatchNote>,
    /// Valor a gravar como "última versão vista" já, sem o usuário fechar nada.
    pub record: Option<String>,
}

impl Decision {
    fn nothing() -> Self {
        Decision {
            open: false,
            show: Vec::new(),
            record: None,
        }
    }
}

/// Decide se o painel abre. `notes` deve vir ordenada (mais nova primeiro).
///
/// - versão atual inválida: nada acontece;
/// - sem registro e sem dados: instalação nova, grava a versão em silêncio;
/// - sem registro e com dados: usuário antigo, mostra as notas até a versão atual;
/// - atual > vista: mostra as notas em (vista, atual] (sem notas: só grava);
/// - atual == vista ou atual < vista (downgrade): nada, e o marcador não regride.
pub fn decide(
    current: &str,
    last_seen: Option<&str>,
    has_user_data: bool,
    notes: &[PatchNote],
) -> Decision {
    let Some(cur) = Version::parse(current) else {
        return Decision::nothing();
    };
    let seen = last_seen.and_then(Version::parse);
    if seen.is_none() && !has_user_data {
        return Decision {
            record: Some(current.to_string()),
            ..Decision::nothing()
        };
    }
    if let Some(s) = &seen {
        if cur <= *s {
            return Decision::nothing();
        }
    }
    let show = notes_between(notes, seen.as_ref(), &cur, MAX_UNSEEN);
    if show.is_empty() {
        return Decision {
            record: Some(current.to_string()),
            ..Decision::nothing()
        };
    }
    Decision {
        open: true,
        show,
        record: None,
    }
}

fn notes_between(
    notes: &[PatchNote],
    after: Option<&Version>,
    upto: &Version,
    limit: usize,
) -> Vec<PatchNote> {
    notes
        .iter()
        .filter(|n| {
            Version::parse(&n.version).is_some_and(|v| v <= *upto && after.is_none_or(|a| v > *a))
        })
        .take(limit)
        .cloned()
        .collect()
}

// ---------------------------------------------------------------- com banco

/// Estado para a interface. Em instalação nova grava a versão em silêncio; falha ao gravar só
/// vai para stderr.
pub fn state(
    db: &Database,
    current: &str,
    has_session: bool,
) -> Result<PatchNotesStateDto, String> {
    state_with_notes(db, current, has_session, &embedded_notes())
}

pub fn state_with_notes(
    db: &Database,
    current: &str,
    has_session: bool,
    notes: &[PatchNote],
) -> Result<PatchNotesStateDto, String> {
    let last_seen = db.meta_get(LAST_SEEN_KEY).map_err(|e| e.to_string())?;
    let has_data = has_session || db.has_user_data().map_err(|e| e.to_string())?;
    let decision = decide(current, last_seen.as_deref(), has_data, notes);
    if let Some(v) = &decision.record {
        if let Err(e) = db.meta_set(LAST_SEEN_KEY, v) {
            eprintln!("0spof: não foi possível gravar a versão das novidades: {e}");
        }
    }
    let featured = if decision.open {
        decision.show
    } else {
        // Sem novidades: a sidebar abre a versão atual (ou a mais recente até ela).
        let cur = Version::parse(current);
        cur.map(|c| notes_between(notes, None, &c, 1))
            .unwrap_or_default()
    };
    Ok(PatchNotesStateDto {
        current_version: current.to_string(),
        should_open: decision.open,
        has_unseen: decision.open,
        featured,
    })
}

/// Histórico: todas as notas até a versão atual, da mais nova para a mais antiga.
pub fn history(current: &str) -> Vec<PatchNote> {
    match Version::parse(current) {
        Some(c) => notes_between(&embedded_notes(), None, &c, MAX_HISTORY),
        None => Vec::new(),
    }
}

/// Marca a versão atual como vista, sem nunca regredir o marcador. Leitura, comparação e
/// gravação acontecem numa única transação imediata, então duas instâncias de versões
/// diferentes sobre o mesmo banco não se atropelam.
pub fn mark_seen(db: &Database, current: &str) -> Result<(), String> {
    mark_seen_with_hook(db, current, || {})
}

/// Como `mark_seen`; `between` roda depois de ler o marcador e antes de gravar (só os testes
/// usam, para forçar a intercalação de duas instâncias).
fn mark_seen_with_hook(db: &Database, current: &str, between: impl FnOnce()) -> Result<(), String> {
    let cur = Version::parse(current).ok_or_else(|| format!("versão inválida: {current}"))?;
    db.meta_update(LAST_SEEN_KEY, |stored| {
        between();
        match stored.and_then(Version::parse) {
            Some(s) if s >= cur => None,
            _ => Some(current.to_string()),
        }
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "patch_notes_tests.rs"]
mod tests;
