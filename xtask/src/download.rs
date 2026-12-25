//! Downloads whose content is known beforehand by its SHA-256.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::ensure;
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Leaves in `path` the file of this address, of `limit` bytes at most, unless it is already there.
pub fn download(url: &str, sha256: &str, limit: u64, path: &Path) -> anyhow::Result<()> {
    if File::open(path).is_ok_and(|file| digest(file).is_ok_and(|found| found == sha256)) {
        return Ok(());
    }
    // Certificates are checked against those that Windows trusts.
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(tls)
        .user_agent("fixtures")
        .timeout_connect(Some(Duration::from_secs(60)))
        .timeout_global(Some(Duration::from_secs(20 * 60)))
        .build()
        .new_agent();
    let mut answer = agent.get(url).call()?;
    let mut body = answer.body_mut().with_config().limit(limit).reader();

    // Under another name until it is known to be the right one.
    let part = path.with_added_extension("part");
    let mut file = BufWriter::new(File::create(&part)?);
    io::copy(&mut body, &mut file)?;
    file.flush()?;
    drop(file);
    let received = digest(File::open(&part)?)?;
    if received != sha256 {
        fs::remove_file(&part)?;
    }
    ensure!(
        received == sha256,
        "its SHA-256 is {received} and not the one of the manifest"
    );
    fs::rename(part, path)?;
    Ok(())
}

/// The SHA-256 of all that is read, as text.
pub fn digest(content: impl Read) -> io::Result<String> {
    let mut content = BufReader::with_capacity(1 << 20, content);
    let mut hash = Sha256::new();
    let mut block = vec![0; 1 << 20];
    loop {
        let read = content.read(&mut block)?;
        if read == 0 {
            break;
        }
        hash.update(&block[..read]);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}
