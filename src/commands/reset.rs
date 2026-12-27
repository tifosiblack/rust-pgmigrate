use anyhow::{Context, Result};

use super::migrate::migrate;
use crate::db::{self, escape_identifier};
use crate::settings::{Settings, Target};
use crate::{actions, log};

/// Drops and recreates the database, then runs every committed migration.
pub fn reset(settings: &Settings, target: Target) -> Result<()> {
    let name = &settings.database(target)?.name;
    let owner = &settings.database_owner;
    let label = target.label();
    let database = escape_identifier(name);

    actions::execute(settings, target, &settings.before_reset)?;
    {
        let mut client = db::connect(settings, &settings.root_connection_string)?;
        client
            .batch_execute(&format!("DROP DATABASE IF EXISTS {database}"))
            .with_context(|| format!("Failed to drop database '{name}'"))?;
        log::info(format!("{label}: dropped database '{name}'"));
        client
            .batch_execute(&format!(
                "CREATE DATABASE {database} OWNER {}",
                escape_identifier(owner)
            ))
            .with_context(|| format!("Failed to create database '{name}' with owner '{owner}'"))?;
        client.batch_execute(&format!("REVOKE ALL ON DATABASE {database} FROM PUBLIC"))?;
        log::info(format!("{label}: recreated database '{name}'"));
    }
    actions::execute(settings, target, &settings.after_reset)?;
    migrate(settings, target, false)
}
