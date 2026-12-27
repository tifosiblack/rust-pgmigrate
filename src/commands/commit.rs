use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

use super::migrate::migrate;
use super::reset::reset;
use crate::current::Location;
use crate::log;
use crate::migration::{self, Headers};
use crate::settings::{Settings, Target};
use crate::sql::{calculate_hash, is_blank, slugify};

const MAX_MESSAGE_LENGTH: usize = 512;

/// Turns the current migration into a committed one, after testing it on a
/// freshly reset shadow database.
pub fn commit(settings: &Settings, message: Option<&str>) -> Result<()> {
    let location = Location::find(settings)?;
    let (headers, body) = migration::parse_text(location.path(), &location.read(settings)?, false)?;
    let message = message.or(headers.get("Message")).map(String::from);
    if let Some(message) = &message {
        check_message(message)?;
    }
    if is_blank(&body) {
        bail!("Current migration is blank.");
    }

    let committed = migration::all(settings)?;
    let last = committed.last();
    let number = last.map_or(1, |last| last.number + 1);
    let slug = message.as_deref().map(slugify).unwrap_or_default();
    let filename = if slug.is_empty() {
        format!("{number:06}.sql")
    } else {
        format!("{number:06}-{slug}.sql")
    };

    let previous = last.map(|last| last.hash.as_str());
    let mut new_headers = vec![
        ("Previous".into(), Some(previous.unwrap_or("-").into())),
        ("Hash".into(), Some(calculate_hash(&body, previous))),
    ];
    if message.is_some() {
        new_headers.push(("Message".into(), message));
    }
    new_headers.extend(headers.without(&["Previous", "Hash", "Message"]).0);
    let contents = migration::serialize(&body, &Headers(new_headers));

    reset(settings, Target::Shadow)?;

    let path = migration::committed_folder(settings).join(&filename);
    fs::write(&path, contents).with_context(|| format!("Failed to write '{}'", path.display()))?;
    make_read_only(&path)?;
    log::info(format!("pgmigrate: New migration '{filename}' created"));

    let result = migrate(settings, Target::Shadow, false)
        .and_then(|()| migrate(settings, Target::Main, false));
    if let Err(error) = result {
        // The current migration has not been touched yet, so removing the new
        // file is enough to get back to where we were.
        let error = log::log_error(error);
        log::error("ABORTING...");
        fs::remove_file(&path).with_context(|| format!("Failed to remove '{}'", path.display()))?;
        log::error("ABORTED AND ROLLED BACK");
        return Err(error);
    }
    location.write(&settings.blank_migration_content)
}

fn check_message(message: &str) -> Result<()> {
    if message.chars().any(|c| c <= '\u{1a}') {
        bail!("Invalid commit message: contains disallowed characters");
    }
    if message.encode_utf16().count() > MAX_MESSAGE_LENGTH {
        bail!("Invalid commit message: message is too long (max: {MAX_MESSAGE_LENGTH} chars)");
    }
    Ok(())
}

/// Committed migrations must not be edited. Skipped on other platforms, where
/// a read-only file could not be deleted by `uncommit`.
#[cfg(unix)]
fn make_read_only(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    Ok(fs::set_permissions(
        path,
        fs::Permissions::from_mode(0o440),
    )?)
}

#[cfg(not(unix))]
fn make_read_only(_path: &Path) -> Result<()> {
    Ok(())
}
