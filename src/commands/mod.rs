//! One module per CLI command.

pub mod commit;
pub mod compile;
pub mod current;
pub mod init;
pub mod migrate;
pub mod reset;
pub mod run;
pub mod status;
pub mod uncommit;
pub mod watch;

use std::fs;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result};

/// Reads the given file, or standard input. Also returns a name for errors.
fn read_input(file: Option<&Path>) -> Result<(String, String)> {
    match file {
        Some(path) => {
            let content = fs::read_to_string(path)
                .with_context(|| format!("Failed to read '{}'", path.display()))?;
            Ok((content, path.display().to_string()))
        }
        None => {
            let mut content = String::new();
            std::io::stdin().read_to_string(&mut content)?;
            Ok((content, "stdin".into()))
        }
    }
}
