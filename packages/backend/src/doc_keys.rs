//! Canonical iroh-docs key formats for share metadata and file manifests.

pub const FILE_PREFIX: &str = "file:";
pub const META_FILE_PREFIX: &str = "meta:file:";
pub const META_NAME: &str = "meta:name";
pub const META_CREATED_AT: &str = "meta:createdAt";
pub const META_ROOT_PATH: &str = "meta:rootPath";

pub fn file_key(rel_path: &str) -> String {
    format!("{FILE_PREFIX}{rel_path}")
}

pub fn meta_file_key(rel_path: &str) -> String {
    format!("{META_FILE_PREFIX}{rel_path}")
}
