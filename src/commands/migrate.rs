use anyhow::Result;

use crate::settings::{Settings, Target};
use crate::{actions, db, log, migration};

/// Runs committed migrations that this database has not seen yet.
pub fn migrate(settings: &Settings, target: Target, force_actions: bool) -> Result<()> {
    let database = settings.database(target)?;
    let label = target.label();
    let mut client = db::connect(settings, &database.connection_string)?;
    db::with_advisory_lock(&mut client, |client| {
        let last = migration::last_executed(client, settings)?;
        let pending = migration::pending(settings, last)?;
        let run_actions = force_actions || !pending.is_empty();

        if run_actions {
            actions::execute(settings, target, &settings.before_all_migrations)?;
        }
        for migration in &pending {
            migration::announce(migration, label);
            migration.run(client, settings, &database.name)?;
        }
        if run_actions {
            actions::execute(settings, target, &settings.after_all_migrations)?;
        }

        log::info(match (pending.len(), last) {
            (0, Some(_)) => format!("{label}: Already up to date"),
            (0, None) => format!("{label}: Up to date — no committed migrations to run"),
            (count, _) => format!("{label}: {count} committed migrations executed"),
        });
        Ok(())
    })
}
