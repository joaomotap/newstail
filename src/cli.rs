use std::{
    ffi::OsString,
    io::{self, IsTerminal},
};

use anyhow::Result;
use clap::Parser;

/// Read RSS and Atom headlines in an interactive terminal.
#[derive(Parser)]
#[command(version, args_conflicts_with_subcommands = true)]
struct Cli {
    /// Override auto-refresh for this session only, in seconds.
    #[arg(long, value_name="SECONDS", value_parser=clap::value_parser!(i64).range(1..))]
    refresh: Option<i64>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Save the auto-refresh interval in seconds.
    Refresh {
        #[arg(value_parser=clap::value_parser!(i64).range(1..))]
        seconds: i64,
    },
    /// Manage highlighted words and phrases.
    #[command(subcommand, visible_alias = "keywords")]
    Keyword(Keyword),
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

#[derive(clap::Subcommand)]
enum Keyword {
    /// Highlight a word or quoted phrase in headlines.
    Add { keyword: String },
    /// Stop highlighting a word or quoted phrase.
    Remove { keyword: String },
    /// Print one keyword or phrase per line.
    List,
}

fn manage(command: Command) -> Result<()> {
    use crate::config::{self, Edit};
    let path = config::path();
    match command {
        Command::Refresh { seconds } => {
            config::apply(&path, Edit::Refresh(seconds))?;
            println!("Auto-refresh set to {seconds} seconds.");
        }
        Command::Keyword(Keyword::Add { keyword }) => {
            config::apply(&path, Edit::AddKeyword(keyword))?;
        }
        Command::Keyword(Keyword::Remove { keyword }) => {
            config::apply(&path, Edit::RemoveKeyword(keyword))?;
        }
        Command::Keyword(Keyword::List) => {
            for keyword in config::load(&path)?.highlight_keywords {
                println!("{keyword}");
            }
        }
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

    crate::runtime::run(&crate::config::path(), cli.refresh.map(|v| v as u64))?;
    Ok(0)
}
