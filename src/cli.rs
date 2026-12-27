//! Command-line interface. Flags keep graphile-migrate's camelCase names.

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::{CommandFactory, Parser, Subcommand};
use clap_complete::Shell;
use serde_json::Value;

use crate::actions::DO_NOT_USE_DATABASE_URL;
use crate::commands::{
    commit, compile, current, init, migrate, reset, run, status, uncommit, watch,
};
use crate::config;
use crate::log;
use crate::settings::{Settings, Target};

#[derive(Parser)]
#[command(name = "pgmigrate", version, about)]
pub struct Cli {
    /// Optional path to gmrc file [default: .gmrc[.js|.cjs]]
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a `.gmrc` file and a `migrations` folder
    Init {
        /// Use a folder rather than a file for the current migration
        #[arg(long)]
        folder: bool,
    },
    /// Run any un-executed committed migrations, for production and development
    ///
    /// Does NOT run the current migration.
    Migrate {
        /// Apply migrations to the shadow database (for development)
        #[arg(long)]
        shadow: bool,
        /// Run beforeAllMigrations and afterAllMigrations even if there is nothing to migrate
        #[arg(long = "forceActions", alias = "force-actions")]
        force_actions: bool,
    },
    /// Run committed migrations, then the current one every time it changes
    Watch {
        /// Run the current migration once and exit, like `pgmigrate current`
        #[arg(long)]
        once: bool,
        /// Apply changes to the shadow database
        #[arg(long)]
        shadow: bool,
    },
    /// Run committed migrations, then the current one. For development
    Current {
        /// Use the shadow database
        #[arg(long)]
        shadow: bool,
        /// Run all migration actions even if nothing changed
        #[arg(long = "forceActions", alias = "force-actions")]
        force_actions: bool,
    },
    /// Move the current migration into `committed/`. Resets the shadow database
    Commit {
        /// Label for the migration, must not contain newlines
        #[arg(short, long)]
        message: Option<String>,
    },
    /// Move the latest commit back to the current migration. Development only
    ///
    /// The current migration must be blank. Only the local database forgets the
    /// migration: do not use this once other databases have executed it.
    /// Resets the shadow database.
    Uncommit,
    /// Exit with 1 if migrations are pending, 2 if current is non-empty, 3 if both
    Status {
        /// Skip checks that require a database connection
        #[arg(long = "skipDatabase", alias = "skip-database")]
        skip_database: bool,
    },
    /// Drop and re-create the database, re-running all migrations. DESTRUCTIVE
    Reset {
        /// Reset the shadow database instead
        #[arg(long)]
        shadow: bool,
        /// Confirm that this DELETES EVERYTHING
        #[arg(long)]
        erase: bool,
    },
    /// Print a SQL file with its includes and placeholders replaced
    Compile {
        /// Defaults to standard input
        file: Option<PathBuf>,
        /// Use the shadow database's placeholders
        #[arg(long)]
        shadow: bool,
    },
    /// Compile a SQL file and run it, for example to seed the database
    ///
    /// When called from an action, uses the database that the action is for
    /// (GM_DBURL), unless --shadow or --rootDatabase is given.
    Run {
        /// Defaults to standard input
        file: Option<PathBuf>,
        /// Use the shadow database
        #[arg(long)]
        shadow: bool,
        /// Use the root role, on the application database
        #[arg(long)]
        root: bool,
        /// Use the root role, on the root database
        #[arg(long = "rootDatabase", alias = "root-database")]
        root_database: bool,
    },
    /// Generate a shell completion script
    Completion { shell: Shell },
}

impl Cli {
    pub fn run(self) -> Result<ExitCode> {
        let settings = |require_shadow: bool| {
            Settings::parse(&config::load(self.config.as_deref())?, require_shadow)
        };
        match self.command {
            Command::Init { folder } => init::init(self.config.as_deref(), folder)?,
            Command::Migrate {
                shadow,
                force_actions,
            } => migrate::migrate(
                &settings(shadow)?,
                Target::from_shadow_flag(shadow),
                force_actions,
            )?,
            Command::Watch { once, shadow } => {
                let target = Target::from_shadow_flag(shadow);
                if once {
                    current::current(&settings(shadow)?, target, false)?;
                } else {
                    watch::watch(&settings(shadow)?, target)?;
                }
            }
            Command::Current {
                shadow,
                force_actions,
            } => current::current(
                &settings(shadow)?,
                Target::from_shadow_flag(shadow),
                force_actions,
            )?,
            Command::Commit { message } => {
                if message.as_deref() == Some("") {
                    bail!("Missing or empty commit message after --message flag");
                }
                commit::commit(&settings(true)?, message.as_deref())?;
            }
            Command::Uncommit => uncommit::uncommit(&settings(true)?)?,
            Command::Status { skip_database } => {
                return Ok(status::status(&settings(false)?, skip_database)?.into());
            }
            Command::Reset { shadow, erase } => {
                if !erase {
                    log::error(
                        "DANGER! Reset is highly destructive. If you're sure you want to do this, \
                         please add --erase to your command.",
                    );
                    return Ok(ExitCode::from(2));
                }
                reset::reset(&settings(shadow)?, Target::from_shadow_flag(shadow))?;
            }
            Command::Compile { file, shadow } => compile::compile(
                &settings(shadow)?,
                Target::from_shadow_flag(shadow),
                file.as_deref(),
            )?,
            Command::Run {
                file,
                shadow,
                root,
                root_database,
            } => {
                let mut raw = config::load(self.config.as_deref())?;
                let in_action =
                    env::var("DATABASE_URL").is_ok_and(|url| url == DO_NOT_USE_DATABASE_URL);
                if in_action
                    && !shadow
                    && !root_database
                    && let Ok(url) = env::var("GM_DBURL")
                {
                    raw.insert("connectionString".into(), Value::from(url));
                }
                let role = if root_database {
                    run::Role::RootDatabase
                } else if root {
                    run::Role::Root
                } else {
                    run::Role::Normal
                };
                run::run(
                    &Settings::parse(&raw, shadow)?,
                    Target::from_shadow_flag(shadow),
                    role,
                    file.as_deref(),
                )?;
            }
            Command::Completion { shell } => {
                clap_complete::generate(
                    shell,
                    &mut Self::command(),
                    "pgmigrate",
                    &mut std::io::stdout(),
                );
            }
        }
        Ok(ExitCode::SUCCESS)
    }
}
