use anyhow::Result;

use crate::current::Location;
use crate::settings::{Settings, Target};
use crate::sql::is_blank;
use crate::{db, migration};

/// Returns the exit code: 1 for pending migrations, plus 2 for a non-empty
/// current migration.
pub fn status(settings: &Settings, skip_database: bool) -> Result<u8> {
    let has_current = !is_blank(&Location::find(settings)?.read(settings)?);
    let pending = if skip_database {
        Vec::new()
    } else {
        let main = settings.database(Target::Main)?;
        let mut client = db::connect(settings, &main.connection_string)?;
        let last = migration::last_executed(&mut client, settings)?;
        migration::pending(settings, last)?
    };

    let mut code = 0;
    if !pending.is_empty() {
        println!(
            "There are {} committed migrations pending:\n",
            pending.len()
        );
        for migration in &pending {
            println!("  {}", migration.real_filename);
        }
        code += 1;
    }
    if has_current {
        if code > 0 {
            println!();
        }
        println!("The current migration is not empty and has not been committed.");
        code += 2;
    }
    if code == 0 {
        println!("Up to date.");
    }
    Ok(code)
}
