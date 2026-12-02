use super::*;
use crate::models::{Activity, ActivityType, Course, OutboxItem, OutboxStatus, Section};
use chrono::Utc;
use tempfile::NamedTempFile;

#[test]
fn test_in_memory_db_schema() {
    let db = Database::open_in_memory().expect("in-memory db failed");
    let courses = db.get_courses().expect("failed to get courses");
    assert!(courses.is_empty());
}

#[test]
fn test_file_db_schema() {
    let temp = NamedTempFile::new().expect("temp file failed");
    let db = Database::open(temp.path()).expect("file db failed");
    let courses = db.get_courses().expect("failed to get courses");
    assert!(courses.is_empty());
}

#[test]
fn test_courses_crud() {
    let db = Database::open_in_memory().unwrap();
    let course = Course {
        id: 10,
        fullname: "Sistemas Operacionais".to_string(),
        shortname: "SO".to_string(),
        summary: Some("Ementa de SO".to_string()),
        last_synced_at: Some(Utc::now()),
        is_muted: false,
    };

    db.upsert_course(&course).unwrap();
    let fetched = db.get_course(10).unwrap().expect("course not found");
    assert_eq!(fetched.fullname, "Sistemas Operacionais");
    assert!(!fetched.is_muted);

    // Update
    let updated_course = Course {
        id: 10,
        fullname: "Sistemas Operacionais Avançados".to_string(),
        shortname: "SO-Adv".to_string(),
        summary: None,
        last_synced_at: None,
        is_muted: false,
    };
    db.upsert_course(&updated_course).unwrap();
    let fetched_updated = db.get_course(10).unwrap().unwrap();
    assert_eq!(fetched_updated.fullname, "Sistemas Operacionais Avançados");
    assert_eq!(fetched_updated.summary, None);
}

#[test]
fn test_sections_and_activities() {
    let db = Database::open_in_memory().unwrap();
    let course = Course {
        id: 1,
        fullname: "Cálculo 1".to_string(),
        shortname: "CALC1".to_string(),
        summary: None,
        last_synced_at: None,
        is_muted: false,
    };
    db.upsert_course(&course).unwrap();

    let section = Section {
        id: 100,
        course_id: 1,
        name: "Limites e Derivadas".to_string(),
        summary: None,
        activities: Vec::new(),
    };
    db.upsert_section(&section).unwrap();

    let activity1 = Activity {
        id: 1001,
        section_id: 100,
        title: "Lista 1 - Limites".to_string(),
        activity_type: ActivityType::Assign,
        url: Some("https://moodle/assign/1".to_string()),
        description: Some("Resolver exercícios 1 a 10".to_string()),
        local_file_path: None,
        content_mime: None,
        due_date: Some(Utc::now()),
        is_submitted: false,
    };
    let activity2 = Activity {
        id: 1002,
        section_id: 100,
        title: "Apostila de Limites".to_string(),
        activity_type: ActivityType::Resource,
        url: None,
        description: None,
        local_file_path: None,
        content_mime: None,
        due_date: None,
        is_submitted: true,
    };

    db.upsert_activity(&activity1).unwrap();
    db.upsert_activity(&activity2).unwrap();

    db.update_activity_local_file(1002, "C:/cache/apostila.pdf", "application/pdf")
        .unwrap();
    let fetched_act2 = db.get_activity(1002).unwrap().unwrap();
    assert_eq!(
        fetched_act2.local_file_path.as_deref(),
        Some("C:/cache/apostila.pdf")
    );
    assert_eq!(
        fetched_act2.content_mime.as_deref(),
        Some("application/pdf")
    );

    db.update_activity_url(1001, "https://meet.google.com/xyz-1234")
        .unwrap();
    let fetched_act1 = db.get_activity(1001).unwrap().unwrap();
    assert_eq!(
        fetched_act1.url.as_deref(),
        Some("https://meet.google.com/xyz-1234")
    );

    let acts = db.get_activities_by_section(100).unwrap();
    assert_eq!(acts.len(), 2);

    let sections = db.get_sections_by_course(1).unwrap();
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].activities.len(), 2);

    let upcoming = db.get_upcoming_deadlines().unwrap();
    assert_eq!(upcoming.len(), 1);
    assert_eq!(upcoming[0].id, 1001);
}

#[test]
fn test_outbox_items_crud() {
    let db = Database::open_in_memory().unwrap();
    let mut item = OutboxItem::new(
        55,
        "relatorio.pdf".to_string(),
        "hash_123456789".to_string(),
        "/caminho/relatorio.pdf".to_string(),
    );

    let id = db.insert_outbox_item(&item).unwrap();
    assert!(id > 0);
    item.id = Some(id);

    let fetched = db.get_outbox_item(id).unwrap().expect("item not found");
    assert_eq!(fetched.filename, "relatorio.pdf");
    assert_eq!(fetched.status, OutboxStatus::Pending);

    let pending = db.get_pending_outbox_items().unwrap();
    assert_eq!(pending.len(), 1);

    // Update item with failure and retry
    item.record_failure("Erro 500 no Moodle".to_string());
    db.update_outbox_item(&item).unwrap();

    let fetched_failed = db.get_outbox_item(id).unwrap().unwrap();
    assert_eq!(fetched_failed.status, OutboxStatus::Failed);
    assert_eq!(fetched_failed.retry_count, 1);
    assert_eq!(
        fetched_failed.last_error.as_deref(),
        Some("Erro 500 no Moodle")
    );

    // Mark delivered
    item.record_success();
    db.update_outbox_item(&item).unwrap();

    let pending_after = db.get_pending_outbox_items().unwrap();
    assert!(pending_after.is_empty());
}

#[test]
fn test_activity_submission_details_and_upcoming_deadlines() {
    let db = Database::open_in_memory().unwrap();
    let course = Course {
        id: 10,
        fullname: "Algoritmos".to_string(),
        shortname: "ALG".to_string(),
        summary: None,
        last_synced_at: None,
        is_muted: false,
    };
    db.upsert_course(&course).unwrap();
    let section = Section {
        id: 101,
        course_id: 10,
        name: "Módulo 1".to_string(),
        summary: None,
        activities: Vec::new(),
    };
    db.upsert_section(&section).unwrap();

    let assign = Activity {
        id: 501,
        section_id: 101,
        title: "EP1".to_string(),
        activity_type: ActivityType::Assign,
        url: Some("https://moodle/mod/assign/view.php?id=501".to_string()),
        description: None,
        local_file_path: None,
        content_mime: None,
        due_date: None,
        is_submitted: false,
    };
    db.upsert_activity(&assign).unwrap();

    // As an unsubmitted assignment, it appears in upcoming deadlines
    let deadlines = db.get_upcoming_deadlines().unwrap();
    assert_eq!(deadlines.len(), 1);
    assert_eq!(deadlines[0].id, 501);

    // When course is muted, its deadlines are hidden
    db.set_course_muted(10, true).unwrap();
    let course_muted = db.get_course(10).unwrap().unwrap();
    assert!(course_muted.is_muted);

    let deadlines_muted = db.get_upcoming_deadlines().unwrap();
    assert!(deadlines_muted.is_empty());

    // When unmuted, deadlines reappear
    db.set_course_muted(10, false).unwrap();
    let deadlines_unmuted = db.get_upcoming_deadlines().unwrap();
    assert_eq!(deadlines_unmuted.len(), 1);

    // Update with parsed due date and submitted = true
    let future_date = Utc::now() + chrono::Duration::days(3);
    db.update_activity_submission_details(501, true, Some(future_date))
        .unwrap();

    let updated = db.get_activity(501).unwrap().unwrap();
    assert!(updated.is_submitted);
    assert!(updated.due_date.is_some());

    // Once submitted, it no longer appears in upcoming deadlines
    let deadlines_after = db.get_upcoming_deadlines().unwrap();
    assert!(deadlines_after.is_empty());
}

#[test]
fn test_legacy_schema_migration_without_is_muted() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    // Simulate legacy schema created before is_muted column was introduced
    conn.execute_batch(
        r#"
        CREATE TABLE courses (
            id INTEGER PRIMARY KEY,
            fullname TEXT NOT NULL,
            shortname TEXT NOT NULL,
            summary TEXT,
            last_synced_at TEXT
        );
        "#,
    )
    .unwrap();

    // Now run initialize_schema on this legacy connection
    super::schema::initialize_schema(&conn).expect("migration of legacy schema must succeed");

    // Verify is_muted column and index were successfully added
    conn.execute(
        "INSERT INTO courses (id, fullname, shortname, is_muted) VALUES (1, 'Legacy', 'LEG', 0)",
        [],
    )
    .unwrap();
}

#[test]
fn test_activity_index_and_batched_due_dates() {
    use chrono::Duration;
    let db = Database::open_in_memory().unwrap();
    for (cid, short) in [(1, "AAA"), (2, "BBB")] {
        db.upsert_course(&crate::models::Course {
            id: cid,
            fullname: format!("Curso {short}"),
            shortname: short.into(),
            summary: None,
            last_synced_at: None,
            is_muted: false,
        })
        .unwrap();
        db.upsert_section(&crate::models::Section {
            id: cid * 10,
            course_id: cid,
            name: format!("Seção {short}"),
            summary: None,
            activities: vec![],
        })
        .unwrap();
    }
    let due = chrono::Utc::now() + Duration::days(3);
    for (id, sec, due_date) in [(1, 10, Some(due)), (2, 20, None), (3, 20, Some(due))] {
        db.upsert_activity(&crate::models::Activity {
            id,
            section_id: sec,
            title: format!("A{id}"),
            activity_type: crate::models::ActivityType::Assign,
            url: None,
            description: None,
            local_file_path: None,
            content_mime: None,
            due_date,
            is_submitted: false,
        })
        .unwrap();
    }

    let index = db.list_activity_index().unwrap();
    assert_eq!(index.len(), 3);
    assert_eq!(index[0].course_short, "AAA");
    assert_eq!(index[0].section_name, "Seção AAA");
    assert_eq!(index[2].course_id, 2);

    let dues = db.get_activity_due_dates(&[1, 2, 3, 999]).unwrap();
    assert_eq!(dues.len(), 2, "sem prazo e desconhecidos ficam de fora");
    assert_eq!(dues[&1].to_rfc3339(), due.to_rfc3339());
    assert!(db.get_activity_due_dates(&[]).unwrap().is_empty());
}

#[test]
fn test_outbox_queries_share_row_mapping() {
    let db = Database::open_in_memory().unwrap();
    let mut delivered = crate::models::OutboxItem::new(1, "a".into(), "h".into(), "/a".into());
    delivered.record_success();
    let id1 = db.insert_outbox_item(&delivered).unwrap();
    let id2 = db
        .insert_outbox_item(&crate::models::OutboxItem::new(
            2,
            "b".into(),
            "h2".into(),
            "/b".into(),
        ))
        .unwrap();

    let all = db.get_all_outbox_items().unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(db.get_pending_outbox_items().unwrap().len(), 1);
    let single = db.get_outbox_item(id1).unwrap().unwrap();
    assert_eq!(single, all[0]);
    assert_eq!(db.get_outbox_item(id2).unwrap().unwrap(), all[1]);
    assert!(db.get_outbox_item(12345).unwrap().is_none());
}

#[test]
fn test_due_dates_lookup_covers_more_than_one_batch() {
    use chrono::Duration;
    let db = Database::open_in_memory().unwrap();
    db.upsert_course(&crate::models::Course {
        id: 1,
        fullname: "C".into(),
        shortname: "C".into(),
        summary: None,
        last_synced_at: None,
        is_muted: false,
    })
    .unwrap();
    db.upsert_section(&crate::models::Section {
        id: 10,
        course_id: 1,
        name: "S".into(),
        summary: None,
        activities: vec![],
    })
    .unwrap();
    let base = chrono::Utc::now() + Duration::days(1);
    // 1200 ids: 3 lotes (500 + 500 + 200); cada atividade tem um prazo diferente
    for id in 1..=1200i64 {
        db.upsert_activity(&crate::models::Activity {
            id,
            section_id: 10,
            title: format!("A{id}"),
            activity_type: crate::models::ActivityType::Assign,
            url: None,
            description: None,
            local_file_path: None,
            content_mime: None,
            due_date: Some(base + Duration::minutes(id)),
            is_submitted: false,
        })
        .unwrap();
    }
    let ids: Vec<i64> = (1..=1200).collect();
    let dues = db.get_activity_due_dates(&ids).unwrap();
    assert_eq!(dues.len(), 1200, "nenhum lote pode ser perdido");
    // bordas dos lotes
    for id in [1i64, 500, 501, 1000, 1001, 1200] {
        assert_eq!(dues[&id], dues[&1] + Duration::minutes(id - 1), "id {id}");
    }
    // mistura de ids válidos e inexistentes entre lotes
    let mixed: Vec<i64> = (400..=700).chain(5000..5100).collect();
    assert_eq!(db.get_activity_due_dates(&mixed).unwrap().len(), 301);
}

#[test]
fn test_due_dates_lookup_slices_ids_into_batches() {
    let db = Database::open_in_memory().unwrap();
    let ids: Vec<i64> = (1..=11).collect();
    // sem fatiamento seria 1 consulta; com lote 4 são 3 (4 + 4 + 3)
    let (_, queries) = db.lookup_due_dates(&ids, 4).unwrap();
    assert_eq!(queries, 3);
    let (_, queries) = db.lookup_due_dates(&ids, 11).unwrap();
    assert_eq!(queries, 1);
    // lote 0 não trava nem perde ids (vira 1)
    let (_, queries) = db.lookup_due_dates(&ids, 0).unwrap();
    assert_eq!(queries, 11);
    assert_eq!(db.lookup_due_dates(&[], 4).unwrap().1, 0);
    // o lote de produção precisa caber no limite de variáveis do SQLite
    const { assert!(super::courses::DUE_DATES_BATCH <= 999) };
}

#[test]
fn test_public_due_dates_lookup_uses_the_production_batch_size() {
    let db = Database::open_in_memory().unwrap();
    let n = super::courses::DUE_DATES_BATCH * 2 + 1;
    let ids: Vec<i64> = (1..=n as i64).collect();
    let before = db.due_date_query_count();
    db.get_activity_due_dates(&ids).unwrap();
    // 2 lotes cheios + 1 resto; sem fatiamento (ou com lote enorme) seria 1 consulta
    assert_eq!(db.due_date_query_count() - before, 3);
}

#[test]
fn test_activity_files_legacy_migration_backfills_and_is_idempotent() {
    let dir = tempfile::TempDir::new().unwrap();
    let db_path = dir.path().join("legacy.db");

    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE courses (id INTEGER PRIMARY KEY, fullname TEXT NOT NULL, shortname TEXT NOT NULL, summary TEXT, last_synced_at TEXT);
            CREATE TABLE sections (id INTEGER PRIMARY KEY, course_id INTEGER NOT NULL, name TEXT NOT NULL, summary TEXT);
            CREATE TABLE activities (
                id INTEGER PRIMARY KEY, section_id INTEGER NOT NULL, title TEXT NOT NULL,
                activity_type TEXT NOT NULL, url TEXT, description TEXT,
                local_file_path TEXT, content_mime TEXT, due_date TEXT, is_submitted INTEGER NOT NULL DEFAULT 0
            );
            INSERT INTO courses (id, fullname, shortname) VALUES (1, 'Redes', 'RED');
            INSERT INTO sections (id, course_id, name) VALUES (10, 1, 'S1');
            INSERT INTO activities (id, section_id, title, activity_type, url, local_file_path, content_mime)
            VALUES (101, 10, 'Apostila 1', 'resource', 'https://moodle/101', '/cache/101.pdf', 'application/pdf');
            INSERT INTO activities (id, section_id, title, activity_type, url, local_file_path, content_mime)
            VALUES (102, 10, 'Sem arquivo', 'assign', NULL, NULL, NULL);
            "#,
        )
        .unwrap();
    }

    let db = Database::open(&db_path).unwrap();
    let files_101 = db.get_activity_files(101).unwrap();
    assert_eq!(files_101.len(), 1);
    assert_eq!(files_101[0].label, "Apostila 1");
    assert_eq!(files_101[0].local_file_path, "/cache/101.pdf");
    assert_eq!(
        files_101[0].content_mime.as_deref(),
        Some("application/pdf")
    );
    assert!(db.get_activity_files(102).unwrap().is_empty());

    drop(db);
    let db_reopened = Database::open(&db_path).unwrap();
    assert_eq!(db_reopened.get_activity_files(101).unwrap().len(), 1);
}

#[test]
fn test_activity_files_crud_primary_mirror_batching_and_wipe() {
    use crate::models::{Activity, ActivityFile, ActivityType, Course, Section};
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
    db.upsert_section(&Section {
        id: 10,
        course_id: 1,
        name: "S1".into(),
        summary: None,
        activities: vec![],
    })
    .unwrap();
    db.upsert_activity(&Activity {
        id: 50,
        section_id: 10,
        title: "Trabalho 1".into(),
        activity_type: ActivityType::Assign,
        url: Some("https://moodle/assign/50".into()),
        description: None,
        local_file_path: None,
        content_mime: None,
        due_date: None,
        is_submitted: false,
    })
    .unwrap();

    // Primeiro arquivo espelha em activities.local_file_path
    let id1 = db
        .upsert_activity_file(&ActivityFile {
            id: None,
            activity_id: 50,
            label: "roteiro.pdf".into(),
            source_url: Some("https://moodle/roteiro.pdf".into()),
            local_file_path: "/cache/50_roteiro.pdf".into(),
            content_mime: Some("application/pdf".into()),
        })
        .unwrap();
    // Segundo arquivo não sobrescreve o primário em activities
    let id2 = db
        .upsert_activity_file(&ActivityFile {
            id: None,
            activity_id: 50,
            label: "dados.png".into(),
            source_url: Some("https://moodle/dados.png".into()),
            local_file_path: "/cache/50_dados.png".into(),
            content_mime: Some("image/png".into()),
        })
        .unwrap();
    // Re-upsert do mesmo caminho atualiza sem duplicar
    let id1_again = db
        .upsert_activity_file(&ActivityFile {
            id: None,
            activity_id: 50,
            label: "Roteiro Final".into(),
            source_url: None,
            local_file_path: "/cache/50_roteiro.pdf".into(),
            content_mime: Some("application/pdf".into()),
        })
        .unwrap();

    assert_ne!(id1, id2);
    assert_eq!(id1, id1_again);

    let act = db.get_activity(50).unwrap().unwrap();
    assert_eq!(
        act.local_file_path.as_deref(),
        Some("/cache/50_roteiro.pdf")
    );

    let files = db.get_activity_files(50).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].label, "Roteiro Final");
    assert_eq!(
        files[0].source_url.as_deref(),
        Some("https://moodle/roteiro.pdf")
    );
    assert_eq!(files[1].label, "dados.png");

    let map = db.get_activity_files_map(&[50, 999]).unwrap();
    assert_eq!(map.get(&50).map(Vec::len), Some(2));
    assert!(!map.contains_key(&999));

    // Caminho vazio é rejeitado
    assert!(db
        .upsert_activity_file(&ActivityFile {
            id: None,
            activity_id: 50,
            label: "vazio".into(),
            source_url: None,
            local_file_path: "   ".into(),
            content_mime: None,
        })
        .is_err());

    db.wipe_all_data().unwrap();
    assert!(db.list_all_activity_files().unwrap().is_empty());
}
