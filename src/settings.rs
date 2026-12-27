//! Validation of raw settings.

use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use regex::Regex;
use serde_json::Value;

use crate::actions::{self, Action};
use crate::config::RawSettings;
use crate::connection;
use crate::sql;

const KNOWN_KEYS: [&str; 16] = [
    "connectionString",
    "shadowConnectionString",
    "rootConnectionString",
    "databaseOwner",
    "migrationsFolder",
    "blankMigrationContent",
    "pgSettings",
    "placeholders",
    "manageGraphileMigrateSchema",
    "beforeReset",
    "afterReset",
    "beforeAllMigrations",
    "afterAllMigrations",
    "beforeCurrent",
    "afterCurrent",
    "logger",
];

/// Which database a command works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Main,
    Shadow,
}

impl Target {
    pub fn from_shadow_flag(shadow: bool) -> Self {
        if shadow { Self::Shadow } else { Self::Main }
    }

    /// Prefix for log lines.
    pub fn label(self) -> &'static str {
        match self {
            Self::Main => "pgmigrate",
            Self::Shadow => "pgmigrate[shadow]",
        }
    }
}

#[derive(Debug)]
pub struct Database {
    pub connection_string: String,
    pub name: String,
}

#[derive(Debug)]
pub struct Settings {
    main: Database,
    shadow: Option<Database>,
    pub root_connection_string: String,
    pub database_owner: String,
    pub migrations_folder: PathBuf,
    /// Always trimmed, with a single trailing newline.
    pub blank_migration_content: String,
    pub pg_settings: Vec<(String, String)>,
    pub placeholders: BTreeMap<String, String>,
    pub manage_schema: bool,
    pub before_reset: Vec<Action>,
    pub after_reset: Vec<Action>,
    pub before_all_migrations: Vec<Action>,
    pub after_all_migrations: Vec<Action>,
    pub before_current: Vec<Action>,
    pub after_current: Vec<Action>,
}

/// Collects every problem, so that they can all be reported at once.
struct Checker<'a> {
    raw: &'a RawSettings,
    errors: Vec<String>,
}

impl Checker<'_> {
    fn check<T: Default>(&mut self, key: &str, f: impl FnOnce(Option<&Value>) -> Result<T>) -> T {
        f(self.raw.get(key)).unwrap_or_else(|error| {
            self.errors.push(format!("Setting '{key}': {error:#}"));
            T::default()
        })
    }

    fn string(&mut self, key: &str, default: impl FnOnce() -> Result<String>) -> String {
        self.check(key, |value| match value {
            None => default(),
            Some(Value::String(text)) => Ok(text.clone()),
            Some(_) => bail!("Expected a string"),
        })
    }

    fn actions(&mut self, key: &str, allow_root: bool) -> Vec<Action> {
        self.check(key, |value| actions::parse(value, allow_root))
    }

    fn database(&mut self, key: &str, connection_string: String) -> Database {
        let name = match connection::parse(&connection_string) {
            _ if connection_string.is_empty() => String::new(), // already reported
            Ok(info) => info.database.unwrap_or_else(|| {
                self.errors.push(format!(
                    "Could not determine the database name, please ensure {key} includes it."
                ));
                String::new()
            }),
            Err(error) => {
                self.errors.push(format!("Setting '{key}': {error:#}"));
                String::new()
            }
        };
        Database {
            connection_string,
            name,
        }
    }
}

fn required_env(name: &str) -> Result<String> {
    env::var(name).map_err(|_| anyhow!("Expected a string, or for {name} envvar to be set"))
}

impl Settings {
    pub fn parse(raw: &RawSettings, require_shadow: bool) -> Result<Self> {
        let mut checker = Checker {
            raw,
            errors: Vec::new(),
        };

        let connection_string = checker.string("connectionString", || required_env("DATABASE_URL"));
        let main = checker.database("connectionString", connection_string);
        let shadow = require_shadow.then(|| {
            let connection_string = checker.string("shadowConnectionString", || {
                required_env("SHADOW_DATABASE_URL")
            });
            checker.database("shadowConnectionString", connection_string)
        });
        let root_connection_string = checker.string("rootConnectionString", || {
            Ok(env::var("ROOT_DATABASE_URL")
                .ok()
                .filter(|url| !url.is_empty())
                .unwrap_or_else(|| "template1".into()))
        });
        let database_owner = checker.string("databaseOwner", || {
            Ok(connection::parse(&main.connection_string)
                .ok()
                .and_then(|info| info.user)
                .unwrap_or_else(|| main.name.clone()))
        });
        let migrations_folder = checker.string("migrationsFolder", || Ok("./migrations".into()));
        let blank_content = checker.string("blankMigrationContent", || {
            Ok("-- Enter migration here\n".into())
        });

        let settings = Settings {
            root_connection_string,
            database_owner,
            migrations_folder: migrations_folder.into(),
            blank_migration_content: format!("{}\n", sql::js_trim(&blank_content)),
            pg_settings: checker.check("pgSettings", parse_pg_settings),
            placeholders: checker.check("placeholders", parse_placeholders),
            manage_schema: checker.check("manageGraphileMigrateSchema", |value| match value {
                None => Ok(true),
                Some(Value::Bool(manage)) => Ok(*manage),
                Some(_) => bail!("Expected boolean"),
            }),
            before_reset: checker.actions("beforeReset", true),
            after_reset: checker.actions("afterReset", true),
            before_all_migrations: checker.actions("beforeAllMigrations", false),
            after_all_migrations: checker.actions("afterAllMigrations", false),
            before_current: checker.actions("beforeCurrent", false),
            after_current: checker.actions("afterCurrent", false),
            main,
            shadow,
        };
        let mut errors = checker.errors;

        if raw.contains_key("logger") {
            errors.push("Setting 'logger': custom loggers are not supported by pgmigrate".into());
        }
        let unknown: Vec<_> = raw
            .keys()
            .filter(|key| !KNOWN_KEYS.contains(&key.as_str()) && !key.starts_with("//"))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            errors.push(format!(
                "The following config settings were not understood: '{}'",
                unknown.join("', '")
            ));
        }
        let main_url = &settings.main.connection_string;
        let is_main = |url: &str| !main_url.is_empty() && url == main_url;
        if is_main(&settings.root_connection_string)
            || settings
                .shadow
                .as_ref()
                .is_some_and(|shadow| is_main(&shadow.connection_string))
        {
            errors.push(
                "connectionString cannot be the same value as rootConnectionString or \
                 shadowConnectionString."
                    .into(),
            );
        }

        if !errors.is_empty() {
            bail!(
                "Errors occurred during settings validation:\n- {}",
                errors.join("\n- ")
            );
        }
        Ok(settings)
    }

    pub fn database(&self, target: Target) -> Result<&Database> {
        match target {
            Target::Main => Ok(&self.main),
            Target::Shadow => self
                .shadow
                .as_ref()
                .context("The shadow database is not configured"),
        }
    }

    pub fn compile(&self, sql: &str, database_name: &str) -> Result<String> {
        sql::compile_placeholders(sql, &self.placeholders, database_name, &self.database_owner)
    }
}

fn parse_pg_settings(value: Option<&Value>) -> Result<Vec<(String, String)>> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Object(entries)) => entries
            .iter()
            .map(|(key, value)| match value {
                Value::String(text) => Ok((key.clone(), text.clone())),
                Value::Number(number) => Ok((key.clone(), number.to_string())),
                _ => bail!("Invalid value for key '{key}' - expected string"),
            })
            .collect(),
        Some(_) => bail!("Expected an object"),
    }
}

fn parse_placeholders(value: Option<&Value>) -> Result<BTreeMap<String, String>> {
    let entries = match value {
        None | Some(Value::Null) => return Ok(BTreeMap::new()),
        Some(Value::Object(entries)) => entries,
        Some(_) => bail!("Expected an object"),
    };
    let valid_key = Regex::new("^:[A-Z][0-9A-Z_]+$")?;
    entries
        .iter()
        .map(|(key, value)| {
            if !valid_key.is_match(key) {
                bail!("Invalid placeholder key '{key}' - expected format ':ABCD_EFG_HIJ'");
            }
            let value = match value {
                Value::String(text) if text == "!ENV" => env::var(&key[1..])
                    .ok()
                    .filter(|value| !value.is_empty())
                    .with_context(|| {
                        format!("Could not find environment variable '{}'", &key[1..])
                    })?,
                Value::String(text) => text.clone(),
                _ => bail!("Invalid value for placeholder '{key}' - expected string"),
            };
            Ok((key.clone(), value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str, shadow: bool) -> Result<Settings> {
        Settings::parse(&json5::from_str(json).unwrap(), shadow)
    }

    #[test]
    fn applies_defaults() {
        let settings = parse("{connectionString: 'postgres://me@h/app'}", false).unwrap();
        assert_eq!(settings.database_owner, "me");
        assert_eq!(settings.database(Target::Main).unwrap().name, "app");
        assert!(settings.database(Target::Shadow).is_err());
        assert!(settings.manage_schema);
        assert_eq!(
            settings.blank_migration_content,
            "-- Enter migration here\n"
        );
    }

    #[test]
    fn reports_every_error() {
        let error = parse(
            "{connectionString: 'postgres://h/a', shadowConnectionString: 'postgres://h/a',
              nope: 1, '//ok': 1, placeholders: {foo: 'x'}, afterCurrent: ['!root.sql']}",
            true,
        )
        .unwrap_err()
        .to_string();
        for expected in ["'nope'", "'foo'", "root privileges", "same value"] {
            assert!(error.contains(expected), "{expected} missing in {error}");
        }
        assert!(!error.contains("//ok"));
    }
}
