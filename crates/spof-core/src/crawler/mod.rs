pub mod activity_page_parser;
pub mod ajax;
pub mod assignment_parser;
pub mod book_parser;
pub mod folder_parser;
pub mod forum_cache;
pub mod forum_parser;
pub mod inline_images;
pub mod parser;
pub mod resource;
pub mod sync;

pub use assignment_parser::{parse_assignment_details, AssignmentDetails, AttachmentLink};
pub use sync::{default_cache_dir, CourseCrawler, SyncOptions, SyncSummary};
