use std::fmt;

/// Stable error codes shared across core, CLI, and future protocol layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ErrorCode {
    Unauthorized,
    InvalidControlToken,
    RequestConflict,
    InsufficientAvailable,
    InsufficientReserved,
    Overflow,
    InvalidInput,
    UnknownEntity,
    UnknownResource,
    DuplicateId,
    WorldMismatch,
    TaskCancelled,
    PathEscape,
}

impl ErrorCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorCode::Unauthorized => "unauthorized",
            ErrorCode::InvalidControlToken => "invalid_control_token",
            ErrorCode::RequestConflict => "request_conflict",
            ErrorCode::InsufficientAvailable => "insufficient_available",
            ErrorCode::InsufficientReserved => "insufficient_reserved",
            ErrorCode::Overflow => "overflow",
            ErrorCode::InvalidInput => "invalid_input",
            ErrorCode::UnknownEntity => "unknown_entity",
            ErrorCode::UnknownResource => "unknown_resource",
            ErrorCode::DuplicateId => "duplicate_id",
            ErrorCode::WorldMismatch => "world_mismatch",
            ErrorCode::TaskCancelled => "task_cancelled",
            ErrorCode::PathEscape => "path_escape",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Core error with machine-readable code and diagnostic message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreError {
    pub code: ErrorCode,
    pub message: String,
}

impl CoreError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for CoreError {}
