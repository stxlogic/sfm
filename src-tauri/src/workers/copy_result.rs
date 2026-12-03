use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/**
 * Represents a failure that occurred during the copy operation.
 */
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyFailure {
    pub source: String,
    pub message: String,
}

/**
 * Represents a conflict that occurred during the copy operation.
 */
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyConflict {
    pub source: String,
    pub destination: String,
    pub expected: String,
}

/**
 * Represents the result of a copy operation.
 */
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyResult {
    pub completed: Vec<String>,
    pub moved_sources: Vec<String>,
    pub review_sources: Vec<String>,
    pub conflicts: Vec<CopyConflict>,
    pub failures: Vec<CopyFailure>,
    pub cancelled: bool,
    pub recovery: Vec<String>,
    #[serde(skip)]
    pub changed_destinations: Vec<PathBuf>,
}
