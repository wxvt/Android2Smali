use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::core::error::{AppError, AppResult};
use crate::install::artifacts::Artifact;

/// Downloads an artifact to `dest` and verifies its pinned SHA-256 checksum.
pub fn download_verified(artifact: &Artifact, dest: &Path, label: &str) -> AppResult<()> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(120))
        .user_agent(&format!("Android2Smali/{}", env!("CARGO_PKG_VERSION")))
        .build();

    tracing::info!(
        "  Downloading {label} ({:.1} MiB) from {}",
        artifact.size as f64 / (1024.0 * 1024.0),
        artifact.url
    );
    tracing::debug!(
        component = artifact.component,
        version = artifact.version,
        sha256 = artifact.sha256,
        "download started"
    );

    let response = agent.get(artifact.url).call().map_err(|err| {
        AppError::install(format!(
            "failed to download {label} from {}: {err}",
            artifact.url
        ))
    })?;

    let content_length = response
        .header("Content-Length")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(artifact.size);
    let mut reader = response.into_reader();
    let file = File::create(dest).map_err(|err| AppError::io(dest, err))?;
    let mut writer = BufWriter::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    let mut next_percent = 10u64;

    loop {
        let read = reader.read(&mut buffer).map_err(|err| {
            AppError::install(format!("failed to read download for {label}: {err}"))
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        writer
            .write_all(&buffer[..read])
            .map_err(|err| AppError::io(dest, err))?;
        total += read as u64;

        if let Some(percent) = total.saturating_mul(100).checked_div(content_length)
            && percent >= next_percent
        {
            tracing::info!(
                "  Downloading {label}: {}% ({:.1}/{:.1} MiB)",
                percent.min(100),
                total as f64 / (1024.0 * 1024.0),
                content_length as f64 / (1024.0 * 1024.0)
            );
            while next_percent <= percent && next_percent < 100 {
                next_percent += 10;
            }
        }
    }
    writer.flush().map_err(|err| AppError::io(dest, err))?;

    if total != artifact.size {
        let _ = std::fs::remove_file(dest);
        return Err(AppError::install(format!(
            "size mismatch for {label}: expected {} bytes, got {total}",
            artifact.size
        )));
    }

    let actual = to_hex(&hasher.finalize());
    if !actual.eq_ignore_ascii_case(artifact.sha256) {
        let _ = std::fs::remove_file(dest);
        return Err(AppError::install(format!(
            "checksum mismatch for {label}: expected SHA-256 {}, got {actual}",
            artifact.sha256
        )));
    }
    tracing::debug!(
        component = artifact.component,
        version = artifact.version,
        bytes = total,
        sha256 = %actual,
        "download verified"
    );
    Ok(())
}

fn to_hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::to_hex;

    #[test]
    fn hex_encodes_lowercase_bytes() {
        assert_eq!(to_hex(&[0x00, 0x0a, 0xff]), "000aff");
    }
}
