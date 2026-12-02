use serde::Serialize;

/// What a failed command sends to the UI: a stable code and a readable message.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CmdError {
    pub code: String,
    pub message: String,
}

pub type CmdResult<T> = Result<T, CmdError>;

impl CmdError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        CmdError {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<workdesk_core::Error> for CmdError {
    fn from(e: workdesk_core::Error) -> Self {
        if e.code() == "storage" {
            tracing::error!("storage error: {e}");
        }
        CmdError::new(e.code(), e.to_string())
    }
}

impl From<crate::updater::UpdateError> for CmdError {
    fn from(e: crate::updater::UpdateError) -> Self {
        CmdError::new("update", e.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_errors_keep_their_code_and_message() {
        let e = workdesk_core::Error::Invalid("A task needs a title.".into());
        assert_eq!(
            CmdError::from(e),
            CmdError::new("invalid", "A task needs a title.")
        );
    }
}
