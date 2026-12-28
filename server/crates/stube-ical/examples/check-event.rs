//! Check a local export without sending it to the server.
use std::io::{self, Read, Write};
use stube_ical::{MAX_BYTES, Resource};

fn main() -> io::Result<()> {
    let mut source = String::new();
    io::stdin()
        .take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut source)?;
    if Resource::parse(&source).is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unsupported calendar. Export one event with its changed days.",
        ));
    }
    writeln!(
        io::stdout(),
        "One supported event. Review its details before sharing."
    )
}
