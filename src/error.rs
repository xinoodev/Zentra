use thiserror::Error;

#[derive(Debug, Error)]
pub enum ZentraError {
    #[error("invalid layout: {0}")]
    InvalidLayout(String),

    #[error("Windows API error: {0}")]
    Windows(String),

    #[error("configuration error: {0}")]
    Config(String),
}

pub type ZentraResult<T> = Result<T, ZentraError>;
