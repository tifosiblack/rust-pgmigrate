//! `--!include file.sql`: pulls files from `migrations/fixtures` into the
//! current migration. Committed migrations hold the expanded text, between
//! `--! Included` and `--! EndIncluded` markers.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;

use crate::settings::Settings;
use crate::sql::js_trim;

static INCLUDE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^--![ \t]*include[ \t]+(.*\.sql)[ \t\r]*$").unwrap());
static RESERVED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"--!\s*(End)?Included?").unwrap());

pub fn fixtures_folder(settings: &Settings) -> PathBuf {
    settings.migrations_folder.join("fixtures")
}

/// Expands every include, recursively.
pub fn expand(content: &str, fixtures: &Path) -> Result<String> {
    expand_nested(content, fixtures, &mut Vec::new())
}

/// `parents` holds the files being included, outermost first.
fn expand_nested(content: &str, fixtures: &Path, parents: &mut Vec<PathBuf>) -> Result<String> {
    if RESERVED.is_match(content) {
        bail!(
            "`--! Included` / `--! EndIncluded` comments are not allowed in migrations. \
             Use `--!include` instead."
        );
    }
    let mut lines = Vec::new();
    for line in content.split('\n') {
        let Some(found) = INCLUDE.captures(line) else {
            lines.push(line.to_string());
            continue;
        };
        let name = &found[1];
        let path = resolve(name, fixtures)?;
        if parents.contains(&path) {
            let trace: Vec<_> = parents.iter().map(|p| p.display().to_string()).collect();
            bail!(
                "Circular include detected - '{}' is included again! Trace:\n  {}",
                path.display(),
                trace.join("\n  ")
            );
        }
        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read '{}'", path.display()))?;
        parents.push(path);
        let expanded = expand_nested(&contents, fixtures, parents)?;
        parents.pop();
        lines.push(format!(
            "--! Included {name}\n{}\n--! EndIncluded {name}",
            js_trim(&expanded)
        ));
    }
    Ok(lines.join("\n"))
}

fn resolve(name: &str, fixtures: &Path) -> Result<PathBuf> {
    let root = fs::canonicalize(fixtures).with_context(|| {
        format!(
            "Found '--!include' but the fixtures folder '{}' can't be opened",
            fixtures.display()
        )
    })?;
    let path = fs::canonicalize(root.join(name))
        .with_context(|| format!("Can't include '{name}' from '{}'", root.display()))?;
    if !path.starts_with(&root) {
        bail!(
            "Forbidden: cannot include path '{}' because it's not inside '{}'",
            path.display(),
            root.display()
        );
    }
    Ok(path)
}

/// Turns expanded includes back into `--!include` lines.
pub fn collapse(body: &str) -> String {
    let mut output = Vec::new();
    let mut lines = body.split('\n');
    while let Some(line) = lines.next() {
        if let Some(name) = line.strip_prefix("--! Included ") {
            let end = format!("--! EndIncluded {name}");
            let mut rest = lines.clone();
            if rest.any(|line| line == end) {
                output.push(format!("--!include {name}"));
                lines = rest;
                continue;
            }
        }
        output.push(line.to_string());
    }
    output.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, contents) in files {
            let path = dir.path().join("fixtures").join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        dir
    }

    #[test]
    fn expands_and_collapses_nested_includes() {
        let dir = fixtures(&[
            ("a.sql", "select 'a';\n--! include sub/b.sql\n"),
            ("sub/b.sql", "\nselect 'b';\n"),
        ]);
        let source = "--!include a.sql\nselect 1;\n--!include sub/b.sql\n";
        let expanded = expand(source, &dir.path().join("fixtures")).unwrap();
        let b = "--! Included sub/b.sql\nselect 'b';\n--! EndIncluded sub/b.sql";
        assert_eq!(
            expanded,
            format!(
                "--! Included a.sql\nselect 'a';\n{b}\n--! EndIncluded a.sql\nselect 1;\n{b}\n"
            )
        );
        assert_eq!(collapse(&expanded), source);
        assert_eq!(
            collapse("--! Included x.sql\nselect 1;"),
            "--! Included x.sql\nselect 1;"
        );
    }

    #[test]
    fn rejects_unsafe_includes() {
        let dir = fixtures(&[
            ("loop.sql", "--!include loop2.sql"),
            ("loop2.sql", "--!include loop.sql"),
        ]);
        fs::write(dir.path().join("secret.sql"), "").unwrap();
        for (source, expected) in [
            ("--!include loop.sql", "Circular"),
            ("--!include ../secret.sql", "Forbidden"),
            ("--!include missing.sql", "Can't include"),
            ("--! Included a.sql", "not allowed"),
        ] {
            let error = expand(source, &dir.path().join("fixtures")).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        }
    }
}
