use crate::auth::{session::parser::extract_sesskey, MoodleClient, MoodleSession};
use crate::crawler::ajax::{fetch_ajax_courses, is_session_rejected};
use crate::crawler::forum_cache::ForumCache;
use crate::crawler::{
    activity_page_parser, assignment_parser, book_parser, folder_parser, forum_parser,
    inline_images, parser, resource, AttachmentLink,
};
use crate::error::{Result, SpofError};
use crate::models::{Activity, ActivityFile, ActivityType, Course};
use crate::storage::Database;
use reqwest::header::COOKIE;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const MAX_FORUM_DISCUSSIONS: usize = 10;
const MAX_BOOK_CHAPTERS: usize = 80;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SyncSummary {
    pub courses_synced: usize,
    pub sections_synced: usize,
    pub activities_synced: usize,
    #[serde(default)]
    pub resources_cached: usize,
}

/// Diretório de cache SEMPRE absoluto: um valor relativo (`SPOF_CACHE_DIR`
/// relativo ou o fallback `0spof_cache`) é resolvido contra o diretório de
/// trabalho atual, para que `local_file_path` gravado seja absoluto.
pub fn default_cache_dir() -> PathBuf {
    cache_dir_from_env(|k| std::env::var_os(k), std::env::current_dir().ok())
}

/// Núcleo puro de [`default_cache_dir`]: recebe o ambiente e o cwd.
/// Sem cwd (falha ao obtê-lo) devolve o valor como veio.
pub(crate) fn cache_dir_from_env(
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
    cwd: Option<PathBuf>,
) -> PathBuf {
    let dir = crate::paths::resolve_cache_dir(env);
    match cwd {
        Some(cwd) => crate::paths::absolutize_against(dir, &cwd),
        None => dir,
    }
}

/// Preferências que mudam o que a sincronização visita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncOptions {
    /// Não abre as páginas de disciplinas silenciadas (só atualiza nome/resumo vindos do painel).
    pub skip_muted_courses: bool,
    /// Sincronização completa: recheca tudo, inclusive tarefas entregues e encerradas e
    /// tópicos de fórum que não mudaram. A padrão (`false`) pula esses.
    pub full: bool,
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self {
            skip_muted_courses: true,
            full: false,
        }
    }
}

/// Prefixo em `app_meta` da marca "este aparelho já abriu a tarefa entregue e encerrada e
/// baixou os anexos dela". É local: não vai no backup nem no pareamento.
pub const ASSIGN_CHECKED_KEY_PREFIX: &str = "assign_closed_checked:";

pub(crate) fn assign_checked_key(activity_id: i64) -> String {
    format!("{ASSIGN_CHECKED_KEY_PREFIX}{activity_id}")
}

/// Tarefa entregue e com prazo vencido (sem prazo conhecido não conta como encerrada).
pub(crate) fn is_submitted_and_closed(act: &Activity, now: chrono::DateTime<chrono::Utc>) -> bool {
    act.activity_type == ActivityType::Assign
        && act.is_submitted
        && act.due_date.is_some_and(|due| due < now)
}

/// Na sync padrão, a tarefa entregue e encerrada não é reaberta (nota e comentários novos só
/// aparecem na sync completa), desde que este aparelho já a tenha aberto nesse estado
/// (`checked_here`). Sem isso, um aparelho que recebeu a tarefa por pareamento ou backup
/// nunca baixaria os anexos dela.
pub(crate) fn can_skip_assignment(
    act: &Activity,
    now: chrono::DateTime<chrono::Utc>,
    options: &SyncOptions,
    checked_here: bool,
) -> bool {
    !options.full && checked_here && is_submitted_and_closed(act, now)
}

/// Disciplinas cujas páginas a sincronização deve abrir, conforme as opções.
pub(crate) fn courses_to_crawl(courses: Vec<Course>, options: &SyncOptions) -> Vec<Course> {
    courses
        .into_iter()
        .filter(|c| !(options.skip_muted_courses && c.is_muted))
        .collect()
}

/// Resultado de baixar a lista de anexos de uma atividade.
#[derive(Debug)]
pub(crate) struct AttachmentBatch {
    /// Anexos baixados agora.
    pub cached: usize,
    /// Primeiro erro (não fatal) entre os anexos que falharam; os demais foram tentados.
    pub error: Option<SpofError>,
}

/// Orquestrador de raspagem e sincronização offline de cursos, atividades e recursos.
pub struct CourseCrawler {
    db: Database,
    client: MoodleClient,
    cache_dir: PathBuf,
    options: SyncOptions,
}

impl CourseCrawler {
    pub fn new(db: Database, client: MoodleClient) -> Self {
        Self {
            db,
            client,
            cache_dir: default_cache_dir(),
            options: SyncOptions::default(),
        }
    }

    pub fn with_options(mut self, options: SyncOptions) -> Self {
        self.options = options;
        self
    }

    pub fn with_cache_dir(mut self, cache_dir: PathBuf) -> Self {
        self.cache_dir = cache_dir;
        self
    }

    pub fn sync_from_dashboard_html(&self, html: &str) -> Result<usize> {
        let courses = parser::parse_dashboard_courses(html);
        for course in &courses {
            self.db.upsert_course(course)?;
        }
        Ok(courses.len())
    }

    pub fn sync_from_ajax_courses_json(&self, json_str: &str) -> Result<usize> {
        let courses = parser::parse_ajax_enrolled_courses(json_str);
        for course in &courses {
            self.db.upsert_course(course)?;
        }
        Ok(courses.len())
    }

    pub fn sync_from_course_html(&self, course_id: i64, html: &str) -> Result<(usize, usize)> {
        let sections = parser::parse_course_sections(html, course_id);
        let mut total_acts = 0;

        for section in &sections {
            self.db.upsert_section(section)?;
            for act in &section.activities {
                self.db.upsert_activity(act)?;
                total_acts += 1;
            }
        }
        Ok((sections.len(), total_acts))
    }

    pub async fn download_activity(&self, activity_id: i64, allow_video: bool) -> Result<String> {
        let session = self
            .client
            .session()
            .ok_or_else(|| SpofError::Authentication("Sessão ausente para download".to_string()))?;
        let activity = self.db.get_activity(activity_id)?.ok_or_else(|| {
            SpofError::Validation(format!("Atividade #{} não encontrada", activity_id))
        })?;
        let url = activity.url.as_deref().ok_or_else(|| {
            SpofError::Validation("Atividade não possui URL associada".to_string())
        })?;

        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| SpofError::Network(format!("Falha ao construir cliente HTTP: {}", e)))?;

        match &activity.activity_type {
            ActivityType::Other(m) if m == "page" => {
                let (html_path, _) = self
                    .cache_page_activity(&http, session, &activity, url, allow_video, false)
                    .await?;
                return Ok(html_path);
            }
            ActivityType::Other(m) if m == "book" => {
                let (html_path, _) = self
                    .cache_book_activity(&http, session, &activity, url, allow_video, false)
                    .await?;
                return Ok(html_path);
            }
            t if activity_page_parser::is_readable_interactive_module(t) => {
                let (html_path, _) = self
                    .cache_interactive_module_activity(
                        &http,
                        session,
                        &activity,
                        url,
                        allow_video,
                        false,
                    )
                    .await?;
                return Ok(html_path);
            }
            _ => {}
        }

        let attachments = match activity.activity_type {
            ActivityType::Assign => {
                let html = fetch_html(&http, session, url).await?;
                let list = self.apply_assignment_html(activity.id, &html);
                if list.is_empty() {
                    return Err(SpofError::Validation(
                        "Nenhum anexo encontrado nesta tarefa".to_string(),
                    ));
                }
                Some(list)
            }
            ActivityType::Forum => {
                let html = fetch_html(&http, session, url).await?;
                let items = self
                    .read_forum_discussions(&http, session, activity.id, &html, false)
                    .await;
                let list = self.apply_forum_discussions(activity.id, &items);
                if list.is_empty() {
                    return Err(SpofError::Validation(
                        "Nenhum anexo encontrado neste fórum".to_string(),
                    ));
                }
                Some(list)
            }
            ActivityType::Folder => {
                let html = fetch_html(&http, session, url).await?;
                let list = self.apply_folder_html(activity.id, &html);
                if list.is_empty() {
                    return Err(SpofError::Validation(
                        "Nenhum arquivo encontrado nesta pasta".to_string(),
                    ));
                }
                Some(list)
            }
            _ => None,
        };

        if let Some(list) = attachments {
            let batch = self
                .download_attachments_list(&http, session, &activity, &list, allow_video)
                .await?;
            let cached_files = self.db.get_activity_files(activity.id)?;
            if let Some(primary) = cached_files
                .iter()
                .find(|f| has_existing_local_file(Some(f.local_file_path.as_str())))
            {
                return Ok(primary.local_file_path.clone());
            }
            return Err(batch.error.unwrap_or_else(|| {
                SpofError::Validation(
                    "Não foi possível baixar o conteúdo deste recurso".to_string(),
                )
            }));
        }

        if let Some((path, mime)) = resource::download_activity_resource(
            &http,
            session,
            activity.id,
            &activity.title,
            url,
            &self.cache_dir,
            allow_video,
        )
        .await?
        {
            let path_str = path.to_string_lossy().to_string();
            self.db
                .update_activity_local_file(activity.id, &path_str, &mime)?;
            Ok(path_str)
        } else {
            Err(SpofError::Validation(
                "Não foi possível baixar o conteúdo deste recurso".to_string(),
            ))
        }
    }

    pub async fn sync_all(&self) -> Result<SyncSummary> {
        let session = self.client.session().ok_or_else(|| {
            SpofError::Authentication("Sessão ausente para sincronização".to_string())
        })?;

        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| SpofError::Network(format!("Falha ao construir cliente HTTP: {}", e)))?;

        let candidate_endpoints = [
            format!("{}/my/courses.php", self.client.base_url()),
            format!("{}/my/", self.client.base_url()),
            format!("{}/", self.client.base_url()),
        ];

        let mut all_courses = Vec::new();
        let mut redirected_to_login = false;
        let mut successful_responses = 0;
        let mut discovered_sesskey = session.sesskey.clone();

        for endpoint in &candidate_endpoints {
            if let Ok(resp) = http
                .get(endpoint)
                .header(COOKIE, session.cookie_header())
                .send()
                .await
            {
                let final_url = resp.url().as_str().to_string();
                if final_url.contains("/login/") || final_url.contains("login.php") {
                    redirected_to_login = true;
                    continue;
                }
                successful_responses += 1;
                if let Ok(html) = resp.text().await {
                    if discovered_sesskey.is_none() {
                        discovered_sesskey = extract_sesskey(&html);
                    }
                    let mut courses = parser::parse_dashboard_courses(&html);
                    all_courses.append(&mut courses);
                }
            }
        }

        if is_session_rejected(redirected_to_login, successful_responses, all_courses.len()) {
            return Err(SpofError::Authentication(
                "Sessão do Moodle rejeitada ou expirada".to_string(),
            ));
        }

        if let Some(sesskey) = discovered_sesskey {
            let mut ajax_courses =
                fetch_ajax_courses(&http, self.client.base_url(), session, &sesskey).await;
            all_courses.append(&mut ajax_courses);
        }

        let mut seen = std::collections::HashSet::new();
        let mut courses_count = 0;
        for course in all_courses {
            if seen.insert(course.id) {
                self.db.upsert_course(&course)?;
                courses_count += 1;
            }
        }

        let courses = courses_to_crawl(self.db.get_courses()?, &self.options);
        let mut total_sections = 0;
        let mut total_acts = 0;
        let mut resources_cached = 0;

        for course in courses {
            let course_url = format!(
                "{}/course/view.php?id={}",
                self.client.base_url(),
                course.id
            );
            if let Ok(c_resp) = http
                .get(&course_url)
                .header(COOKIE, session.cookie_header())
                .send()
                .await
            {
                if let Ok(c_html) = c_resp.text().await {
                    if let Ok((secs, acts)) = self.sync_from_course_html(course.id, &c_html) {
                        total_sections += secs;
                        total_acts += acts;
                    }
                }
            }

            if let Ok(sections) = self.db.get_sections_by_course(course.id) {
                for mut section in sections {
                    if let Some(ref summary) = section.summary {
                        if let Some(inlined) = inline_html_if_needed(&http, session, summary).await
                        {
                            section.summary = Some(inlined);
                            let _ = self.db.upsert_section(&section);
                        }
                    }
                    for act in &section.activities {
                        resources_cached += self.enrich_activity(&http, session, act).await;
                    }
                }
            }
        }

        Ok(SyncSummary {
            courses_synced: courses_count,
            sections_synced: total_sections,
            activities_synced: total_acts,
            resources_cached,
        })
    }

    pub(crate) fn apply_assignment_html(
        &self,
        activity_id: i64,
        assign_html: &str,
    ) -> Vec<AttachmentLink> {
        let details = assignment_parser::parse_assignment_details(assign_html, activity_id);
        let _ = self.db.update_activity_submission_details(
            activity_id,
            details.is_submitted,
            details.due_date,
        );
        if let Some(ref intro) = details.description_html {
            let _ = self.db.update_activity_description(activity_id, intro);
        }
        details.attachments
    }

    pub(crate) fn apply_forum_discussions(
        &self,
        activity_id: i64,
        items: &[(
            forum_parser::ForumDiscussionSummary,
            Vec<forum_parser::ForumPost>,
        )],
    ) -> Vec<AttachmentLink> {
        if let Some(html) = forum_parser::format_forum_announcements_html(items) {
            let _ = self.db.update_activity_description(activity_id, &html);
        }
        forum_parser::collect_forum_attachments(items)
    }

    /// Lê os tópicos do fórum. Com `reuse_unchanged`, tópicos cuja linha na lista não mudou
    /// desde a última leitura usam os posts do cache em vez de abrir a página da discussão.
    /// Em qualquer caso o cache é regravado com o que foi lido agora.
    async fn read_forum_discussions(
        &self,
        http: &reqwest::Client,
        session: &MoodleSession,
        activity_id: i64,
        forum_html: &str,
        reuse_unchanged: bool,
    ) -> Vec<(
        forum_parser::ForumDiscussionSummary,
        Vec<forum_parser::ForumPost>,
    )> {
        let cache = if reuse_unchanged {
            ForumCache::load(&self.db, activity_id)
        } else {
            ForumCache::default()
        };
        let items = fetch_forum_items(http, session, forum_html, &cache).await;
        let _ = ForumCache::from_items(&items).save(&self.db, activity_id);
        items
    }

    pub(crate) fn apply_folder_html(
        &self,
        activity_id: i64,
        folder_html: &str,
    ) -> Vec<AttachmentLink> {
        let details = folder_parser::parse_folder_details(folder_html);
        if let Some(ref desc) = details.description_html {
            let _ = self.db.update_activity_description(activity_id, desc);
        }
        details.files
    }

    fn save_offline_html(&self, act: &Activity, html_doc: &str) -> Result<String> {
        std::fs::create_dir_all(&self.cache_dir)?;
        let path = self
            .cache_dir
            .join(resource::sanitize_filename(&act.title, act.id, "html"));
        std::fs::write(&path, html_doc.as_bytes())?;
        let path_str = path.to_string_lossy().to_string();
        self.db
            .update_activity_local_file(act.id, &path_str, "text/html")?;
        Ok(path_str)
    }

    #[cfg(test)]
    pub(crate) fn apply_page_html(
        &self,
        act: &Activity,
        page_html: &str,
    ) -> Result<(String, Vec<AttachmentLink>)> {
        let parsed = book_parser::extract_page_content(page_html, &act.title);
        let path_str = self.save_offline_html(act, &parsed.html_document)?;
        Ok((path_str, parsed.attachments))
    }

    async fn inline_stored_activity_description(
        &self,
        http: &reqwest::Client,
        session: &MoodleSession,
        activity_id: i64,
    ) {
        if let Ok(Some(act)) = self.db.get_activity(activity_id) {
            if let Some(ref desc) = act.description {
                if let Some(inlined) = inline_html_if_needed(http, session, desc).await {
                    let _ = self.db.update_activity_description(activity_id, &inlined);
                }
            }
        }
    }

    async fn cache_page_activity(
        &self,
        http: &reqwest::Client,
        session: &MoodleSession,
        act: &Activity,
        page_url: &str,
        allow_video: bool,
        ignore_attachment_errors: bool,
    ) -> Result<(String, usize)> {
        let page_html = fetch_html(http, session, page_url).await?;
        let parsed = book_parser::extract_page_content(&page_html, &act.title);
        let inlined_doc =
            inline_images::inline_pluginfile_images(http, session, &parsed.html_document).await;
        let path_str = self.save_offline_html(act, &inlined_doc)?;
        let attachments = parsed.attachments;
        let extra = if attachments.is_empty() {
            0
        } else {
            // a página já foi salva: anexo com erro não a invalida (só sessão expirada)
            match self
                .download_attachments_list(http, session, act, &attachments, allow_video)
                .await
            {
                Ok(batch) => batch.cached,
                Err(_) if ignore_attachment_errors => 0,
                Err(e) => return Err(e),
            }
        };
        Ok((path_str, 1 + extra))
    }

    async fn cache_book_activity(
        &self,
        http: &reqwest::Client,
        session: &MoodleSession,
        act: &Activity,
        book_url: &str,
        allow_video: bool,
        ignore_attachment_errors: bool,
    ) -> Result<(String, usize)> {
        let mut compiled_html = None;
        let mut attachments = Vec::new();

        if let Some(print_url) = book_parser::build_print_book_url(book_url) {
            if let Ok(print_html) = fetch_html(http, session, &print_url).await {
                if book_parser::is_valid_printable_book(&print_html) {
                    attachments = book_parser::extract_content_attachments(&print_html);
                    compiled_html = Some(book_parser::wrap_printable_book_html(
                        &act.title,
                        &print_html,
                    ));
                }
            }
        }

        let html_doc = match compiled_html {
            Some(doc) => doc,
            None => {
                let first_html = fetch_html(http, session, book_url).await?;
                let toc = book_parser::parse_book_toc(&first_html, book_url);
                let mut chapters = Vec::new();
                let mut seen_urls = HashSet::new();

                if toc.is_empty() {
                    if let Some(ch) = book_parser::extract_book_chapter(&first_html, &act.title) {
                        attachments
                            .extend(book_parser::extract_content_attachments(&ch.content_html));
                        chapters.push(ch);
                    }
                } else {
                    for (ch_title, ch_url) in toc.into_iter().take(MAX_BOOK_CHAPTERS) {
                        if !seen_urls.insert(ch_url.clone()) {
                            continue;
                        }
                        let ch_html = if same_chapter_url(&ch_url, book_url) {
                            first_html.clone()
                        } else {
                            match fetch_html(http, session, &ch_url).await {
                                Ok(h) => h,
                                Err(_) => continue,
                            }
                        };
                        if let Some(ch) = book_parser::extract_book_chapter(&ch_html, &ch_title) {
                            attachments
                                .extend(book_parser::extract_content_attachments(&ch.content_html));
                            chapters.push(ch);
                        }
                    }
                }

                if chapters.is_empty() {
                    attachments.extend(book_parser::extract_content_attachments(&first_html));
                    book_parser::wrap_printable_book_html(&act.title, &first_html)
                } else {
                    book_parser::assemble_book_html(&act.title, &chapters)
                }
            }
        };

        let html_doc = inline_images::inline_pluginfile_images(http, session, &html_doc).await;
        let path_str = self.save_offline_html(act, &html_doc)?;
        let extra = if attachments.is_empty() {
            0
        } else {
            // a página já foi salva: anexo com erro não a invalida (só sessão expirada)
            match self
                .download_attachments_list(http, session, act, &attachments, allow_video)
                .await
            {
                Ok(batch) => batch.cached,
                Err(_) if ignore_attachment_errors => 0,
                Err(e) => return Err(e),
            }
        };
        Ok((path_str, 1 + extra))
    }

    fn save_interactive_module_content(
        &self,
        act: &Activity,
        due_date: Option<chrono::DateTime<chrono::Utc>>,
        description_html: Option<&str>,
        html_doc: &str,
    ) -> Result<String> {
        if due_date.is_some() {
            let _ = self
                .db
                .update_activity_submission_details(act.id, act.is_submitted, due_date);
        }
        if let Some(desc) = description_html {
            let _ = self.db.update_activity_description(act.id, desc);
        }
        self.save_offline_html(act, html_doc)
    }

    #[cfg(test)]
    pub(crate) fn apply_interactive_module_html(
        &self,
        act: &Activity,
        html: &str,
    ) -> Result<(String, Vec<AttachmentLink>)> {
        let parsed = activity_page_parser::parse_interactive_module(html, &act.title);
        let path_str = self.save_interactive_module_content(
            act,
            parsed.due_date,
            parsed.description_html.as_deref(),
            &parsed.html_document,
        )?;
        Ok((path_str, parsed.attachments))
    }

    async fn cache_interactive_module_activity(
        &self,
        http: &reqwest::Client,
        session: &MoodleSession,
        act: &Activity,
        module_url: &str,
        allow_video: bool,
        ignore_attachment_errors: bool,
    ) -> Result<(String, usize)> {
        let html = fetch_html(http, session, module_url).await?;
        let parsed = activity_page_parser::parse_interactive_module(&html, &act.title);
        let inlined_desc = match &parsed.description_html {
            Some(desc) => Some(inline_images::inline_pluginfile_images(http, session, desc).await),
            None => None,
        };
        let inlined_doc =
            inline_images::inline_pluginfile_images(http, session, &parsed.html_document).await;
        let path_str = self.save_interactive_module_content(
            act,
            parsed.due_date,
            inlined_desc.as_deref(),
            &inlined_doc,
        )?;
        let extra = if parsed.attachments.is_empty() {
            0
        } else {
            // a página já foi salva: anexo com erro não a invalida (só sessão expirada)
            match self
                .download_attachments_list(http, session, act, &parsed.attachments, allow_video)
                .await
            {
                Ok(batch) => batch.cached,
                Err(_) if ignore_attachment_errors => 0,
                Err(e) => return Err(e),
            }
        };
        Ok((path_str, 1 + extra))
    }

    /// Baixa os anexos que ainda não estão no disco. Um anexo com erro não impede os outros:
    /// o primeiro erro volta em [`AttachmentBatch::error`]. Só sessão expirada (e falha do banco)
    /// interrompe tudo, como `Err`.
    async fn download_attachments_list(
        &self,
        http: &reqwest::Client,
        session: &MoodleSession,
        act: &Activity,
        attachments: &[AttachmentLink],
        allow_video: bool,
    ) -> Result<AttachmentBatch> {
        let existing = self.db.get_activity_files(act.id).unwrap_or_default();
        let mut cached_urls: HashSet<String> = HashSet::new();
        let mut used_stems: HashSet<String> = HashSet::new();

        for f in &existing {
            if has_existing_local_file(Some(f.local_file_path.as_str())) {
                if let Some(ref u) = f.source_url {
                    cached_urls.insert(u.clone());
                }
                if let Some(stem) = existing_file_stem(&f.local_file_path, act.id) {
                    used_stems.insert(stem);
                }
            }
        }

        let mut cached = 0usize;
        let mut first_error: Option<SpofError> = None;
        for att in order_attachments_pdf_first(attachments) {
            if cached_urls.contains(&att.url) {
                continue;
            }
            let title_hint =
                distinct_attachment_title(&att.label, &att.url, &act.title, &mut used_stems);
            match resource::download_activity_resource(
                http,
                session,
                act.id,
                &title_hint,
                &att.url,
                &self.cache_dir,
                allow_video,
            )
            .await
            {
                Ok(Some((path, mime))) => {
                    let path_str = path.to_string_lossy().to_string();
                    if !path_str.is_empty() {
                        let label = if att.label.trim().is_empty() {
                            title_hint
                        } else {
                            att.label.trim().to_string()
                        };
                        self.db.upsert_activity_file(&ActivityFile {
                            id: None,
                            activity_id: act.id,
                            label,
                            source_url: Some(att.url.clone()),
                            local_file_path: path_str,
                            content_mime: Some(mime),
                        })?;
                        cached_urls.insert(att.url.clone());
                        cached += 1;
                    }
                }
                Ok(None) => {}
                Err(e @ SpofError::Authentication(_)) => return Err(e),
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        Ok(AttachmentBatch {
            cached,
            error: first_error,
        })
    }

    async fn cache_attachments(
        &self,
        http: &reqwest::Client,
        session: &MoodleSession,
        act: &Activity,
        attachments: &[AttachmentLink],
    ) -> usize {
        self.download_attachments_list(http, session, act, attachments, false)
            .await
            .map(|batch| batch.cached)
            .unwrap_or(0)
    }

    async fn enrich_activity(
        &self,
        http: &reqwest::Client,
        session: &MoodleSession,
        act: &Activity,
    ) -> usize {
        if let Some(ref desc) = act.description {
            if let Some(inlined) = inline_html_if_needed(http, session, desc).await {
                let _ = self.db.update_activity_description(act.id, &inlined);
            }
        }

        let Some(ref act_url) = act.url else {
            return 0;
        };

        if act.activity_type == ActivityType::Assign {
            let now = chrono::Utc::now();
            let key = assign_checked_key(act.id);
            let checked_here = self.db.meta_get(&key).ok().flatten().is_some();
            if can_skip_assignment(act, now, &self.options, checked_here) {
                return 0;
            }
            if let Ok(assign_html) = fetch_html(http, session, act_url).await {
                let attachments = self.apply_assignment_html(act.id, &assign_html);
                self.inline_stored_activity_description(http, session, act.id)
                    .await;
                let downloaded = self
                    .download_attachments_list(http, session, act, &attachments, false)
                    .await;
                // só marca com os anexos baixados sem erro: se algo falhou, a próxima sync reabre
                let closed_now = self
                    .db
                    .get_activity(act.id)
                    .ok()
                    .flatten()
                    .is_some_and(|a| is_submitted_and_closed(&a, now));
                let all_ok = matches!(downloaded, Ok(ref batch) if batch.error.is_none());
                if all_ok && closed_now {
                    let _ = self.db.meta_set(&key, "1");
                }
                return downloaded.map(|batch| batch.cached).unwrap_or(0);
            }
            return 0;
        }

        if act.activity_type == ActivityType::Forum {
            if let Ok(forum_html) = fetch_html(http, session, act_url).await {
                let items = self
                    .read_forum_discussions(http, session, act.id, &forum_html, !self.options.full)
                    .await;
                let attachments = self.apply_forum_discussions(act.id, &items);
                self.inline_stored_activity_description(http, session, act.id)
                    .await;
                return self
                    .cache_attachments(http, session, act, &attachments)
                    .await;
            }
            return 0;
        }

        if act.activity_type == ActivityType::Folder {
            if let Ok(folder_html) = fetch_html(http, session, act_url).await {
                let files = self.apply_folder_html(act.id, &folder_html);
                self.inline_stored_activity_description(http, session, act.id)
                    .await;
                return self.cache_attachments(http, session, act, &files).await;
            }
            return 0;
        }

        if act.activity_type == ActivityType::Url {
            if act_url.contains("/mod/url/view.php") {
                if let Ok(Some(direct_url)) =
                    resource::resolve_external_url(http, session, act_url).await
                {
                    let _ = self.db.update_activity_url(act.id, &direct_url);
                }
            }
            return 0;
        }

        if matches!(&act.activity_type, ActivityType::Other(m) if m == "page") {
            if has_existing_html_file(&self.db, act.id) {
                return 0;
            }
            return self
                .cache_page_activity(http, session, act, act_url, false, true)
                .await
                .map(|(_, count)| count)
                .unwrap_or(0);
        }

        if matches!(&act.activity_type, ActivityType::Other(m) if m == "book") {
            if has_existing_html_file(&self.db, act.id) {
                return 0;
            }
            return self
                .cache_book_activity(http, session, act, act_url, false, true)
                .await
                .map(|(_, count)| count)
                .unwrap_or(0);
        }

        if activity_page_parser::is_readable_interactive_module(&act.activity_type) {
            if has_existing_html_file(&self.db, act.id) {
                return 0;
            }
            return self
                .cache_interactive_module_activity(http, session, act, act_url, false, true)
                .await
                .map(|(_, count)| count)
                .unwrap_or(0);
        }

        if act.activity_type != ActivityType::Resource {
            return 0;
        }

        if has_existing_local_file(act.local_file_path.as_deref()) {
            return 0;
        }

        if let Ok(Some((path, mime))) = resource::download_activity_resource(
            http,
            session,
            act.id,
            &act.title,
            act_url,
            &self.cache_dir,
            false,
        )
        .await
        {
            let path_str = path.to_string_lossy().to_string();
            let _ = self.db.update_activity_local_file(act.id, &path_str, &mime);
            if !path_str.is_empty() {
                return 1;
            }
        }
        0
    }
}

fn has_existing_local_file(path: Option<&str>) -> bool {
    path.is_some_and(|p| !p.is_empty() && Path::new(p).exists())
}

async fn inline_html_if_needed(
    http: &reqwest::Client,
    session: &MoodleSession,
    html: &str,
) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    if !lower.contains("pluginfile.php") || !lower.contains("<img") {
        return None;
    }
    let updated = inline_images::inline_pluginfile_images(http, session, html).await;
    (updated != html).then_some(updated)
}

fn has_existing_html_file(db: &Database, activity_id: i64) -> bool {
    db.get_activity_files(activity_id)
        .unwrap_or_default()
        .iter()
        .any(|f| {
            let ext = resource::extract_url_extension(&f.local_file_path);
            matches!(ext.as_deref(), Some("html" | "htm"))
                && has_existing_local_file(Some(f.local_file_path.as_str()))
        })
}

fn same_chapter_url(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let ch_a = reqwest::Url::parse(a).ok().and_then(|u| {
        u.query_pairs()
            .find(|(k, _)| k == "chapterid")
            .map(|(_, v)| v.into_owned())
    });
    let ch_b = reqwest::Url::parse(b).ok().and_then(|u| {
        u.query_pairs()
            .find(|(k, _)| k == "chapterid")
            .map(|(_, v)| v.into_owned())
    });
    ch_a.is_some() && ch_a == ch_b
}

fn is_pdf_link(url: &str) -> bool {
    url.split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase()
        .ends_with(".pdf")
}

/// Ordena anexos colocando PDFs primeiro (preservando a ordem relativa).
pub(crate) fn order_attachments_pdf_first(attachments: &[AttachmentLink]) -> Vec<&AttachmentLink> {
    let mut pdfs = Vec::new();
    let mut others = Vec::new();
    for att in attachments {
        if is_pdf_link(&att.url) {
            pdfs.push(att);
        } else {
            others.push(att);
        }
    }
    pdfs.extend(others);
    pdfs
}

fn strip_trailing_ext(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some((stem, ext)) = trimmed.rsplit_once('.') {
        if !stem.trim().is_empty()
            && !ext.is_empty()
            && ext.len() <= 6
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return stem.trim();
        }
    }
    trimmed
}

fn normalize_stem_key(stem: &str) -> String {
    let chars: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(50)
        .collect();
    chars.trim_matches('_').to_string()
}

fn existing_file_stem(path: &str, activity_id: i64) -> Option<String> {
    let file_stem = Path::new(path).file_stem()?.to_str()?;
    let prefix = format!("{activity_id}_");
    let stripped = file_stem.strip_prefix(&prefix).unwrap_or(file_stem);
    let key = normalize_stem_key(stripped);
    (!key.is_empty()).then_some(key)
}

/// Gera um nome-base único para o anexo dentro da mesma atividade (evita sobrescrita em disco).
pub(crate) fn distinct_attachment_title(
    label: &str,
    url: &str,
    fallback_title: &str,
    used_stems: &mut HashSet<String>,
) -> String {
    let url_seg = url
        .split(['?', '#'])
        .next()
        .and_then(|u| u.rsplit('/').next())
        .map(str::trim)
        .unwrap_or("");
    let candidate = [label.trim(), url_seg, fallback_title.trim(), "anexo"]
        .into_iter()
        .map(strip_trailing_ext)
        .find(|s| !normalize_stem_key(s).is_empty())
        .unwrap_or("anexo");

    let base_key = normalize_stem_key(candidate);
    if used_stems.insert(base_key.clone()) {
        return candidate.to_string();
    }

    let mut counter = 2usize;
    loop {
        let next_stem = format!("{candidate}_{counter}");
        let next_key = normalize_stem_key(&next_stem);
        if used_stems.insert(next_key) {
            return next_stem;
        }
        counter += 1;
    }
}

async fn fetch_html(http: &reqwest::Client, session: &MoodleSession, url: &str) -> Result<String> {
    let resp = http
        .get(url)
        .header(COOKIE, session.cookie_header())
        .send()
        .await
        .map_err(|e| SpofError::Network(format!("Erro ao carregar página do Moodle: {}", e)))?;
    let final_url = resp.url().as_str().to_string();
    if final_url.contains("/login/") || final_url.contains("login.php") {
        return Err(SpofError::Authentication(
            "Sessão expirada ao carregar página do Moodle".to_string(),
        ));
    }
    resource::ensure_http_success(resp.status(), "ao carregar página do Moodle")?;
    resp.text()
        .await
        .map_err(|e| SpofError::Network(format!("Erro ao ler resposta HTML: {}", e)))
}

async fn fetch_forum_items(
    http: &reqwest::Client,
    session: &MoodleSession,
    forum_html: &str,
    cache: &ForumCache,
) -> Vec<(
    forum_parser::ForumDiscussionSummary,
    Vec<forum_parser::ForumPost>,
)> {
    let discussions = forum_parser::parse_forum_discussions(forum_html);
    let mut items = Vec::with_capacity(discussions.len().min(MAX_FORUM_DISCUSSIONS));
    for disc in discussions.into_iter().take(MAX_FORUM_DISCUSSIONS) {
        if let Some(posts) = cache.reusable_posts(&disc) {
            let posts = posts.to_vec();
            items.push((disc, posts));
            continue;
        }
        let posts = match fetch_html(http, session, &disc.url).await {
            Ok(disc_html) => forum_parser::parse_forum_discussion_posts(&disc_html),
            Err(_) => Vec::new(),
        };
        items.push((disc, posts));
    }
    items
}

#[path = "sync_tests.rs"]
#[cfg(test)]
mod tests;
