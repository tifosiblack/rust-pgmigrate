use std::path::Path;

use anyhow::Result;
use postgres::{SimpleQueryMessage, SimpleQueryRow};

use super::read_input;
use crate::settings::{Settings, Target};
use crate::{connection, db, includes};

/// Which role and database `run` connects with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Normal,
    /// The root role, on the application database.
    Root,
    /// The root role, on the root database.
    RootDatabase,
}

/// Compiles a SQL file and runs it, printing the rows of a lone statement.
pub fn run(settings: &Settings, target: Target, role: Role, file: Option<&Path>) -> Result<()> {
    let (content, filename) = read_input(file)?;
    let content = includes::expand(&content, &includes::fixtures_folder(settings))?;
    let database = settings.database(target)?;
    let sql = settings.compile(&content, &database.name)?;
    let root = &settings.root_connection_string;
    let url = match role {
        Role::Normal => database.connection_string.clone(),
        Role::Root => connection::with_database(root, &database.name),
        Role::RootDatabase => root.clone(),
    };
    let messages = db::run_sql(&mut db::connect(settings, &url)?, &sql, &filename)?;

    let is_complete = |message: &&_| matches!(message, SimpleQueryMessage::CommandComplete(_));
    if messages.iter().filter(is_complete).count() == 1 {
        let rows: Vec<_> = messages
            .iter()
            .filter_map(|message| match message {
                SimpleQueryMessage::Row(row) => Some(row),
                _ => None,
            })
            .collect();
        print_table(&rows);
    }
    Ok(())
}

fn print_table(rows: &[&SimpleQueryRow]) {
    let Some(first) = rows.first() else {
        return;
    };
    let header = first.columns().iter().map(|c| c.name().to_string());
    let mut lines: Vec<Vec<String>> = vec![header.collect()];
    lines.extend(rows.iter().map(|row| {
        (0..row.len())
            .map(|i| row.get(i).unwrap_or("NULL").to_string())
            .collect()
    }));
    let widths: Vec<usize> = (0..first.len())
        .map(|i| {
            lines
                .iter()
                .map(|l| l[i].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let rule: Vec<_> = widths.iter().map(|width| "-".repeat(*width)).collect();
    lines.insert(1, rule);
    for line in lines {
        let cells: Vec<_> = line
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        println!("{}", cells.join(" | ").trim_end());
    }
}
