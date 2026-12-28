//! Hooks: SQL files or shell commands run around migrations.

use std::env;
use std::fs;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::connection;
use crate::db;
use crate::log;
use crate::settings::{Settings, Target};

/// Set as `DATABASE_URL` for commands, so they can't use the wrong database.
pub const DO_NOT_USE_DATABASE_URL: &str = "postgres://PLEASE:USE@GM_DBURL/INSTEAD";

#[derive(Debug, PartialEq)]
pub enum ActionKind {
    Sql { file: String },
    Command { command: String },
}

#[derive(Debug, PartialEq)]
pub struct Action {
    pub kind: ActionKind,
    /// Restricts the action to the shadow (`true`) or main (`false`) database.
    pub shadow: Option<bool>,
    /// Connect with the root role, still to the database being migrated.
    pub root: bool,
}

pub fn parse(value: Option<&Value>, allow_root: bool) -> Result<Vec<Action>> {
    let specs = match value {
        None | Some(Value::Null | Value::Bool(false)) => return Ok(Vec::new()),
        Some(Value::String(file)) if file.is_empty() => return Ok(Vec::new()),
        Some(Value::Array(specs)) => specs.as_slice(),
        Some(spec) => std::slice::from_ref(spec),
    };
    specs
        .iter()
        .map(|spec| {
            let action = parse_one(spec)?;
            if action.root && !allow_root && matches!(action.kind, ActionKind::Sql { .. }) {
                bail!("This hook isn't permitted to require root privileges.");
            }
            Ok(action)
        })
        .collect()
}

fn parse_one(spec: &Value) -> Result<Action> {
    let fields = match spec {
        Value::String(text) => {
            let (file, root) = match text.strip_prefix('!') {
                Some(file) => (file, true),
                None => (text.as_str(), false),
            };
            return Ok(Action {
                kind: ActionKind::Sql { file: file.into() },
                shadow: None,
                root,
            });
        }
        Value::Object(fields) => fields,
        _ => bail!("Expected an array of strings or action specs"),
    };

    let string = |key: &str| {
        fields
            .get(key)
            .and_then(Value::as_str)
            .map(String::from)
            .with_context(|| format!("Action requires '{key}' to be set to a string"))
    };
    let boolean = |key: &str| match fields.get(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => bail!("Action property '{key}' must be a boolean (or not set)"),
    };
    // Like graphile-migrate, accept commands written for its versions up to 0.0.3.
    let is_untagged_command = !fields.contains_key("_") && fields.contains_key("command");
    let tag = if is_untagged_command {
        "command".into()
    } else {
        string("_")?
    };
    let kind = match tag.as_str() {
        "sql" => ActionKind::Sql {
            file: string("file")?,
        },
        "command" => ActionKind::Command {
            command: string("command")?,
        },
        other => bail!("Action spec of type '{other}' not supported"),
    };
    Ok(Action {
        kind,
        shadow: boolean("shadow")?,
        root: boolean("root")?.unwrap_or(false),
    })
}

pub fn execute(settings: &Settings, target: Target, actions: &[Action]) -> Result<()> {
    let database = settings.database(target)?;
    let is_shadow = target == Target::Shadow;
    for action in actions {
        if action.shadow.is_some_and(|shadow| shadow != is_shadow) {
            continue;
        }
        let url = if action.root {
            connection::with_database(&settings.root_connection_string, &database.name)
        } else {
            database.connection_string.clone()
        };
        match &action.kind {
            ActionKind::Sql { file } => {
                let path = settings.migrations_folder.join(file);
                let body = fs::read_to_string(&path)
                    .with_context(|| format!("Failed to read '{}'", path.display()))?;
                let sql = settings.compile(&body, &database.name)?;
                db::run_sql(&mut db::connect(settings, &url)?, &sql, file)?;
            }
            ActionKind::Command { command } => {
                let mut vars = vec![("GM_DBNAME", database.name.clone()), ("GM_DBURL", url)];
                if !action.root
                    && let Some(user) = connection::parse(&database.connection_string)?.user
                {
                    vars.push(("GM_DBUSER", user));
                }
                if is_shadow {
                    vars.push(("GM_SHADOW", "1".into()));
                }
                run_command(command, vars)?;
            }
        }
    }
    Ok(())
}

fn run_command(command: &str, vars: Vec<(&str, String)>) -> Result<()> {
    for (name, value) in &vars {
        if env::var_os(name).is_some_and(|existing| existing != value.as_str()) {
            bail!(
                "Refusing to overwrite the environment variable '{name}': \
                 please unset it, pgmigrate sets it for the commands it runs."
            );
        }
    }
    let status = shell(command)
        .env("DATABASE_URL", DO_NOT_USE_DATABASE_URL)
        .envs(vars)
        .stdin(Stdio::null())
        .status()
        .with_context(|| format!("Failed to run '{command}'"))?;
    if !status.success() {
        log::warn(format!("Command failed ({status})"));
        bail!("Command failed: {command}");
    }
    Ok(())
}

#[cfg(not(windows))]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", command]);
    shell
}

/// `cmd` does not understand the usual escaping of quotes, so the command is
/// passed as is. With `/s`, only the outer quotes are removed.
#[cfg(windows)]
fn shell(command: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut shell = Command::new("cmd");
    shell.raw_arg(format!("/d /s /c \"{command}\""));
    shell
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_shorthand_and_objects() {
        let actions = parse(
            Some(&json!(["a.sql", "!b.sql", {"_": "command", "command": "ls", "shadow": true}])),
            true,
        )
        .unwrap();
        assert_eq!(
            actions[0].kind,
            ActionKind::Sql {
                file: "a.sql".into()
            }
        );
        assert!(!actions[0].root && actions[1].root);
        assert_eq!(actions[2].shadow, Some(true));
        assert_eq!(
            parse(Some(&json!({"command": "ls"})), true).unwrap()[0].kind,
            ActionKind::Command {
                command: "ls".into()
            }
        );
        for nothing in [json!(null), json!(false), json!(""), json!([])] {
            assert!(parse(Some(&nothing), true).unwrap().is_empty());
        }
    }

    #[test]
    fn rejects_invalid_specs() {
        for spec in [
            json!("!root.sql"),
            json!(1),
            json!({"_": "nope"}),
            json!({"_": "sql"}),
            json!({"_": "command", "command": "ls", "shadow": "yes"}),
        ] {
            assert!(parse(Some(&spec), false).is_err(), "{spec}");
        }
    }
}
