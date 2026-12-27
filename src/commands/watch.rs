use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use std::{fs, thread};

use anyhow::Result;

use super::current::{prepare, run_current};
use crate::settings::{Settings, Target};
use crate::{includes, log};

const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// Some editors write files bit by bit: wait until nothing changes this long.
const SETTLE_TIME: Duration = Duration::from_millis(200);

/// Runs the current migration every time that it, or a fixture, changes.
pub fn watch(settings: &Settings, target: Target) -> Result<()> {
    prepare(settings, target, false)?;
    loop {
        // Taken before running, so that edits made meanwhile are noticed.
        let snapshot = Snapshot::take(settings);
        if let Err(error) = run_current(settings, target, false) {
            log::log_error(error);
        }
        snapshot.wait_for_change(settings);
    }
}

/// Modification times and sizes of everything the current migration may use.
///
/// Polling is deliberate: file system events are lost when git replaces files.
#[derive(PartialEq)]
struct Snapshot(BTreeMap<PathBuf, (Option<SystemTime>, u64)>);

impl Snapshot {
    fn take(settings: &Settings) -> Self {
        let mut files = BTreeMap::new();
        let mut paths = vec![
            settings.migrations_folder.join("current.sql"),
            settings.migrations_folder.join("current"),
            includes::fixtures_folder(settings),
        ];
        while let Some(path) = paths.pop() {
            // Skipping linked folders keeps this from looping forever.
            if let Ok(entries) = fs::read_dir(&path) {
                paths.extend(entries.flatten().filter_map(|entry| {
                    let is_linked_folder = entry.path().is_symlink() && entry.path().is_dir();
                    (!is_linked_folder).then(|| entry.path())
                }));
            }
            if let Ok(metadata) = fs::metadata(&path) {
                files.insert(path, (metadata.modified().ok(), metadata.len()));
            }
        }
        Self(files)
    }

    /// Blocks until the files differ from this snapshot and have settled.
    fn wait_for_change(&self, settings: &Settings) {
        let mut latest = Self::take(settings);
        while latest == *self {
            thread::sleep(POLL_INTERVAL);
            latest = Self::take(settings);
        }
        loop {
            thread::sleep(SETTLE_TIME);
            let next = Self::take(settings);
            if next == latest {
                return;
            }
            latest = next;
        }
    }
}
