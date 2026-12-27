use std::env;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::config;
use crate::current::Location;
use crate::migration;
use crate::settings::Settings;

const HEADER: &str = "\
/*
 * pgmigrate configuration, compatible with graphile-migrate.
 *
 * Please don't put secrets (passwords, etc) in this file if you commit it: use
 * environment variables instead.
 *
 * This file is in JSON5 format, in VSCode you can use \"JSON with comments\" as
 * the file format.
 */
";
const TEMPLATE: &str = include_str!("gmrc_template.txt");

/// Creates the configuration file and the migrations folder.
pub fn init(config: Option<&Path>, folder: bool) -> Result<()> {
    let existing = match config {
        Some(path) => path.exists().then(|| path.to_path_buf()),
        None => config::find_default(),
    };
    if let Some(path) = existing {
        bail!("Configuration already exists at '{}'", path.display());
    }

    let path = config.unwrap_or(Path::new(config::DEFAULT_PATH));
    let settings = TEMPLATE.replace("@VERSION@", env!("CARGO_PKG_VERSION"));
    let contents = if config::is_javascript(path) {
        format!("{HEADER}module.exports = {};\n", settings.trim_end())
    } else {
        format!("{HEADER}{settings}")
    };
    fs::write(path, contents).with_context(|| format!("Failed to write '{}'", path.display()))?;
    println!(
        "Template configuration written to '{}'; please read and edit it to suit your needs.",
        path.display()
    );

    // The template has no required settings, and no connection is made here.
    let mut raw = json5::from_str::<config::RawSettings>(TEMPLATE)?;
    raw.entry("connectionString")
        .or_insert_with(|| Value::from("NOT_NEEDED"));
    let settings = Settings::parse(&raw, false)?;

    fs::create_dir_all(migration::committed_folder(&settings))?;
    if folder && !settings.migrations_folder.join("current.sql").exists() {
        fs::create_dir_all(settings.migrations_folder.join("current"))?;
    }
    let current = Location::find(&settings)?;
    if current.read_raw()?.is_empty() {
        current.write(&settings.blank_migration_content)?;
    }
    println!(
        "The current migration is at '{}'.\n{} running `pgmigrate watch` and editing it.",
        current.path().display(),
        if env::var_os("DATABASE_URL").is_some() {
            "Try"
        } else {
            "After configuring connectionString/DATABASE_URL, try"
        }
    );
    Ok(())
}
