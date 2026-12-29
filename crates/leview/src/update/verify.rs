//! Whether an installer is the one that the maintainer signed for a version (decision 0013). Nothing else decides that it can
//! run.

use std::fmt;
use std::io::{ErrorKind, Read};

use leview_core::update::Version;
use minisign_verify::{PublicKey, Signature};

/// Why an installer is not accepted. It is for the trace only.
#[derive(Debug)]
pub enum Refusal {
    /// This Leview was built without the key of the maintainer.
    NoKey,
    /// It is not newer than the one that runs.
    NotNewer,
    /// What the signature says that it is for.
    AnotherVersion(String),
    Signature(minisign_verify::Error),
    Unreadable(std::io::Error),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKey => write!(f, "there is no key to check it with"),
            Self::NotNewer => write!(f, "it is not newer"),
            Self::AnotherVersion(comment) => write!(f, "it is signed as {comment:?}"),
            Self::Signature(error) => error.fmt(f),
            Self::Unreadable(error) => error.fmt(f),
        }
    }
}

impl From<minisign_verify::Error> for Refusal {
    fn from(error: minisign_verify::Error) -> Self {
        Self::Signature(error)
    }
}

/// What the installer of a version has to be.
pub struct Expected {
    key: PublicKey,
    signature: Signature,
}

impl Expected {
    /// `key` is the public one, and `signature` the text of the `.minisig` file. What it says of itself is looked at here, so
    /// that nobody downloads in vain what would be refused, but it is not known to be true until [`Self::check`].
    pub fn new(
        key: Option<&str>,
        signature: &str,
        version: Version,
        current: Version,
    ) -> Result<Self, Refusal> {
        let key = PublicKey::from_base64(key.ok_or(Refusal::NoKey)?)?;
        if version <= current {
            return Err(Refusal::NotNewer);
        }
        let signature = Signature::decode(signature)?;
        let comment = signature.trusted_comment();
        if comment != version.trusted_comment() {
            return Err(Refusal::AnotherVersion(comment.chars().take(100).collect()));
        }
        // It says so if it was signed with another key.
        key.verify_stream(&signature)?;
        Ok(Self { key, signature })
    }

    /// Reads the whole installer and checks that it, and the comment with its version, were signed with the key.
    pub fn check(&self, mut installer: impl Read) -> Result<(), Refusal> {
        let mut verifier = self.key.verify_stream(&self.signature)?;
        let mut block = vec![0; 1 << 20];
        loop {
            match installer.read(&mut block) {
                Ok(0) => break,
                Ok(read) => verifier.update(&block[..read]),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(Refusal::Unreadable(error)),
            }
        }
        Ok(verifier.finalize()?)
    }
}

#[cfg(test)]
pub mod testing {
    use minisign::{KeyAlgorithm, KeyPair};

    /// A key that is made for one test and signs nothing real.
    pub struct Signer(KeyPair);

    impl Signer {
        pub fn new(algorithm: KeyAlgorithm) -> Self {
            Self(KeyPair::generate_unencrypted_keypair(algorithm).unwrap())
        }

        pub fn public(&self) -> String {
            self.0.pk.to_base64()
        }

        pub fn sign(&self, installer: &[u8], comment: &str) -> String {
            minisign::sign(None, &self.0.sk, installer, Some(comment), None)
                .unwrap()
                .into_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use minisign::KeyAlgorithm;

    use super::testing::Signer;
    use super::*;

    const INSTALLER: &[u8] = b"MZ an installer";

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    /// What is said of an installer that is offered as 0.1.1 to a Leview 0.1.0.
    fn judge(key: &str, signature: &str, installer: &[u8]) -> Result<(), Refusal> {
        let [new, current] = ["0.1.1", "0.1.0"].map(version);
        Expected::new(Some(key), signature, new, current)?.check(installer)
    }

    /// The other kind of key that the maintainer can make, which is slow in a build for tests.
    #[test]
    fn a_key_of_the_new_kind_works_too() {
        let signer = Signer::new(KeyAlgorithm::SlhDsa);
        let signature = signer.sign(INSTALLER, "leview 0.1.1 x64");
        judge(&signer.public(), &signature, INSTALLER).unwrap();
        assert!(judge(&signer.public(), &signature, &INSTALLER[1..]).is_err());
    }

    /// P19/AC-2.
    #[test]
    fn only_the_signed_installer_of_that_version_is_accepted() {
        let signer = Signer::new(KeyAlgorithm::Ed25519);
        let key = signer.public();
        let signature = signer.sign(INSTALLER, "leview 0.1.1 x64");
        judge(&key, &signature, INSTALLER).unwrap();

        for place in 0..INSTALLER.len() {
            let mut changed = INSTALLER.to_vec();
            changed[place] ^= 1;
            assert!(judge(&key, &signature, &changed).is_err(), "{place}");
        }
        assert!(judge(&key, &signature, &INSTALLER[1..]).is_err());
        assert!(judge(&key, &signature, b"").is_err());

        for comment in [
            "leview 0.1.0 x64",
            "leview 0.0.9 x64",
            "leview 0.1.1 arm64",
            "Leview 0.1.1 x64",
            "leview 0.1.1 x64 ",
            "leview 0.1.10 x64",
        ] {
            let other = signer.sign(INSTALLER, comment);
            assert!(
                matches!(
                    judge(&key, &other, INSTALLER),
                    Err(Refusal::AnotherVersion(_))
                ),
                "{comment}"
            );
            // Neither if somebody writes the right one over it.
            let forged = other.replace(comment, "leview 0.1.1 x64");
            assert!(judge(&key, &forged, INSTALLER).is_err(), "{comment}");
        }

        let stranger = Signer::new(KeyAlgorithm::Ed25519).sign(INSTALLER, "leview 0.1.1 x64");
        assert!(judge(&key, &stranger, INSTALLER).is_err());
        for text in ["", "RWQ", "a\nb\nc\nd", &signature[..signature.len() / 2]] {
            assert!(judge(&key, text, INSTALLER).is_err());
        }
    }

    #[test]
    fn a_version_that_is_not_newer_is_refused_although_it_is_signed() {
        let signer = Signer::new(KeyAlgorithm::Ed25519);
        for old in ["0.1.0", "0.0.9"] {
            let signature = signer.sign(INSTALLER, &version(old).trusted_comment());
            let refused = Expected::new(
                Some(&signer.public()),
                &signature,
                version(old),
                version("0.1.0"),
            );
            assert!(matches!(refused, Err(Refusal::NotNewer)), "{old}");
        }
    }

    /// Without the key of the maintainer, nothing is accepted.
    #[test]
    fn without_a_key_nothing_is_accepted() {
        let signer = Signer::new(KeyAlgorithm::Ed25519);
        let signature = signer.sign(INSTALLER, "leview 0.1.1 x64");
        let [new, current] = ["0.1.1", "0.1.0"].map(version);
        let refused = Expected::new(None, &signature, new, current);
        assert!(matches!(refused, Err(Refusal::NoKey)));
        for wrong in ["", "the key goes here", "RWQ"] {
            assert!(Expected::new(Some(wrong), &signature, new, current).is_err());
        }
    }

    /// The one that is written in the program, once there is one, is a key.
    #[test]
    fn the_key_of_the_program_can_be_read() {
        if let Some(key) = leview_core::update::PUBLIC_KEY {
            PublicKey::from_base64(key).unwrap();
        }
    }
}
