use std::fmt;

#[derive(Debug)]
pub enum VernisError {
    Io(std::io::Error),
    Codec(String),
    Parse(String),
    Font(String),
    Layout(String),
    Render(String),
    Gpu(String),
    Eval(String),
    Cli(String),
}

impl fmt::Display for VernisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VernisError::Io(e) => write!(f, "I/O error: {e}"),
            VernisError::Codec(s) => write!(f, "Codec error: {s}"),
            VernisError::Parse(s) => write!(f, "Parse error: {s}"),
            VernisError::Font(s) => write!(f, "Font error: {s}"),
            VernisError::Layout(s) => write!(f, "Layout error: {s}"),
            VernisError::Render(s) => write!(f, "Render error: {s}"),
            VernisError::Gpu(s) => write!(f, "GPU error: {s}"),
            VernisError::Eval(s) => write!(f, "Eval error: {s}"),
            VernisError::Cli(s) => write!(f, "CLI error: {s}"),
        }
    }
}

impl std::error::Error for VernisError {}

impl From<std::io::Error> for VernisError {
    fn from(e: std::io::Error) -> Self {
        VernisError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, VernisError>;
