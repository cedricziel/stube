//! `stube-ml healthcheck`: one `GET /readyz`, without a shell, within three seconds.

use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// How long the probe may take.
pub const WITHIN: Duration = Duration::from_secs(3);

/// Whether `/readyz` on `listen` answered 200 within [`WITHIN`].
///
/// # Errors
///
/// [`ProbeError`] naming the address and what failed.
pub async fn probe(listen: &str) -> Result<(), ProbeError> {
    probe_within(listen, WITHIN).await
}

/// [`probe`] with an explicit deadline.
///
/// # Errors
///
/// [`ProbeError`] when the connection, the timeout or the status fails.
pub async fn probe_within(listen: &str, within: Duration) -> Result<(), ProbeError> {
    let attempt = async {
        let mut stream = tokio::net::TcpStream::connect(listen)
            .await
            .map_err(|error| ProbeError::Connect(listen.to_owned(), error.to_string()))?;
        let request =
            format!("GET /readyz HTTP/1.1\r\nHost: {listen}\r\nConnection: close\r\n\r\n");
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|error| ProbeError::Connect(listen.to_owned(), error.to_string()))?;
        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .await
            .map_err(|error| ProbeError::Connect(listen.to_owned(), error.to_string()))?;
        let head = String::from_utf8_lossy(&response);
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|status| status.parse::<u16>().ok())
            .ok_or_else(|| {
                ProbeError::Status(listen.to_owned(), head.chars().take(64).collect())
            })?;
        if status == 200 {
            Ok(())
        } else {
            Err(ProbeError::Status(listen.to_owned(), status.to_string()))
        }
    };
    tokio::time::timeout(within, attempt)
        .await
        .map_err(|_| ProbeError::Timeout(listen.to_owned(), within))?
}

/// Why the healthcheck failed.
#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    /// The connection failed.
    #[error("could not reach {0}: {1}")]
    Connect(String, String),
    /// The status was not 200.
    #[error("{0} answered {1}")]
    Status(String, String),
    /// It took longer than the deadline.
    #[error("{0} did not answer within {1:?}")]
    Timeout(String, Duration),
}
