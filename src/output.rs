use std::fmt::Display;
use std::io::{self, ErrorKind, Write};
use std::process::exit;

/// Prints a line. Stops quietly when nobody reads on, as with `| head`, so
/// only use it when the work is done.
pub fn say(line: impl Display) {
    if let Err(error) = writeln!(io::stdout(), "{line}") {
        if error.kind() == ErrorKind::BrokenPipe {
            exit(0);
        }
        eprintln!("snag: could not print: {error}");
        exit(1);
    }
}
