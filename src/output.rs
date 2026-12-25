use std::fmt::Display;
use std::io::{self, ErrorKind, Write};
use std::process::exit;

/// Prints a line, without its colors when they're not wanted.
/// Stops quietly when nobody reads on, as with `| head`, so only use it when
/// the work is done.
pub fn say(line: impl Display) {
    if let Err(error) = writeln!(anstream::stdout(), "{line}") {
        if error.kind() == ErrorKind::BrokenPipe {
            exit(0);
        }
        eprintln!("snag: could not print: {error}");
        exit(1);
    }
}

/// Nothing when the output goes to a file or another program.
pub fn terminal_width() -> Option<usize> {
    let (width, _) = terminal_size::terminal_size_of(io::stdout())?;
    Some(width.0.into())
}
