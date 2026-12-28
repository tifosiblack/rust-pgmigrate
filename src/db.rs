//! PostgreSQL access: connections, locking and readable SQL errors.

use anyhow::{Result, anyhow, bail};
use postgres::error::ErrorPosition;
use postgres::{Client, SimpleQueryMessage};

use crate::connection;
use crate::settings::Settings;

/// "GRAPHILE MIGRATE" on a phone keypad; shared with graphile-migrate.
const ADVISORY_LOCK: i64 = 4_727_445_306_447_283;

/// Held while running the current migration. Only used by pgmigrate.
pub const CURRENT_LOCK: i64 = ADVISORY_LOCK + 1;

/// Connects and applies `pgSettings` to the session.
pub fn connect(settings: &Settings, connection_string: &str) -> Result<Client> {
    let mut client = connection::parse(connection_string)?.connect()?;
    for (key, value) in &settings.pg_settings {
        client.execute(
            "select pg_catalog.set_config($1::text, $2::text, false)",
            &[key, value],
        )?;
    }
    Ok(client)
}

/// Advisory locks are re-entrant, so calls can be nested on one client.
pub fn with_advisory_lock<T>(
    client: &mut Client,
    f: impl FnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    let locked: bool = client
        .query_one("select pg_try_advisory_lock($1)", &[&ADVISORY_LOCK])?
        .get(0);
    if !locked {
        bail!("Failed to get exclusive lock: another migration is in progress");
    }
    let result = f(client);
    let unlocked = client.execute("select pg_advisory_unlock($1)", &[&ADVISORY_LOCK]);
    let value = result?; // takes precedence over a failure to unlock
    unlocked?;
    Ok(value)
}

pub fn with_transaction<T>(
    client: &mut Client,
    f: impl FnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    client.batch_execute("begin")?;
    match f(client) {
        Ok(value) => {
            client.batch_execute("commit")?;
            Ok(value)
        }
        Err(error) => {
            // If this fails the connection is gone, which rolls back anyway.
            let _ = client.batch_execute("rollback");
            Err(error)
        }
    }
}

/// Runs one or more statements, explaining where any error occurred.
pub fn run_sql(client: &mut Client, sql: &str, filename: &str) -> Result<Vec<SimpleQueryMessage>> {
    client
        .simple_query(sql)
        .map_err(|error| describe_error(&error, sql, filename))
}

pub fn escape_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn describe_error(error: &postgres::Error, sql: &str, filename: &str) -> anyhow::Error {
    let Some(db_error) = error.as_db_error() else {
        return anyhow!("🛑 Error occurred whilst running \"{filename}\": {error}");
    };
    let mut lines = match db_error.position() {
        Some(ErrorPosition::Original(position)) => locate(sql, *position as usize, filename),
        _ => vec![format!("🛑 Error occurred whilst running \"{filename}\":")],
    };
    lines.push(format!(
        "| {}: {}",
        db_error.code().code(),
        db_error.message()
    ));
    lines.push(String::new());
    lines.push(format!("    Severity: {}", db_error.severity()));
    for (label, value) in [
        ("Detail:  ", db_error.detail()),
        ("Hint:    ", db_error.hint()),
        ("Where:   ", db_error.where_()),
    ] {
        if let Some(value) = value {
            lines.push(format!("    {label} {value}"));
        }
    }
    anyhow!(lines.join("\n"))
}

/// Shows the lines leading to `position`, a 1-based character offset.
fn locate(sql: &str, position: usize, filename: &str) -> Vec<String> {
    let before: String = sql.chars().take(position.saturating_sub(1)).collect();
    let line = before.matches('\n').count();
    let column = before.chars().rev().take_while(|&c| c != '\n').count();
    let mut output = vec![format!(
        "🛑 Error occurred at line {}, column {} of \"{filename}\":",
        line + 1,
        column + 1
    )];
    let first = line.saturating_sub(3);
    output.extend(
        sql.split('\n')
            .skip(first)
            .take(line - first + 1)
            .map(|text| format!("|   {}", text.trim_end_matches('\r'))),
    );
    output.push(format!("| --{}^", "-".repeat(column)));
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_errors_by_character() {
        // `x` is the 16th character, but the 18th byte.
        let output = locate("select 'éé';\n  x y\nz", 16, "f.sql");
        assert_eq!(
            output,
            [
                "🛑 Error occurred at line 2, column 3 of \"f.sql\":",
                "|   select 'éé';",
                "|     x y",
                "| ----^",
            ]
        );
    }
}
