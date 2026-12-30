//! Unified application error: a message that is already user-facing (translated where it is
//! produced). The HTTP layer turns it into an `ApiError`; background tasks log it.

use std::fmt;

#[derive(Debug, Clone)]
pub struct AppError(pub String);

impl AppError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AppError {}

impl From<String> for AppError {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for AppError {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<AppError> for String {
    fn from(e: AppError) -> Self {
        e.0
    }
}

/// `Result<T, AppError>` — the error type used by the database, the library build and the tools.
pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_and_displays() {
        let e: AppError = "boom".into();
        assert_eq!(e.to_string(), "boom");
        let s: String = e.clone().into();
        assert_eq!(s, "boom");
        let io = AppError::from(std::io::Error::new(std::io::ErrorKind::Other, "disk"));
        assert_eq!(io.to_string(), "disk");
        fn f() -> AppResult<u32> {
            let x: Result<u32, String> = Err("bad".into());
            Ok(x?) 
        }
        assert_eq!(f().unwrap_err().to_string(), "bad");
    }
}
