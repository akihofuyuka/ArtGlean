#[cfg(mobile)]
pub mod android_store;
pub mod manager;
pub mod paths;

pub use manager::{
    DownloadManager, DownloadRequestItem, DownloadTaskSnapshot, DownloadTaskState,
    DOWNLOAD_PROGRESS_EVENT,
};
pub use paths::{
    build_artwork_filename, build_windows_archive_path, infer_image_extension, sanitize_folder_name,
};
