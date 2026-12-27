use std::path::Path;

use anyhow::Result;

use super::read_input;
use crate::includes;
use crate::settings::{Settings, Target};

/// Prints a SQL file with its includes and placeholders replaced.
pub fn compile(settings: &Settings, target: Target, file: Option<&Path>) -> Result<()> {
    let (content, _) = read_input(file)?;
    let content = includes::expand(&content, &includes::fixtures_folder(settings))?;
    println!(
        "{}",
        settings.compile(&content, &settings.database(target)?.name)?
    );
    Ok(())
}
