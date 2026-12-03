use serde::Serialize;

/**
 * Represents a failure that occurred during a delete operation.
 */
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteFailure {
    pub name: String,
    pub message: String,
}

/**
 * Represents the result of a delete operation.
 */
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteResult {
    pub completed: Vec<String>,
    pub failures: Vec<DeleteFailure>,
    pub cancelled: bool,
    pub removed: usize,
    pub total: usize,
}
