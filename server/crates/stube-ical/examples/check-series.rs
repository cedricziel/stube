//! Check a local export without sending it to the server.
use std::io::{self, Read, Write};
use stube_ical::{MAX_BYTES, Series};

fn main() -> io::Result<()> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if Series::parse(&bytes).is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unsupported calendar. Export one timed weekly series with its time zone.",
        ));
    }
    writeln!(
        io::stdout(),
        "One supported series. Review the event details before sharing."
    )
}
