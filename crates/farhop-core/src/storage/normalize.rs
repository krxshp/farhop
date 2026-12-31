//! Nickname and tag normalization.

use super::error::StorageError;

const MAX_NICKNAME_CHARS: usize = 40;
const MAX_TAG_CHARS: usize = 24;

pub(crate) fn normalize_nickname(raw: Option<&str>) -> Result<Option<String>, StorageError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().any(char::is_control) {
        return Err(StorageError::InvalidNickname(
            "control characters are not allowed".to_string(),
        ));
    }
    let normalized = trimmed.to_lowercase();
    if normalized.chars().count() > MAX_NICKNAME_CHARS {
        return Err(StorageError::InvalidNickname(format!(
            "must be at most {MAX_NICKNAME_CHARS} characters"
        )));
    }
    Ok(Some(normalized))
}

pub(crate) fn normalize_tags(raw: &[String]) -> Result<Vec<String>, StorageError> {
    let mut tags = Vec::new();
    for tag in raw {
        let normalized = normalize_tag(tag)?;
        if !tags.iter().any(|existing| existing == &normalized) {
            tags.push(normalized);
        }
    }
    tags.sort();
    Ok(tags)
}

fn normalize_tag(raw: &str) -> Result<String, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidTag("tag cannot be empty".to_string()));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(StorageError::InvalidTag(
            "control characters are not allowed".to_string(),
        ));
    }
    let normalized = trimmed.to_lowercase();
    if normalized.chars().count() > MAX_TAG_CHARS {
        return Err(StorageError::InvalidTag(format!(
            "must be at most {MAX_TAG_CHARS} characters"
        )));
    }
    Ok(normalized)
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn ensure_id(id: &str) -> String {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        trimmed.to_string()
    }
}
