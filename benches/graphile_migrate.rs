//! Compares the speed of pgmigrate and graphile-migrate, as felt by a user:
//! whole commands are timed, from start to exit, on a real database.
//!
//! Prints Markdown tables. See `docs/src/comparaison.md` for how to run this.
//! BENCH_RUNS changes the number of measures of each command.

#[path = "../tests/conformance/support.rs"]
mod support;

use std::env;
use std::fs;
use std::process::{Child, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use pgmigrate::migration::{Headers, serialize};
use pgmigrate::sql::calculate_hash;
use postgres::Client;
use support::{Project, Tool};

const TOOLS: [Tool; 3] = [Tool::Pgmigrate, Tool::Graphile1, Tool::Graphile2];

fn main() {
    let runs = env::var("BENCH_RUNS").map_or(10, |runs| runs.parse().unwrap());
    println!("Median of {runs} runs (minimum to maximum), in milliseconds.\n");
    print_header("Command");

    let project = Project::new("bench");
    write_committed(&project, 100);
    bench(
        &project,
        runs,
        "`status --skipDatabase`",
        &["status", "--skipDatabase"],
        |_| {},
    );
    bench(
        &project,
        runs,
        "`migrate`, 100 migrations to run",
        &["migrate"],
        |_| {
            project.recreate_database("");
        },
    );
    bench(
        &project,
        runs,
        "`migrate`, nothing to run out of 100",
        &["migrate"],
        |_| {},
    );

    project.write("migrations/current.sql", &view(0));
    let current = &["watch", "--once"];
    bench(&project, runs, "`watch --once`, changed", current, |run| {
        project.write("migrations/current.sql", &view(run));
    });
    bench(&project, runs, "`watch --once`, unchanged", current, |_| {});
    bench(
        &project,
        runs,
        "`commit`, after 100 others",
        &["commit"],
        |run| {
            // Undo the previous commit.
            write_committed(&project, 100);
            project
                .client("")
                .batch_execute("delete from graphile_migrate.migrations where filename > '000101'")
                .unwrap();
            project.write("migrations/current.sql", &view(run));
        },
    );

    write_committed(&project, 1000);
    project.recreate_database("");
    bench(
        &project,
        runs,
        "`migrate`, nothing to run out of 1000",
        &["migrate"],
        |_| {},
    );

    println!();
    print_header("While `watch` is running");
    let watchers = TOOLS.map(|tool| measure_watch(tool, runs));
    print_row(
        "From saving to the database being changed (ms)",
        watchers.each_ref().map(|(times, _)| summary(times)),
    );
    print_row(
        "Memory (MB)",
        watchers.map(|(_, memory)| memory.map_or("?".into(), |memory| format!("{memory:.0}"))),
    );
}

fn print_header(title: &str) {
    println!("| {title} | {} |", TOOLS.map(Tool::name).join(" | "));
    println!("| --- | ---: | ---: | ---: |");
}

fn print_row(title: &str, cells: [String; 3]) {
    println!("| {title} | {} |", cells.join(" | "));
}

fn view(version: usize) -> String {
    format!("create or replace view bench as select {version} as version;\n")
}

/// Replaces the committed migrations with `count` small ones.
fn write_committed(project: &Project, count: usize) {
    let folder = project.dir.path().join("migrations/committed");
    fs::remove_dir_all(&folder).unwrap();
    fs::create_dir(&folder).unwrap();
    let mut previous: Option<String> = None;
    for i in 1..=count {
        let body = format!(
            "create table table_{i} (\n  id int primary key generated always as identity,\n  \
             name text not null,\n  created_at timestamptz not null default now()\n);\n\
             create index on table_{i} (name);\n\
             comment on table table_{i} is 'Table number {i}';\n"
        );
        let hash = calculate_hash(&body, previous.as_deref());
        let headers = Headers(vec![
            ("Previous".into(), Some(previous.unwrap_or("-".into()))),
            ("Hash".into(), Some(hash.clone())),
        ]);
        fs::write(
            folder.join(format!("{i:06}.sql")),
            serialize(&body, &headers),
        )
        .unwrap();
        previous = Some(hash);
    }
}

/// Times a command with every tool. `prepare` runs before each measure, and is
/// given a number that is different each time.
fn bench(project: &Project, runs: usize, title: &str, args: &[&str], prepare: impl Fn(usize)) {
    let mut times = [const { Vec::new() }; 3];
    // The first round only warms up the caches.
    for run in 0..=runs {
        // Alternating makes any slowdown of the machine affect all tools.
        for turn in 0..TOOLS.len() {
            let index = (run + turn) % TOOLS.len();
            prepare(1 + run * TOOLS.len() + turn);
            let mut command = project.command(TOOLS[index], args);
            let start = Instant::now();
            let output = command.output().unwrap();
            let elapsed = start.elapsed();
            assert!(output.status.success(), "{title}: {output:#?}");
            if run > 0 {
                times[index].push(elapsed);
            }
        }
    }
    print_row(title, times.map(|times| summary(&times)));
}

fn summary(times: &[Duration]) -> String {
    let mut times: Vec<_> = times
        .iter()
        .map(|time| time.as_secs_f64() * 1000.0)
        .collect();
    times.sort_by(f64::total_cmp);
    format!(
        "{:.0} ({:.0} to {:.0})",
        times[times.len() / 2],
        times[0],
        times[times.len() - 1]
    )
}

struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Delays between saving a file and the change being visible in the database,
/// and the peak memory in megabytes.
fn measure_watch(tool: Tool, runs: usize) -> (Vec<Duration>, Option<f64>) {
    let project = Project::new("bench_watch");
    project.write("migrations/current.sql", &view(0));
    let watcher = project
        .command(tool, &["watch"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let watcher = KillOnDrop(watcher);
    let mut client = project.client("");
    wait_for_version(&mut client, 0);

    let times = (1..=runs)
        .map(|run| {
            // Files are polled: vary the moment, so as to cover the whole interval.
            thread::sleep(Duration::from_millis(500 + (run as u64 * 37) % 100));
            project.write("migrations/current.sql", &view(run));
            let start = Instant::now();
            wait_for_version(&mut client, run);
            start.elapsed()
        })
        .collect();
    (times, peak_memory(watcher.0.id()))
}

fn wait_for_version(client: &mut Client, version: usize) {
    let start = Instant::now();
    loop {
        // Fails until the view exists.
        let current = client.query_one("select version from bench", &[]);
        if current.is_ok_and(|row| row.get::<_, i32>(0) == version as i32) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "timed out");
        thread::sleep(Duration::from_millis(2));
    }
}

/// Only available on Linux.
fn peak_memory(pid: u32) -> Option<f64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
    let kilobytes: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kilobytes / 1024.0)
}
