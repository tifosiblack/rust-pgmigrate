use std::fs;

use anyhow::{Context, Result, bail};

use super::migrate::migrate;
use super::reset::reset;
use crate::current::Location;
use crate::settings::{Settings, Target};
use crate::sql::is_blank;
use crate::{db, includes, log, migration};

/// Moves the last committed migration back to the current migration.
pub fn uncommit(settings: &Settings) -> Result<()> {
    let last = migration::all(settings)?
        .pop()
        .context("There's no committed migration to uncommit")?;
    let location = Location::find(settings)?;
    if !is_blank(&location.read(settings)?) {
        bail!("Cannot uncommit - current migration is not blank.");
    }

    let contents = fs::read_to_string(&last.path)?;
    let (headers, body) = migration::parse_text(&last.path, &contents, true)?;
    let headers = headers.without(&["Hash", "Previous", "AllowInvalidHash"]);
    location.write(&migration::serialize(&includes::collapse(&body), &headers))?;

    fs::remove_file(&last.path)
        .with_context(|| format!("Failed to remove '{}'", last.path.display()))?;
    let main = settings.database(Target::Main)?;
    db::connect(settings, &main.connection_string)?.execute(
        "delete from graphile_migrate.migrations where hash = $1",
        &[&last.hash],
    )?;
    log::info(format!(
        "pgmigrate: migration '{}' undone",
        last.path.display()
    ));

    reset(settings, Target::Shadow)?;
    migrate(settings, Target::Shadow, true)
}
