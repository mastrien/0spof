use super::*;

fn summary(url: &str, signature: Option<&str>) -> ForumDiscussionSummary {
    ForumDiscussionSummary {
        url: url.to_string(),
        title: "Aviso".to_string(),
        author: None,
        date: None,
        signature: signature.map(str::to_string),
    }
}

fn post(body: &str) -> ForumPost {
    ForumPost {
        subject: "Aviso".to_string(),
        author: None,
        date: None,
        body_html: body.to_string(),
        attachments: vec![],
    }
}

#[test]
fn reuses_only_when_signature_matches_and_posts_exist() {
    let cache = ForumCache::from_items(&[
        (summary("u1", Some("s1")), vec![post("a")]),
        (summary("u2", Some("s2")), vec![]),
        (summary("u3", None), vec![post("c")]),
    ]);
    assert_eq!(
        cache.discussions.len(),
        1,
        "sem posts ou sem assinatura não entra"
    );

    assert_eq!(
        cache.reusable_posts(&summary("u1", Some("s1"))),
        Some(&[post("a")][..])
    );
    assert!(cache
        .reusable_posts(&summary("u1", Some("s1-mudou")))
        .is_none());
    assert!(cache.reusable_posts(&summary("u1", None)).is_none());
    assert!(cache.reusable_posts(&summary("u2", Some("s2"))).is_none());
    assert!(cache
        .reusable_posts(&summary("outro", Some("s1")))
        .is_none());
}

#[test]
fn round_trips_through_app_meta_and_tolerates_garbage() {
    let db = Database::open_in_memory().unwrap();
    assert_eq!(ForumCache::load(&db, 7), ForumCache::default());

    let cache = ForumCache::from_items(&[(summary("u1", Some("s1")), vec![post("a")])]);
    cache.save(&db, 7).unwrap();
    assert_eq!(ForumCache::load(&db, 7), cache);
    assert_eq!(
        ForumCache::load(&db, 8),
        ForumCache::default(),
        "por atividade"
    );

    db.meta_set(&cache_key(7), "{lixo").unwrap();
    assert_eq!(ForumCache::load(&db, 7), ForumCache::default());
}

#[test]
fn wipe_all_data_forgets_forum_caches() {
    let db = Database::open_in_memory().unwrap();
    ForumCache::from_items(&[(summary("u1", Some("s1")), vec![post("a")])])
        .save(&db, 7)
        .unwrap();
    db.wipe_all_data().unwrap();
    assert!(db.meta_get(&cache_key(7)).unwrap().is_none());
}
