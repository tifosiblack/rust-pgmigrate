//! End-to-end tests of the binary against a real PostgreSQL server.
//!
//! They need TEST_ROOT_DATABASE_URL, a superuser URL. Each test creates and
//! drops its own databases, named `pgmigrate_test_*`.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use pgmigrate::connection;
use postgres::Client;
use tempfile::TempDir;

struct Project {
    dir: TempDir,
    name: String,
    root_url: String,
}

impl Project {
    fn new(test: &str) -> Self {
        let root_url = env::var("TEST_ROOT_DATABASE_URL")
            .expect("TEST_ROOT_DATABASE_URL must be a PostgreSQL superuser URL");
        let project = Self {
            dir: tempfile::tempdir().unwrap(),
            name: format!("pgmigrate_test_{test}"),
            root_url,
        };
        project.drop_databases();
        project
            .root()
            .batch_execute(&format!("create database {}", project.name))
            .unwrap();
        project.ok(&["init"]);
        project
    }

    fn url(&self, suffix: &str) -> String {
        connection::with_database(&self.root_url, &format!("{}{suffix}", self.name))
    }

    fn root(&self) -> Client {
        connection::parse(&self.root_url)
            .unwrap()
            .connect()
            .unwrap()
    }

    fn drop_databases(&self) {
        let mut root = self.root();
        for suffix in ["", "_shadow"] {
            let sql = format!("drop database if exists {}{suffix} with (force)", self.name);
            root.batch_execute(&sql).unwrap();
        }
    }

    fn query(&self, suffix: &str, sql: &str) -> String {
        let mut client = connection::parse(&self.url(suffix))
            .unwrap()
            .connect()
            .unwrap();
        client.query_one(sql, &[]).unwrap().get(0)
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    fn write(&self, path: &str, contents: &str) {
        fs::write(self.path(path), contents).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap()
    }

    fn committed(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.path("migrations/committed"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pgmigrate"));
        command
            .args(args)
            .current_dir(self.dir.path())
            .env("DATABASE_URL", self.url(""))
            .env("SHADOW_DATABASE_URL", self.url("_shadow"))
            .env("ROOT_DATABASE_URL", &self.root_url)
            .stdin(Stdio::null());
        command
    }

    fn exec(&self, args: &[&str], code: i32) -> Output {
        let output = self.command(args).output().unwrap();
        assert_eq!(output.status.code(), Some(code), "{args:?}: {output:#?}");
        output
    }

    fn ok(&self, args: &[&str]) -> String {
        String::from_utf8(self.exec(args, 0).stdout).unwrap()
    }

    fn fails(&self, args: &[&str]) -> String {
        String::from_utf8(self.exec(args, 1).stderr).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.drop_databases();
        }
    }
}

struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_until(what: &str, condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "timed out: {what}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

const USERS: &str = "drop table if exists users;\ncreate table users (id int primary key);\n";
const COUNT_USERS_TABLE: &str =
    "select count(*)::text from pg_class where relname = 'users' and relkind = 'r'";

#[test]
#[ignore = "requires PostgreSQL (TEST_ROOT_DATABASE_URL)"]
fn commit_and_uncommit() {
    let project = Project::new("commit");
    project.ok(&["status"]);
    project.write("migrations/current.sql", USERS);
    project.exec(&["status"], 2);
    project.ok(&["watch", "--once"]);
    assert_eq!(project.query("", COUNT_USERS_TABLE), "1");
    assert!(project.ok(&["watch", "--once"]).contains("unchanged"));

    project.ok(&["commit", "-m", "Add users!"]);
    assert_eq!(project.committed(), ["000001-add-users.sql"]);
    // Produced by graphile-migrate 1.4.1 for the same input.
    let expected = format!(
        "--! Previous: -\n--! Hash: sha1:c697ef6acb7764181e381111990c4513e35c60a3\n\
         --! Message: Add users!\n\n{USERS}"
    );
    assert_eq!(
        project.read("migrations/committed/000001-add-users.sql"),
        expected
    );
    assert_eq!(
        project.read("migrations/current.sql"),
        "-- Enter migration here\n"
    );
    assert_eq!(project.query("_shadow", COUNT_USERS_TABLE), "1");
    project.ok(&["status"]);
    assert!(project.fails(&["commit"]).contains("blank"));

    project.write("migrations/current.sql", "alter table users add name text;");
    project.ok(&["commit"]);
    let second = project.read("migrations/committed/000002.sql");

    project.ok(&["uncommit"]);
    assert_eq!(project.committed().len(), 1);
    assert_eq!(
        project.read("migrations/current.sql"),
        "alter table users add name text;\n"
    );
    assert!(project.fails(&["uncommit"]).contains("not blank"));

    // `uncommit` keeps the schema, so the main database has to be rebuilt.
    project.ok(&["reset", "--erase"]);
    project.ok(&["commit"]);
    assert_eq!(project.read("migrations/committed/000002.sql"), second);
}

#[test]
#[ignore = "requires PostgreSQL (TEST_ROOT_DATABASE_URL)"]
fn failed_commit_is_rolled_back() {
    let project = Project::new("failure");
    let current = "--! Message: Broken\n\ncreate table users ();\nselect 'é', nope;\n";
    project.write("migrations/current.sql", current);
    let error = project.fails(&["commit"]);
    assert!(error.contains("line 2, column 13"), "{error}");
    assert!(error.contains("42703"), "{error}");
    assert_eq!(error.matches("42703").count(), 1, "{error}");
    assert!(project.committed().is_empty());
    assert_eq!(project.read("migrations/current.sql"), current);
    assert_eq!(project.query("", COUNT_USERS_TABLE), "0");
    assert_eq!(project.query("_shadow", COUNT_USERS_TABLE), "0");
}

#[test]
#[ignore = "requires PostgreSQL (TEST_ROOT_DATABASE_URL)"]
fn migrate_status_and_reset() {
    let project = Project::new("migrate");
    project.write("migrations/current.sql", USERS);
    project.ok(&["commit"]);
    project.exec(&["reset"], 2);
    project.write("migrations/current.sql", "select 1;");

    // Simulates a deployment, where only the main database is configured.
    project
        .root()
        .batch_execute(&format!("drop database {0}; ", project.name))
        .unwrap();
    project
        .root()
        .batch_execute(&format!("create database {0}", project.name))
        .unwrap();
    let without_shadow = |args: &[&str]| {
        let mut command = project.command(args);
        command
            .env_remove("SHADOW_DATABASE_URL")
            .env_remove("ROOT_DATABASE_URL");
        command.output().unwrap()
    };
    assert_eq!(without_shadow(&["status"]).status.code(), Some(3));
    assert!(without_shadow(&["migrate"]).status.success());
    assert_eq!(without_shadow(&["status"]).status.code(), Some(2));
    assert!(project.ok(&["migrate"]).contains("Already up to date"));

    project.ok(&["reset", "--erase"]);
    assert_eq!(project.query("", COUNT_USERS_TABLE), "1");

    let path = project.path("migrations/committed/000001.sql");
    let tampered = fs::read_to_string(&path).unwrap() + "select 2;\n";
    fs::remove_file(&path).unwrap();
    fs::write(&path, tampered).unwrap();
    assert!(project.fails(&["reset", "--erase"]).contains("tampered"));
}

#[test]
#[ignore = "requires PostgreSQL (TEST_ROOT_DATABASE_URL)"]
fn actions_and_placeholders() {
    let project = Project::new("actions");
    // Commands go through the system's shell, so their syntax depends on it.
    let (run_seed, dump_env) = if cfg!(windows) {
        ("\"%PGMIGRATE%\" run seed.sql", "set > env.txt")
    } else {
        ("\"$PGMIGRATE\" run seed.sql", "env > env.txt")
    };
    let settings = serde_json::json!({
        "pgSettings": { "search_path": "app,public" },
        "placeholders": { ":GREETING": "!ENV" },
        "afterReset": ["!setup.sql"],
        "afterCurrent": [
            { "_": "command", "command": run_seed },
            { "_": "command", "shadow": true, "command": "exit 1" },
            { "_": "command", "command": dump_env },
        ],
    });
    project.write(".gmrc", &settings.to_string());
    project.write("migrations/setup.sql", "create schema app;");
    project.write("seed.sql", "insert into greetings values (':GREETING');");
    project.write(
        "migrations/current.sql",
        "drop table if exists greetings;\ncreate table greetings (message text);",
    );
    let run = |args: &[&str]| {
        let output = project
            .command(args)
            .env("GREETING", "hello")
            .env("PGMIGRATE", env!("CARGO_BIN_EXE_pgmigrate"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:#?}");
        String::from_utf8(output.stdout).unwrap()
    };
    assert!(project.fails(&["migrate"]).contains("GREETING"));
    run(&["reset", "--erase"]);
    run(&["watch", "--once"]);
    assert_eq!(
        project.query("", "select message from app.greetings"),
        "hello"
    );
    let env = project.read("env.txt");
    let env: Vec<_> = env.lines().map(str::trim_end).collect();
    assert!(env.contains(&format!("GM_DBNAME={}", project.name).as_str()));
    assert!(env.contains(&"DATABASE_URL=postgres://PLEASE:USE@GM_DBURL/INSTEAD"));
    assert!(!env.iter().any(|line| line.starts_with("GM_SHADOW=")));

    project.write(
        "query.sql",
        "select ':DATABASE_NAME' as db, null as nothing",
    );
    assert_eq!(
        run(&["compile", "query.sql"]),
        format!("select '{}' as db, null as nothing\n", project.name)
    );
    assert!(run(&["run", "query.sql"]).contains(&format!("{} | NULL", project.name)));
}

#[test]
#[ignore = "requires PostgreSQL (TEST_ROOT_DATABASE_URL)"]
fn watch_reruns_on_change() {
    let project = Project::new("watch");
    fs::remove_file(project.path("migrations/current.sql")).unwrap();
    fs::create_dir(project.path("migrations/current")).unwrap();
    project.write(
        "migrations/current/1-a.sql",
        "create or replace view v as select 1 as x;",
    );
    let command = project
        .command(&["watch"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let _watcher = KillOnDrop(command.unwrap());

    let exists = |name: &str| {
        project.query(
            "",
            &format!("select (to_regclass('{name}') is not null)::text"),
        ) == "true"
    };
    wait_until("first run", || exists("v"));
    // An error must not stop the watcher.
    project.write("migrations/current/2-b.sql", "nonsense;");
    std::thread::sleep(Duration::from_millis(600));
    project.write(
        "migrations/current/2-b.sql",
        "create table if not exists t ();",
    );
    wait_until("rerun", || exists("t"));
    fs::create_dir(project.path("migrations/fixtures")).unwrap();
    project.write("migrations/fixtures/f.sql", "select 1;");
    project.write("migrations/current/2-b.sql", "--!include f.sql");
    std::thread::sleep(Duration::from_millis(600));
    project.write(
        "migrations/fixtures/f.sql",
        "create table if not exists f ();",
    );
    wait_until("fixture change", || exists("f"));
}

#[test]
#[ignore = "requires PostgreSQL (TEST_ROOT_DATABASE_URL)"]
fn no_transaction() {
    let project = Project::new("no_transaction");
    // `vacuum` cannot run inside a transaction.
    let current = "--! Message: Clean up\n\n--! no-transaction\nvacuum pg_class;\n";
    project.write("migrations/current.sql", current);
    project.ok(&["watch", "--once"]);
    project.ok(&["commit"]);
    assert_eq!(project.committed(), ["000001-clean-up.sql"]);

    project.write("migrations/current.sql", "vacuum pg_type;");
    assert!(
        project
            .fails(&["watch", "--once"])
            .contains("transaction block")
    );
}

#[test]
#[ignore = "requires PostgreSQL (TEST_ROOT_DATABASE_URL)"]
fn includes_and_forced_actions() {
    let project = Project::new("includes");
    project.write(
        ".gmrc",
        r#"{ afterCurrent: { _: "command", command: "echo x >> runs.txt" } }"#,
    );
    fs::create_dir_all(project.path("migrations/fixtures/views")).unwrap();
    project.write(
        "migrations/fixtures/views/v.sql",
        "create or replace view v as select 1 as x;\n",
    );
    let current = "--!include views/v.sql\ncomment on view v is 'hi';\n";
    project.write("migrations/current.sql", current);

    project.ok(&["current"]);
    project.ok(&["current"]);
    assert_eq!(project.read("runs.txt").lines().count(), 1);
    project.ok(&["current", "--forceActions"]);
    assert_eq!(project.read("runs.txt").lines().count(), 2);

    project.ok(&["commit"]);
    let committed = project.read("migrations/committed/000001.sql");
    assert!(committed.ends_with(
        "\n\n--! Included views/v.sql\ncreate or replace view v as select 1 as x;\n\
         --! EndIncluded views/v.sql\ncomment on view v is 'hi';\n"
    ));
    project.ok(&["uncommit"]);
    assert_eq!(project.read("migrations/current.sql"), current);
}

/// Every example of the documentation must work, be repeatable, and commit.
#[test]
#[ignore = "requires PostgreSQL (TEST_ROOT_DATABASE_URL)"]
fn documentation_examples() {
    let project = Project::new("docs");
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/src/exemples");
    let mut examples: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    examples.sort();
    assert!(!examples.is_empty());
    for example in &examples {
        fs::copy(example, project.path("migrations/current.sql")).unwrap();
        project.ok(&["current"]);
        // Forget the first run, so that the same contents run again.
        connection::parse(&project.url(""))
            .unwrap()
            .connect()
            .unwrap()
            .batch_execute("delete from graphile_migrate.current")
            .unwrap();
        assert!(!project.ok(&["current"]).contains("unchanged"));
        project.ok(&["commit"]);
    }
    assert_eq!(project.committed().len(), examples.len());
}
