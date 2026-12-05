//! Cache dos tópicos de fórum já lidos, para a sincronização não reabrir discussões que não
//! mudaram. Fica em `app_meta` (`forum_cache:<id da atividade>`) como JSON:
//! `url do tópico → (assinatura da linha na lista, posts lidos)`.

use crate::crawler::forum_parser::{ForumDiscussionSummary, ForumPost};
use crate::storage::Database;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Prefixo das chaves em `app_meta` (usado também ao apagar todos os dados).
pub const FORUM_CACHE_KEY_PREFIX: &str = "forum_cache:";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CachedDiscussion {
    pub signature: String,
    pub posts: Vec<ForumPost>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ForumCache {
    pub discussions: BTreeMap<String, CachedDiscussion>,
}

pub(crate) fn cache_key(activity_id: i64) -> String {
    format!("{FORUM_CACHE_KEY_PREFIX}{activity_id}")
}

impl ForumCache {
    /// Cache gravado do fórum; ausente ou ilegível vira cache vazio (tudo é reaberto).
    pub fn load(db: &Database, activity_id: i64) -> Self {
        db.meta_get(&cache_key(activity_id))
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, db: &Database, activity_id: i64) -> crate::error::Result<()> {
        let json = serde_json::to_string(self)?;
        db.meta_set(&cache_key(activity_id), &json)
    }

    /// Posts guardados do tópico, se a linha da lista continua igual à da última leitura.
    pub fn reusable_posts(&self, summary: &ForumDiscussionSummary) -> Option<&[ForumPost]> {
        let signature = summary.signature.as_deref()?;
        let cached = self.discussions.get(&summary.url)?;
        (cached.signature == signature && !cached.posts.is_empty()).then_some(&cached.posts[..])
    }

    /// Novo cache só com os tópicos listados agora (os que sumiram da lista são esquecidos).
    /// Tópicos sem assinatura ou sem posts lidos (falha ao abrir) não entram: serão reabertos.
    pub fn from_items(items: &[(ForumDiscussionSummary, Vec<ForumPost>)]) -> Self {
        let discussions = items
            .iter()
            .filter(|(_, posts)| !posts.is_empty())
            .filter_map(|(summary, posts)| {
                let signature = summary.signature.clone()?;
                Some((
                    summary.url.clone(),
                    CachedDiscussion {
                        signature,
                        posts: posts.clone(),
                    },
                ))
            })
            .collect();
        Self { discussions }
    }
}

#[path = "forum_cache_tests.rs"]
#[cfg(test)]
mod tests;
