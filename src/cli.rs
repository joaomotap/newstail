use std::{
    ffi::OsString,
    io::{self, IsTerminal},
};

use anyhow::Result;
use clap::Parser;

/// Read RSS and Atom headlines in an interactive terminal.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Create the default configuration if missing and print its path.
    Config,
    /// List numbered feeds.
    List,
    /// Subscribe to a feed.
    Add {
        url: String,
        #[arg(long)]
        name: Option<String>,
    },
    /// Remove a feed by its number from list.
    Remove { number: usize },
}

fn manage(command: Command) -> Result<()> {
    use crate::config::{self, Edit};
    let path = config::path();
    match command {
        Command::Config => {
            config::apply(&path, Edit::Init)?;
            println!("{}", path.display());
        }
        Command::List => {
            for (i, feed) in config::load(&path)?.feeds.iter().enumerate() {
                println!("{}. {} {}", i + 1, feed.name, feed.url);
            }
        }
        Command::Add { url, name } => {
            config::apply(&path, Edit::Add { url, name })?;
        }
        Command::Remove { number } => {
            config::apply(&path, Edit::Remove(number))?;
        }
    }
    Ok(())
}

pub fn run(args: Vec<OsString>) -> Result<u8> {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(message) => {
            message.print()?;
            return Ok(message.exit_code() as u8);
        }
    };

    if let Some(command) = cli.command {
        manage(command)?;
        return Ok(0);
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        eprintln!(
            "Run newstail in a terminal without pipes or redirection. Try newstail --help for usage."
        );
        return Ok(2);
    }

    crate::runtime::run(&crate::config::path())?;
    Ok(0)
}
