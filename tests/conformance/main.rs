//! Checks that pgmigrate behaves like graphile-migrate.
//!
//! Each scenario runs with both tools, starting from identical folders and
//! databases. After every command, everything that a user could notice is
//! compared: exit code, position of SQL errors, files, tracking tables, and
//! schema of both databases. Log messages are free to differ.
//!
//! See `docs/src/comparaison.md` for how to run this.

mod differences;
mod scenarios;
mod support;
mod text;
mod watch;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::LazyLock;

use regex::Regex;
use support::{Project, Tool};

const BOTH: &[Tool] = &[Tool::Graphile1, Tool::Graphile2];
/// For what is only right in version 1.
const V1: &[Tool] = &[Tool::Graphile1];
/// For what only exists, or is only right, in version 2.
const V2: &[Tool] = &[Tool::Graphile2];

/// Checks that a scenario goes the same way with pgmigrate as with `references`.
fn conforms(name: &str, references: &[Tool], scenario: fn(&mut Run)) {
    let actual = Run::record(name, Tool::Pgmigrate, scenario);
    for &reference in references {
        let expected = Run::record(name, reference, scenario);
        for (actual, expected) in actual.iter().zip(&expected) {
            assert!(
                actual == expected,
                "{name}: differs from {}\n\n=== expected ===\n{expected}\n=== actual ===\n{actual}",
                reference.name()
            );
        }
        assert_eq!(actual.len(), expected.len());
    }
}

/// One tool going through a scenario.
struct Run {
    project: Project,
    /// Runs the next commands. Scenarios may change it to mix tools.
    tool: Tool,
    env: Vec<(String, String)>,
    /// What was observed after each command.
    steps: Vec<String>,
}

impl Run {
    fn new(name: &str, tool: Tool) -> Self {
        Self {
            project: Project::new(name),
            tool,
            env: Vec::new(),
            steps: Vec::new(),
        }
    }

    fn record(name: &str, tool: Tool, scenario: fn(&mut Run)) -> Vec<String> {
        let mut run = Self::new(name, tool);
        scenario(&mut run);
        run.steps
    }

    fn write(&self, path: &str, contents: &str) {
        self.project.write(path, contents);
    }

    fn current(&self, contents: &str) {
        self.write("migrations/current.sql", contents);
    }

    fn remove(&self, path: &str) {
        let path = self.project.dir.path().join(path);
        if path.is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }

    /// Edits a file, which must contain `from`.
    fn edit(&self, path: &str, from: &str, to: &str) {
        let contents = fs::read_to_string(self.project.dir.path().join(path)).unwrap();
        assert!(contents.contains(from), "{from:?} not in {contents:?}");
        self.write(path, &contents.replace(from, to));
    }

    fn sql(&self, sql: &str) {
        self.project.client("").batch_execute(sql).unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = self.project.command(self.tool, args);
        command.envs(self.env.iter().map(|(key, value)| (key, value)));
        command
    }

    /// Runs a command that must exit with `code`, then records the outcome.
    fn run(&mut self, code: i32, args: &[&str]) -> String {
        self.run_with_input(code, args, "")
    }

    fn run_with_input(&mut self, code: i32, args: &[&str], input: &str) -> String {
        let output = output_with_input(&mut self.command(args), input);
        // Checking against a constant too makes sure that a scenario tests what
        // it claims to, instead of both tools failing for an unrelated reason.
        assert_eq!(
            output.status.code(),
            Some(code),
            "{}: {args:?}: {output:#?}",
            self.tool.name()
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();

        let mut step = format!("$ {}\n", args.join(" "));
        // The output of these commands is their result, rather than a log.
        if ["compile", "status"].contains(&args[0]) && code != 1 {
            writeln!(step, "stdout: {stdout}").unwrap();
        }
        // graphile-migrate does not locate the errors of `run`.
        if args[0] != "run"
            && let Some(error) = sql_error(&format!("{stderr}\n{stdout}"))
        {
            writeln!(step, "error: {error}").unwrap();
        }
        step += &self.observe();
        self.steps.push(step);
        stdout
    }

    /// Describes the files and databases.
    fn observe(&self) -> String {
        let mut files = BTreeMap::new();
        let root = self.project.dir.path();
        read_files(&root.join("migrations"), &mut files);
        read_files(&root.join("out"), &mut files);
        let mut state = String::new();
        for (path, contents) in files {
            let name = path.strip_prefix(&root.display().to_string()).unwrap();
            writeln!(state, "file {name}: {contents:?}").unwrap();
        }
        for suffix in ["", "_shadow"] {
            state += &self.observe_database(suffix);
        }
        state
    }

    fn observe_database(&self, suffix: &str) -> String {
        let name = format!("{}{suffix}", self.project.database);
        let database = self
            .project
            .root()
            .query_opt(
                "select format('owner=%s acl=%s', datdba::regrole, datacl)
                 from pg_database where datname = $1",
                &[&name],
            )
            .unwrap();
        let Some(database) = database else {
            return format!("database{suffix}: missing\n");
        };
        let mut state = format!("database{suffix}: {}\n", database.get::<_, String>(0));
        let mut client = self.project.client(suffix);
        let mut add = |label: &str, sql: &str| {
            for row in client.query(sql, &[]).unwrap() {
                writeln!(state, "  {label} {}", row.get::<_, String>(0)).unwrap();
            }
        };
        add(
            "column",
            "select format('%s.%s.%s %s %s %s', n.nspname, c.relname, a.attname,
                format_type(a.atttypid, a.atttypmod), a.attnotnull, c.relkind)
             from pg_class c join pg_namespace n on n.oid = c.relnamespace
             left join pg_attribute a on a.attrelid = c.oid and a.attnum > 0
             where n.nspname not in ('pg_catalog', 'information_schema')
               and n.nspname !~ '^pg_' order by n.nspname, c.relname, a.attnum",
        );
        add(
            "constraint",
            "select format('%s %s', conrelid::regclass, pg_get_constraintdef(oid))
             from pg_constraint where conrelid <> 0 and connamespace <> 'pg_catalog'::regnamespace
             order by 1",
        );
        add(
            "function",
            "select pg_get_functiondef(oid) from pg_proc
             where pronamespace = 'public'::regnamespace order by 1",
        );
        let has = |table: &str| -> bool {
            let sql = "select to_regclass($1) is not null";
            self.project
                .client(suffix)
                .query_one(sql, &[&table])
                .unwrap()
                .get(0)
        };
        if has("graphile_migrate.current") {
            add(
                "migration",
                "select format('%s %s %s', filename, hash, previous_hash)
                 from graphile_migrate.migrations order by filename",
            );
            add(
                "current",
                "select format('%s %L', filename, content) from graphile_migrate.current",
            );
        }
        // Scenarios insert into this table to reveal how often SQL is run.
        if has("public.runs") {
            add(
                "run",
                "select format('%s x%s', what, count(*)) from public.runs group by what order by what",
            );
        }
        state
    }
}

/// Position and code of the first SQL error in a command's output.
fn sql_error(output: &str) -> Option<String> {
    static ERROR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)at (line \d+, column \d+ of \S+?):?\n.*?\| ([0-9A-Z]{5}): ([^\n]*)")
            .unwrap()
    });
    let found = ERROR.captures(output)?;
    Some(format!("{} {} {}", &found[1], &found[2], &found[3]))
}

fn read_files(folder: &Path, files: &mut BTreeMap<String, String>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.insert(format!("{}/", path.display()), String::new());
            read_files(&path, files);
        } else {
            let mode = if fs::metadata(&path).unwrap().permissions().readonly() {
                "read-only "
            } else {
                ""
            };
            let contents = fs::read_to_string(&path).unwrap();
            files.insert(path.display().to_string(), format!("{mode}{contents}"));
        }
    }
}

/// Runs a command to completion, with some text as its standard input.
fn output_with_input(command: &mut Command, input: &str) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_string();
    // From another thread, as the output has to be read at the same time.
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().unwrap();
    let _ = writer.join().unwrap();
    output
}
