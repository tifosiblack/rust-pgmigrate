//! Console output, and tracking of errors that were already shown.

use std::fmt;
use std::io::IsTerminal;

pub fn info(message: impl fmt::Display) {
    println!("{message}");
}

pub fn warn(message: impl fmt::Display) {
    eprintln!("{message}");
}

pub fn error(message: impl fmt::Display) {
    if std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none() {
        eprintln!("\x1b[31m{message}\x1b[0m");
    } else {
        eprintln!("{message}");
    }
}

/// Wraps an error that the user has already seen, so `main` stays quiet.
#[derive(Debug)]
struct Logged(anyhow::Error);

impl fmt::Display for Logged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for Logged {}

/// Prints `error` (once) and marks it as shown.
pub fn log_error(err: anyhow::Error) -> anyhow::Error {
    if already_logged(&err) {
        return err;
    }
    error(format!("{err:?}"));
    Logged(err).into()
}

pub fn already_logged(error: &anyhow::Error) -> bool {
    error.is::<Logged>()
}
