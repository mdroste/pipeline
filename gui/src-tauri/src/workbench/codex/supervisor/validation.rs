//! What a request must look like before it is sent to App Server.
use super::{same_path, RequestError, StartThreadRequest, MAX_TURN_TEXT_BYTES};
use std::path::{Path, PathBuf};

pub(super) fn validate_thread_request(request: &StartThreadRequest) -> Result<(), RequestError> {
    if request.developer_instructions.is_empty()
        || request.developer_instructions.len() > MAX_TURN_TEXT_BYTES
    {
        return Err(RequestError::invalid(
            "Developer instructions must contain 1 to 2 MiB",
        ));
    }
    if let Some(text) = &request.base_instructions {
        if text.trim().is_empty() || text.len() > 256 * 1024 || text.contains('\0') {
            return Err(RequestError::invalid(
                "Replacement base prompt must contain 1 to 256 KiB and no NUL characters",
            ));
        }
    }
    validate_identifier("permissions profile", &request.permissions)?;
    validate_cwd(&request.cwd, &request.runtime_workspace_roots)
}

pub(super) fn validate_cwd(
    cwd: &str,
    runtime_workspace_roots: &[String],
) -> Result<(), RequestError> {
    let cwd = Path::new(cwd);
    if !cwd.is_absolute() || !cwd.is_dir() {
        return Err(RequestError::invalid(
            "Thread cwd must be an existing absolute directory",
        ));
    }
    validate_roots(runtime_workspace_roots)?;
    if !runtime_workspace_roots
        .iter()
        .any(|root| same_path(Path::new(root), cwd))
    {
        return Err(RequestError::invalid(
            "Thread cwd must be one of its runtime workspace roots",
        ));
    }
    Ok(())
}

pub(super) fn validate_roots(roots: &[String]) -> Result<(), RequestError> {
    if roots.is_empty() || roots.len() > 16 {
        return Err(RequestError::invalid(
            "Runtime workspace roots must contain 1 to 16 paths",
        ));
    }
    for root in roots {
        let root = PathBuf::from(root);
        if !root.is_absolute() || !root.is_dir() {
            return Err(RequestError::invalid(
                "Runtime workspace roots must be existing absolute directories",
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_identifier(label: &str, value: &str) -> Result<(), RequestError> {
    if value.is_empty()
        || value.len() > 256
        || value.chars().any(|character| character.is_control())
    {
        return Err(RequestError::invalid(format!("Invalid {label}")));
    }
    Ok(())
}
