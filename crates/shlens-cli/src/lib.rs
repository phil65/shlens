//! The `shlens` command line: a library so the Python package can run the same CLI.

use std::io::Read;

use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(
    name = "shlens",
    version,
    about = "See what a shell command does before it runs"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Explain a shell command (reads stdin when the command is `-` or missing).
    Explain {
        /// The command to explain.
        command: Option<String>,
        /// What to print.
        #[arg(long, short, value_enum, default_value_t = Format::Tree)]
        format: Format,
        /// The directory the command starts in (resolves paths in `files`).
        #[arg(long)]
        cwd: Option<String>,
        /// The layout of the Mermaid flowchart (with `-f mermaid`).
        #[arg(long, value_enum, default_value_t = Direction::Td)]
        direction: Direction,
    },
    /// Print the JSON Schema of the flow and its views.
    Schema,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    /// Indented text tree.
    Tree,
    /// One line.
    Summary,
    /// The full flow tree as JSON.
    Json,
    /// The steps as JSON.
    Steps,
    /// The data-flow graph as JSON.
    Graph,
    /// Files read, written and deleted as JSON.
    Files,
    /// A Mermaid flowchart.
    Mermaid,
}

#[derive(Clone, Copy, ValueEnum)]
enum Direction {
    /// Top to bottom.
    Td,
    /// Left to right.
    Lr,
}

/// Runs the CLI with `args` (including the program name); returns the exit code.
pub fn main_from_args<I, T>(args: I) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return e.exit_code();
        }
    };
    match cli.command {
        Cmd::Schema => {
            println!("{}", pretty(&shlens::schema()));
            0
        }
        Cmd::Explain {
            command,
            format,
            cwd,
            direction,
        } => {
            let source = match command.as_deref() {
                Some("-") | None => {
                    let mut s = String::new();
                    if std::io::stdin().read_to_string(&mut s).is_err() {
                        eprintln!("shlens: could not read stdin");
                        return 2;
                    }
                    s
                }
                Some(c) => c.to_string(),
            };
            let flow = shlens::parse_with(source.trim_end_matches('\n'), cwd.as_deref());
            let out = match format {
                Format::Tree => flow.render().trim_end().to_string(),
                Format::Summary => flow.summary(),
                Format::Json => pretty(&flow),
                Format::Steps => pretty(&flow.steps()),
                Format::Graph => pretty(&flow.graph()),
                Format::Files => pretty(&flow.files()),
                Format::Mermaid => {
                    let direction = match direction {
                        Direction::Td => shlens::Direction::TopDown,
                        Direction::Lr => shlens::Direction::LeftRight,
                    };
                    flow.mermaid_with(direction).trim_end().to_string()
                }
            };
            println!("{out}");
            0
        }
    }
}

fn pretty<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string_pretty(v).expect("serialisable")
}
