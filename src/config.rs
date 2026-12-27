//! Locating and reading the `.gmrc` file.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

pub const DEFAULT_PATH: &str = ".gmrc";
const DEFAULT_PATHS: [&str; 3] = [DEFAULT_PATH, ".gmrc.js", ".gmrc.cjs"];

pub type RawSettings = Map<String, Value>;

pub fn find_default() -> Option<PathBuf> {
    DEFAULT_PATHS.iter().map(PathBuf::from).find(|p| p.exists())
}

pub fn is_javascript(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext == "js" || ext == "cjs")
}

/// Reads the raw settings; they still need validating by `Settings::parse`.
pub fn load(config: Option<&Path>) -> Result<RawSettings> {
    let path = match config {
        Some(path) if !path.exists() => {
            bail!("Failed to import '{}': file not found", path.display())
        }
        Some(path) => path.to_path_buf(),
        None => {
            find_default().context("No .gmrc file found; please run `pgmigrate init` first.")?
        }
    };
    if path.extension().is_some_and(|ext| ext == "mjs") {
        bail!("ES modules aren't supported, change your config extension to .cjs.");
    }
    let value = if is_javascript(&path) {
        load_javascript(&path)
    } else {
        load_json5(&path)
    }
    .with_context(|| format!("Failed to load '{}'", path.display()))?;
    match value {
        Value::Object(settings) => Ok(settings),
        _ => bail!("Expected '{}' to contain a settings object", path.display()),
    }
}

fn load_json5(path: &Path) -> Result<Value> {
    Ok(json5::from_str(&fs::read_to_string(path)?)?)
}

/// JavaScript configuration needs Node.js to be installed.
fn load_javascript(path: &Path) -> Result<Value> {
    // The leading newline separates our output from anything the file prints.
    const SCRIPT: &str = r"process.stdout.write('\n' + JSON.stringify(require(process.argv[1])))";
    let output = Command::new("node")
        .args(["-e", SCRIPT])
        .arg(fs::canonicalize(path)?)
        .stderr(Stdio::inherit())
        .output()
        .context("Could not run `node`, which JavaScript configuration files require")?;
    if !output.status.success() {
        bail!("node failed ({})", output.status);
    }
    let stdout = String::from_utf8(output.stdout)?;
    let json = stdout.lines().last().unwrap_or_default();
    serde_json::from_str(json).context("The file does not export a plain object")
}
