//! The current migration: `current.sql`, or numbered files in `current/`.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;

use crate::includes;
use crate::migration::{self, FILENAME};
use crate::settings::Settings;
use crate::sql::js_trim;

static SPLIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^--! split: ([0-9]+(?:-[-_a-zA-Z0-9]+)?\.sql)$").unwrap());

#[derive(Clone, Debug, PartialEq)]
pub enum Location {
    File(PathBuf),
    Folder(PathBuf),
}

impl Location {
    pub fn find(settings: &Settings) -> Result<Self> {
        let file = settings.migrations_folder.join("current.sql");
        let folder = settings.migrations_folder.join("current");
        if file.exists() && !file.is_file() {
            bail!("'{}' exists but is not a file.", file.display());
        }
        if folder.exists() && !folder.is_dir() {
            bail!("'{}' exists but is not a directory.", folder.display());
        }
        match (file.exists(), folder.exists()) {
            (true, true) => bail!(
                "Invalid current migration: both the '{}' file and the '{}' directory exist; \
                 only one of these may exist at a time.",
                file.display(),
                folder.display()
            ),
            (_, false) => Ok(Self::File(file)),
            (false, true) => Ok(Self::Folder(folder)),
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::File(path) | Self::Folder(path) => path,
        }
    }

    pub fn exists(&self) -> bool {
        self.path().exists()
    }

    /// Reads the whole migration, with its includes expanded.
    pub fn read(&self, settings: &Settings) -> Result<String> {
        includes::expand(&self.read_raw()?, &includes::fixtures_folder(settings))
    }

    /// Reads the migration as written. A missing file counts as empty, and folder
    /// contents are joined with `--! split:` markers.
    pub fn read_raw(&self) -> Result<String> {
        match self {
            Self::File(path) => match fs::read_to_string(path) {
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
                result => result.with_context(|| format!("Failed to read '{}'", path.display())),
            },
            Self::Folder(folder) => read_folder(folder),
        }
    }

    /// Replaces the migration, splitting it at `--! split:` markers if it is a
    /// folder. Numbered files that are no longer needed are removed.
    pub fn write(&self, body: &str) -> Result<()> {
        let folder = match self {
            Self::File(path) => {
                return fs::write(path, body)
                    .with_context(|| format!("Failed to write '{}'", path.display()));
            }
            Self::Folder(folder) => folder,
        };
        let files = split(body)?;
        for (name, contents) in &files {
            let path = folder.join(name);
            fs::write(&path, contents)
                .with_context(|| format!("Failed to write '{}'", path.display()))?;
        }
        for name in sql_files(folder)? {
            if FILENAME.is_match(&name) && !files.iter().any(|(written, _)| *written == name) {
                fs::remove_file(folder.join(name))?;
            }
        }
        Ok(())
    }
}

/// Names of the non-hidden `.sql` files in a folder.
fn sql_files(folder: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in
        fs::read_dir(folder).with_context(|| format!("Failed to read '{}'", folder.display()))?
    {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') && name.ends_with(".sql") {
            names.push(name);
        }
    }
    Ok(names)
}

fn file_id(name: &str) -> Result<u64> {
    let found = FILENAME.captures(name).with_context(|| {
        format!(
            "Invalid current migration filename: '{name}'. File must follow the naming 001.sql or \
             001-message.sql, where 001 is a unique number (with optional zero padding) and \
             message is an optional alphanumeric string."
        )
    })?;
    match found[1].parse() {
        Ok(id) if id > 0 => Ok(id),
        _ => bail!(
            "Invalid current migration filename: '{name}'. File must start with a positive number."
        ),
    }
}

fn read_folder(folder: &Path) -> Result<String> {
    let mut files = BTreeMap::new();
    for name in sql_files(folder)? {
        let id = file_id(&name)?;
        if let Some(other) = files.insert(id, name.clone()) {
            bail!(
                "Current migration filename clash: files must have a unique numeric prefix, but \
                 at least 2 files ('{name}' and '{other}') have the prefix '{id}'."
            );
        }
    }

    let mut header_lines = Vec::new();
    let mut parts = Vec::new();
    for name in files.values() {
        let path = folder.join(name);
        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read '{}'", path.display()))?;
        let (headers, body) = migration::parse_text(&path, &contents, false)?;
        if migration::is_no_transaction(&body) {
            bail!(
                "Error in '{}': cannot use '--! no-transaction' with 'current/' directory \
                 migrations; use 'current.sql' instead.",
                path.display()
            );
        }
        header_lines.extend(headers.lines());
        parts.push(format!("--! split: {name}\n{body}"));
    }
    let body = parts.join("\n");
    if header_lines.is_empty() {
        Ok(body)
    } else {
        Ok(format!("{}\n\n{body}", header_lines.join("\n")))
    }
}

/// Splits a migration into the files that make it up. Lines before the first
/// marker, such as headers, go to the first file.
fn split(body: &str) -> Result<Vec<(String, String)>> {
    let mut files: Vec<(String, Vec<&str>)> = Vec::new();
    let mut leading = Vec::new();
    let mut highest = 0;
    for line in body.split('\n') {
        if let Some(found) = SPLIT.captures(line) {
            let name = found[1].to_string();
            let id = file_id(&name)?;
            if id <= highest {
                bail!(
                    "Bad migration, split ids must be monotonically increasing, but '{id}' (from \
                     '{name}') <= '{highest}'."
                );
            }
            highest = id;
            files.push((name, std::mem::take(&mut leading)));
        } else if let Some((_, lines)) = files.last_mut() {
            lines.push(line);
        } else {
            leading.push(line);
        }
    }
    if files.is_empty() {
        files.push(("1-current.sql".into(), leading));
    }
    Ok(files
        .into_iter()
        .map(|(name, lines)| (name, format!("{}\n", js_trim(&lines.join("\n")))))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
        write("10-b.sql", "select 2;\n");
        write("002-a.sql", "--! Message: hello\n\nselect 1;\n");
        write(".hidden.sql", "nope");
        write("notes.txt", "nope");

        let location = Location::Folder(dir.path().into());
        let body = location.read_raw().unwrap();
        assert_eq!(
            body,
            "--! Message: hello\n\n--! split: 002-a.sql\nselect 1;\n\n--! split: 10-b.sql\nselect 2;\n"
        );
        location.write(&body).unwrap();
        assert_eq!(location.read_raw().unwrap(), body);

        location.write("-- blank\n").unwrap();
        assert_eq!(sql_files(dir.path()).unwrap(), ["1-current.sql"]);
        assert!(dir.path().join("notes.txt").exists());
    }

    #[test]
    fn rejects_bad_names_and_order() {
        assert!(split("--! split: 2.sql\na\n--! split: 1.sql\nb").is_err());
        assert!(file_id("000.sql").is_err());
        assert!(file_id("a.sql").is_err());
    }

    #[test]
    fn rejects_clashing_prefixes() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("1.sql"), "").unwrap();
        fs::write(dir.path().join("001-a.sql"), "").unwrap();
        assert!(read_folder(dir.path()).is_err());
    }
}
