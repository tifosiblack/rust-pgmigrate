//! Committed migrations: file format, validation and execution.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use postgres::Client;
use regex::Regex;

use crate::db;
use crate::log;
use crate::settings::Settings;
use crate::sql::{calculate_hash, js_trim};

/// `001.sql` or `001-message.sql`.
pub static FILENAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]+)(-[-_a-zA-Z0-9]*)?\.sql$").unwrap());

// Headers start with a capital letter; anything else is part of the body. A
// carriage return never matches, so CRLF files are rejected.
static HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^--! ([A-Z][a-zA-Z0-9_]*)(?::([^\r\n]*))?$").unwrap());

static NO_TRANSACTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^--!\s*no-transaction(?-u:\b)").unwrap());

/// The `--! Key: value` lines at the top of a migration, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Headers(pub Vec<(String, Option<String>)>);

impl Headers {
    pub fn contains(&self, key: &str) -> bool {
        self.0.iter().any(|(name, _)| name == key)
    }

    /// The value of a header; `None` if missing or empty.
    pub fn get(&self, key: &str) -> Option<&str> {
        let (_, value) = self.0.iter().find(|(name, _)| name == key)?;
        value.as_deref().filter(|value| !value.is_empty())
    }

    pub fn without(mut self, keys: &[&str]) -> Self {
        self.0.retain(|(name, _)| !keys.contains(&name.as_str()));
        self
    }

    pub fn lines(&self) -> impl Iterator<Item = String> {
        self.0.iter().map(|(key, value)| match value.as_deref() {
            None | Some("") => format!("--! {key}"),
            Some(value) => format!("--! {key}: {value}"),
        })
    }
}

/// Splits headers from the body, which is returned trimmed and with a trailing
/// newline. `strict` requires a blank line after the headers.
pub fn parse_text(path: &Path, contents: &str, strict: bool) -> Result<(Headers, String)> {
    let mut headers = Headers::default();
    let mut rest = contents;
    loop {
        let (line, tail) = rest.split_once('\n').unwrap_or((rest, ""));
        let Some(found) = HEADER.captures(line) else {
            if strict && line == "\r" {
                bail!(
                    "Invalid migration '{}': its line endings are CRLF instead of LF, perhaps \
                     because git converts them. Add `migrations/committed/*.sql text eol=lf` to \
                     .gitattributes, then check the file out again.",
                    path.display()
                );
            }
            if strict && !line.is_empty() {
                bail!(
                    "Invalid migration '{}': there should be two newlines after the headers section",
                    path.display()
                );
            }
            break;
        };
        if headers.contains(&found[1]) {
            bail!(
                "Invalid migration '{}': header '{}' is specified more than once",
                path.display(),
                &found[1]
            );
        }
        let value = found.get(2).map(|value| js_trim(value.as_str()).into());
        headers.0.push((found[1].into(), value));
        rest = tail;
    }
    Ok((headers, format!("{}\n", js_trim(rest))))
}

pub fn serialize(body: &str, headers: &Headers) -> String {
    let body = js_trim(body);
    if headers.0.is_empty() {
        return format!("{body}\n");
    }
    let headers: Vec<_> = headers.lines().collect();
    format!("{}\n\n{body}\n", headers.join("\n"))
}

pub fn is_no_transaction(body: &str) -> bool {
    NO_TRANSACTION.is_match(body)
}

#[derive(Clone, Debug)]
pub struct CommittedMigration {
    /// Name of the file on disk, including the message slug.
    pub real_filename: String,
    /// Name recorded in the database: only the number and extension.
    pub filename: String,
    pub number: u64,
    pub path: PathBuf,
    pub hash: String,
    pub previous_hash: Option<String>,
    pub allow_invalid_hash: bool,
    pub body: String,
}

impl CommittedMigration {
    fn read(path: PathBuf, real_filename: String, number: &str) -> Result<Self> {
        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read '{}'", path.display()))?;
        let (headers, body) = parse_text(&path, &contents, true)?;
        let required = |key: &str| {
            headers.get(key).with_context(|| {
                format!(
                    "Invalid committed migration '{}': no '{key}' comment",
                    path.display()
                )
            })
        };
        Ok(Self {
            filename: format!("{number}.sql"),
            number: number
                .parse()
                .with_context(|| format!("Invalid migration number in '{}'", path.display()))?,
            previous_hash: Some(required("Previous")?)
                .filter(|hash| *hash != "-")
                .map(String::from),
            hash: required("Hash")?.into(),
            allow_invalid_hash: headers.contains("AllowInvalidHash"),
            real_filename,
            path,
            body,
        })
    }

    fn check_hash(&self) -> Result<()> {
        let actual = calculate_hash(&self.body, self.previous_hash.as_deref());
        match (actual == self.hash, self.allow_invalid_hash) {
            (false, false) => bail!(
                "Hash for {} does not match - {actual} !== {}; has the file been tampered with?",
                self.real_filename,
                self.hash
            ),
            (true, true) => bail!(
                "Invalid hash allowed for {}; but hash matches.",
                self.real_filename
            ),
            _ => Ok(()),
        }
    }

    pub fn run(&self, client: &mut Client, settings: &Settings, database: &str) -> Result<()> {
        self.check_hash()?;
        run_body(
            client,
            settings,
            database,
            &self.body,
            &self.filename,
            |client| {
                client.execute(
                    "insert into graphile_migrate.migrations(hash, previous_hash, filename) \
                 values ($1, $2, $3)",
                    &[&self.hash, &self.previous_hash, &self.filename],
                )?;
                Ok(())
            },
        )
    }
}

/// Compiles and runs a migration, in a transaction unless it opts out. `record`
/// is called in that same transaction.
pub fn run_body(
    client: &mut Client,
    settings: &Settings,
    database: &str,
    body: &str,
    filename: &str,
    record: impl FnOnce(&mut Client) -> Result<()>,
) -> Result<()> {
    let sql = settings.compile(body, database)?;
    // The current migration can still have headers; ignore them, as committing
    // moves them out of the body.
    let (_, stripped) = parse_text(Path::new(filename), &sql, false)?;
    let run = |client: &mut Client| {
        db::run_sql(client, &sql, filename)?;
        record(client)
    };
    db::with_advisory_lock(client, |client| {
        if is_no_transaction(&stripped) {
            run(client)
        } else {
            db::with_transaction(client, run)
        }
    })
}

pub fn committed_folder(settings: &Settings) -> PathBuf {
    settings.migrations_folder.join("committed")
}

/// Reads all committed migrations and checks that they form a single chain.
pub fn all(settings: &Settings) -> Result<Vec<CommittedMigration>> {
    let folder = committed_folder(settings);
    fs::create_dir_all(&folder)
        .with_context(|| format!("Failed to create '{}'", folder.display()))?;

    let mut migrations = Vec::new();
    for entry in fs::read_dir(&folder)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if let Some(found) = FILENAME.captures(&name) {
            let migration = CommittedMigration::read(entry.path(), name.clone(), &found[1])?;
            migrations.push(migration);
        }
    }
    migrations.sort_by(|a, b| (a.number, &a.real_filename).cmp(&(b.number, &b.real_filename)));

    let mut previous: Option<&CommittedMigration> = None;
    for migration in &migrations {
        let expected = migration.previous_hash.as_deref();
        match previous {
            None if expected.is_some() => bail!(
                "Migration '{}' expected a previous migration ('{}'), but no correctly ordered \
                 previous migration was found",
                migration.real_filename,
                expected.unwrap_or_default()
            ),
            Some(previous) if expected != Some(&previous.hash) => bail!(
                "Previous migration with hash '{}' doesn't match '{}''s expected previous hash '{}'",
                previous.hash,
                migration.real_filename,
                expected.unwrap_or("-")
            ),
            _ => previous = Some(migration),
        }
    }
    Ok(migrations)
}

/// Creates the tracking tables, or checks them if they are managed elsewhere.
fn ensure_schema(client: &mut Client, settings: &Settings) -> Result<()> {
    if settings.manage_schema {
        client.batch_execute(
            "create schema if not exists graphile_migrate;

            create table if not exists graphile_migrate.migrations (
              hash text primary key,
              previous_hash text references graphile_migrate.migrations,
              filename text not null,
              date timestamptz not null default now()
            );

            create table if not exists graphile_migrate.current (
              filename text primary key default 'current.sql',
              content text not null,
              date timestamptz not null default now()
            );",
        )?;
        return Ok(());
    }
    for (table, expected) in [("migrations", 4), ("current", 3)] {
        let columns: i64 = client
            .query_one(
                "select count(*) from pg_catalog.pg_attribute a
                 join pg_catalog.pg_class c on c.oid = a.attrelid
                 join pg_catalog.pg_namespace n on n.oid = c.relnamespace
                 where n.nspname = 'graphile_migrate' and c.relname = $1
                   and c.relkind = 'r' and a.attnum > 0 and not a.attisdropped",
                &[&table],
            )?
            .get(0);
        if columns != expected {
            bail!(
                "You've set manageGraphileMigrateSchema to false, but the \
                 'graphile_migrate.{table}' table is missing or has the wrong number of columns \
                 ({columns} != {expected}) - we cannot continue."
            );
        }
    }
    Ok(())
}

/// Number of the last migration run on this database.
pub fn last_executed(client: &mut Client, settings: &Settings) -> Result<Option<u64>> {
    ensure_schema(client, settings)?;
    let mut last = None;
    for row in client.query("select filename from graphile_migrate.migrations", &[])? {
        let filename: String = row.get(0);
        let number = filename
            .trim_end_matches(".sql")
            .parse::<u64>()
            .with_context(|| format!("Unexpected migration '{filename}' in the database"))?;
        last = last.max(Some(number));
    }
    Ok(last)
}

pub fn pending(settings: &Settings, last: Option<u64>) -> Result<Vec<CommittedMigration>> {
    let mut migrations = all(settings)?;
    migrations.retain(|migration| last.is_none_or(|last| migration.number > last));
    Ok(migrations)
}

pub fn announce(migration: &CommittedMigration, label: &str) {
    let warning = if migration.allow_invalid_hash {
        " (🚨 INVALID HASH, allowed via AllowInvalidHash 🚨)"
    } else {
        ""
    };
    log::info(format!(
        "{label}: Running migration '{}'{warning}",
        migration.real_filename
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str, strict: bool) -> Result<(Headers, String)> {
        parse_text(Path::new("test.sql"), text, strict)
    }

    #[test]
    fn round_trips() {
        let text = "--! Previous: -\n--! Hash: sha1:abc\n--! Flag\n\nselect 1;\n";
        let (headers, body) = parse(text, true).unwrap();
        assert_eq!(body, "select 1;\n");
        assert_eq!(headers.get("Hash"), Some("sha1:abc"));
        assert!(headers.contains("Flag"));
        assert_eq!(serialize(&body, &headers), text);
    }

    #[test]
    fn rejects_malformed_headers() {
        assert!(parse("--! A: 1\n--! A: 2\n\nx", true).is_err());
        assert!(parse("--! A: 1\nselect 1;", true).is_err());
        assert!(parse("--! A: 1\nselect 1;", false).is_ok());
        assert!(parse("--! Previous: -\r\n\r\nselect 1;", true).is_err());
    }

    #[test]
    fn lowercase_directives_are_not_headers() {
        let (headers, body) = parse("--! no-transaction\nselect 1;", false).unwrap();
        assert_eq!(headers, Headers::default());
        assert!(is_no_transaction(&body));
        assert!(!is_no_transaction("select 1;\n--! no-transaction"));
    }
}
