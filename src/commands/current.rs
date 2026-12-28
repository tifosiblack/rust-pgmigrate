use std::time::Instant;

use anyhow::Result;
use chrono::{SecondsFormat, Utc};

use super::migrate::migrate;
use crate::current::Location;
use crate::settings::{Settings, Target};
use crate::sql::normalize;
use crate::{actions, db, log, migration};

/// Brings the database up to date, then runs the current migration.
pub fn current(settings: &Settings, target: Target, force_actions: bool) -> Result<()> {
    prepare(settings, target, force_actions)?;
    run_current(settings, target, force_actions)
}

/// Runs committed migrations and makes sure that there is a current one.
pub fn prepare(settings: &Settings, target: Target, force_actions: bool) -> Result<()> {
    migrate(settings, target, force_actions)?;
    let location = Location::find(settings)?;
    if !location.exists() {
        location.write(&settings.blank_migration_content)?;
    }
    Ok(())
}

fn timestamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Runs the current migration unless it is equivalent to what ran last.
pub fn run_current(settings: &Settings, target: Target, force_actions: bool) -> Result<()> {
    let database = settings.database(target)?;
    let body = Location::find(settings)?.read(settings)?;
    log::info(format!("[{}]: Running current.sql", timestamp()));
    let start = Instant::now();

    let compiled = settings.compile(&body, &database.name)?;
    let normalized = normalize(&compiled);
    let mut client = db::connect(settings, &database.connection_string)?;
    // The table lock below is shared with graphile-migrate, but it is released
    // for a moment by a commit. This one, held until disconnecting, prevents
    // another pgmigrate from running the same change in that moment.
    client.execute("select pg_advisory_lock($1)", &[&db::CURRENT_LOCK])?;
    // Held throughout, so that no other process runs a current migration.
    const LOCK: &str = "lock graphile_migrate.current in EXCLUSIVE mode";
    let changed = db::with_transaction(&mut client, |client| {
        client.batch_execute(LOCK)?;
        let previous: Option<String> = client
            .query_opt(
                "select content from graphile_migrate.current where filename = 'current.sql'",
                &[],
            )?
            .map(|row| row.get(0));
        let changed = previous.as_deref().map(normalize) != Some(normalized.clone());

        if changed || force_actions {
            actions::execute(settings, target, &settings.before_current)?;
        }
        if changed {
            // Forget the previous run right away: if this one fails, saving the
            // old contents again must not be skipped as "unchanged".
            client.batch_execute(&format!(
                "delete from graphile_migrate.current where filename = 'current.sql';
                 commit; begin; {LOCK}"
            ))?;
            if !normalized.is_empty() {
                // A separate connection, so the migration controls its own transaction.
                let mut runner = db::connect(settings, &database.connection_string)?;
                migration::run_body(
                    &mut runner,
                    settings,
                    &database.name,
                    &body,
                    "current.sql",
                    |_| Ok(()),
                )?;
            }
        } else {
            log::info(format!(
                "[{}]: current.sql unchanged, skipping migration",
                timestamp()
            ));
        }
        client.execute(
            "insert into graphile_migrate.current(content) values ($1)
             on conflict (filename) do update
             set content = excluded.content, date = excluded.date",
            &[&compiled],
        )?;
        Ok(changed)
    })?;
    drop(client); // releases the lock, as actions may run pgmigrate

    let without_after = start.elapsed().as_millis();
    if changed || force_actions {
        actions::execute(settings, target, &settings.after_current)?;
    }
    let total = start.elapsed().as_millis();
    let detail = if total - without_after >= 5 {
        format!("; excluding actions: {without_after}ms")
    } else {
        String::new()
    };
    log::info(format!("[{}]: Finished ({total}ms{detail})", timestamp()));
    Ok(())
}
