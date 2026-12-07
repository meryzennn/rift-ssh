use thiserror::Error;

pub type Result<T> = std::result::Result<T, RiftError>;

#[derive(Debug, Error)]
pub enum RiftError {
    #[error("crypto error: {0}")]
    Crypto(String),

    #[error("vault error: {0}")]
    Vault(String),

    #[error("terminal error: {0}")]
    Term(String),

    #[error("pty error: {0}")]
    Pty(String),

    #[error("theme error: {0}")]
    Theme(String),

    #[error("runtime error: {0}")]
    Runtime(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_domain_errors_and_converts_io() {
        let err = RiftError::Theme("invalid hex".into());
        assert_eq!(err.to_string(), "theme error: invalid hex");

        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "missing");
        let wrapped: RiftError = io_err.into();
        assert!(matches!(wrapped, RiftError::Io(_)));
        assert!(wrapped.to_string().contains("missing"));
    }
}
