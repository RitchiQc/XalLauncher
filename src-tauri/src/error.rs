use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

#[derive(Debug)]
pub struct AppError {
    pub code: Option<&'static str>,
    pub message: String,
}

impl AppError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: message.into(),
        }
    }

    /// Erreur traduisible : le frontend traduit `errors.<code>` et retombe sur `message`.
    pub fn coded(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code: Some(code),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AppError {}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_struct("AppError", 2)?;
        state.serialize_field("code", &self.code)?;
        state.serialize_field("message", &self.message)?;
        state.end()
    }
}

impl From<std::io::Error> for AppError {
    fn from(value: std::io::Error) -> Self {
        Self::new(value.to_string())
    }
}
impl From<reqwest::Error> for AppError {
    fn from(value: reqwest::Error) -> Self {
        Self::new(value.to_string())
    }
}
impl From<serde_json::Error> for AppError {
    fn from(value: serde_json::Error) -> Self {
        Self::new(value.to_string())
    }
}
impl From<zip::result::ZipError> for AppError {
    fn from(value: zip::result::ZipError) -> Self {
        Self::new(value.to_string())
    }
}
impl From<keyring::Error> for AppError {
    fn from(value: keyring::Error) -> Self {
        Self::new(value.to_string())
    }
}
impl From<regex::Error> for AppError {
    fn from(value: regex::Error) -> Self {
        Self::new(value.to_string())
    }
}
impl From<std::num::ParseIntError> for AppError {
    fn from(value: std::num::ParseIntError) -> Self {
        Self::new(value.to_string())
    }
}
impl From<std::string::FromUtf8Error> for AppError {
    fn from(value: std::string::FromUtf8Error) -> Self {
        Self::new(value.to_string())
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

pub trait ResultExt<T> {
    fn context(self, message: impl Into<String>) -> Result<T>;
}

impl<T, E: std::fmt::Display> ResultExt<T> for std::result::Result<T, E> {
    fn context(self, message: impl Into<String>) -> Result<T> {
        self.map_err(|error| AppError::new(format!("{} : {error}", message.into())))
    }
}

#[cfg(test)]
mod tests {
    use super::AppError;

    #[test]
    fn serializes_codes_and_messages() {
        let value =
            serde_json::to_value(AppError::coded("instanceNotFound", "Instance introuvable"))
                .unwrap();
        assert_eq!(value["code"], "instanceNotFound");
        assert_eq!(value["message"], "Instance introuvable");
    }

    #[test]
    fn keeps_plain_errors_readable() {
        let error = AppError::new("Oups");
        assert_eq!(error.to_string(), "Oups");
        let value = serde_json::to_value(&error).unwrap();
        assert!(value["code"].is_null());
        assert_eq!(value["message"], "Oups");
    }
}
