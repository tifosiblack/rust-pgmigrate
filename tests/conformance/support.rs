//! Runs pgmigrate and graphile-migrate in identical, disposable projects.
//! Shared by the conformance tests and the benchmark.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use pgmigrate::connection;
use postgres::{Client, Config, NoTls};
use tempfile::TempDir;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pgmigrate,
    /// The latest stable version.
    Graphile1,
    /// The preview of version 2, which adds `current` and `--!include`.
    Graphile2,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pgmigrate => "pgmigrate",
            Self::Graphile1 => "graphile-migrate 1.4.1",
            Self::Graphile2 => "graphile-migrate 2.0.0-rc.6",
        }
    }

    /// Folder of the npm package. Not meaningful for pgmigrate.
    pub fn package(self) -> PathBuf {
        let alias = if self == Self::Graphile1 {
            "graphile-migrate-1"
        } else {
            "graphile-migrate-2"
        };
        let modules =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/node_modules");
        let package = modules.join(alias);
        assert!(
            package.exists(),
            "graphile-migrate is missing: run `npm ci --prefix tests/conformance`"
        );
        package
    }

    fn command(self) -> Command {
        if self == Self::Pgmigrate {
            return Command::new(env!("CARGO_BIN_EXE_pgmigrate"));
        }
        // Not through `npx`, which would add its own start-up time.
        let mut command = Command::new("node");
        command.arg(self.package().join("dist/cli.js"));
        command
    }
}

/// A folder and two empty databases, removed when dropped.
pub struct Project {
    pub dir: TempDir,
    pub database: String,
    root_url: String,
}

impl Project {
    pub fn new(name: &str) -> Self {
        let root_url = env::var("TEST_ROOT_DATABASE_URL")
            .expect("TEST_ROOT_DATABASE_URL must be a PostgreSQL superuser URL");
        let project = Self {
            dir: tempfile::tempdir().unwrap(),
            database: format!("pgmigrate_test_{name}"),
            root_url,
        };
        for suffix in ["", "_shadow"] {
            project.recreate_database(suffix);
        }
        fs::create_dir_all(project.dir.path().join("migrations/committed")).unwrap();
        project.write(".gmrc", "{}");
        project.write("migrations/current.sql", "-- Enter migration here\n");
        project
    }

    pub fn url(&self, suffix: &str) -> String {
        connection::with_database(&self.root_url, &format!("{}{suffix}", self.database))
    }

    /// Superuser connection, to another database than the project's.
    pub fn root(&self) -> Client {
        self.config().connect(NoTls).unwrap()
    }

    pub fn client(&self, suffix: &str) -> Client {
        let database = format!("{}{suffix}", self.database);
        self.config().dbname(&database).connect(NoTls).unwrap()
    }

    /// Not through pgmigrate's own connections, as those are being tested.
    fn config(&self) -> Config {
        self.root_url.parse().unwrap()
    }

    pub fn write(&self, path: &str, contents: &str) {
        let path = self.dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Committed migrations are read-only, so they can't be overwritten.
        let _ = fs::remove_file(&path);
        fs::write(path, contents).unwrap();
    }

    pub fn command(&self, tool: Tool, args: &[&str]) -> Command {
        let mut command = tool.command();
        command
            .args(args)
            .current_dir(self.dir.path())
            .env("DATABASE_URL", self.url(""))
            .env("SHADOW_DATABASE_URL", self.url("_shadow"))
            .env("ROOT_DATABASE_URL", &self.root_url)
            .env("NO_COLOR", "1")
            .env_remove("NODE_OPTIONS")
            .stdin(Stdio::null());
        command
    }

    pub fn recreate_database(&self, suffix: &str) {
        self.drop_database(suffix);
        let sql = format!("create database {}{suffix}", self.database);
        self.root().batch_execute(&sql).unwrap();
    }

    fn drop_database(&self, suffix: &str) {
        let name = format!("{}{suffix}", self.database);
        let sql = format!("drop database if exists {name} with (force)");
        self.root().batch_execute(&sql).unwrap();
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            for suffix in ["", "_shadow"] {
                self.drop_database(suffix);
            }
        }
    }
}
