pub mod api;
pub mod auth;
pub mod crawler;
pub mod crypto;
pub mod error;
pub mod models;
pub mod outbox;
pub mod patch_notes;
pub mod paths;
pub mod storage;
pub mod sync;
pub mod update;

#[cfg(test)]
pub(crate) mod test_support;

pub use auth::{MoodleClient, MoodleSession};
pub use crawler::{AssignmentDetails, CourseCrawler, SyncOptions, SyncSummary};
pub use crypto::*;
pub use error::{Result, SpofError};
pub use models::*;
pub use outbox::{OutboxEngine, SubmissionProof, TsaClient};
pub use storage::{
    is_material_activity, is_pdf_activity, BackupData, BundledFile, CourseExportSelection,
    Database, ImportSummary,
};
pub use update::{check_for_updates, UpdateCheckResult};
