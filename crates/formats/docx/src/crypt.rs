//! Word documents that open only with a password: the encryption of every Office package, which
//! `kition-office-core` reads and writes, with the errors of this crate.

use kition_office_core::encryption::{self, EncryptionError};

pub use kition_office_core::encryption::{DEFAULT_SPIN_COUNT, MAX_PASSWORD_CHARS, is_encrypted};

use crate::DocxError;

impl From<EncryptionError> for DocxError {
    fn from(error: EncryptionError) -> Self {
        match error {
            EncryptionError::PasswordRequired => Self::PasswordRequired,
            EncryptionError::WrongPassword => Self::WrongPassword,
            EncryptionError::Limit(what) => Self::Limit(what),
            EncryptionError::Unreadable(why) => Self::Encryption(why),
        }
    }
}

/// The zip package inside an encrypted Word document. Without a password (`None`) this says
/// [`DocxError::PasswordRequired`] once it knows the file is one it can decrypt; a password that
/// doesn't fit gives [`DocxError::WrongPassword`].
pub fn decrypt(bytes: &[u8], password: Option<&str>) -> Result<Vec<u8>, DocxError> {
    Ok(encryption::decrypt(bytes, password)?)
}

/// `package` (a zip) as a file that opens only with `password`.
pub fn encrypt(package: &[u8], password: &str) -> Result<Vec<u8>, DocxError> {
    Ok(encryption::encrypt(package, password)?)
}

/// [`encrypt`] with a chosen spin count (how often the password is hashed).
pub fn encrypt_with_spin_count(package: &[u8], password: &str, spin_count: u32) -> Result<Vec<u8>, DocxError> {
    Ok(encryption::encrypt_with_spin_count(package, password, spin_count)?)
}

/// Is `password` one a document can be saved with (not empty, not over [`MAX_PASSWORD_CHARS`])?
pub fn check_password(password: &str) -> Result<(), DocxError> {
    Ok(encryption::check_password(password)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_with_a_password() {
        let mut doc = kition_doc_doc::Document::from_text("Top secret plans\nSecond paragraph");
        doc.properties.title = "Secret".into();
        let pkg = crate::write(&doc).unwrap();
        let enc = encrypt_with_spin_count(&pkg, "pässwörd 🔑", 16).unwrap();
        assert!(is_encrypted(&enc) && !is_encrypted(&pkg));
        assert_eq!(decrypt(&enc, Some("pässwörd 🔑")).unwrap(), pkg);
        let doc = crate::read_with_password(&enc, Some("pässwörd 🔑")).unwrap();
        assert!(doc.plain_text(kition_doc_doc::StoryRef::Body).contains("Top secret plans"));
        assert_eq!(doc.properties.title, "Secret");
        // Without a password, or with the wrong one, it says so instead of opening blank.
        assert_eq!(crate::read(&enc), Err(DocxError::PasswordRequired));
        assert_eq!(crate::read_with_password(&enc, None), Err(DocxError::PasswordRequired));
        assert_eq!(decrypt(&enc, Some("Pässwörd 🔑")), Err(DocxError::WrongPassword));
        assert!(encrypt(&pkg, "").is_err());
        assert!(encrypt(&pkg, &"x".repeat(MAX_PASSWORD_CHARS + 1)).is_err());
        // Cut short, it is refused, unless only room left over at its end is gone.
        for n in (0..enc.len()).step_by(311) {
            match crate::read_with_password(&enc[..n], Some("pässwörd 🔑")) {
                Ok(whole) => assert!(whole == doc && n > enc.len() / 2, "cut at {n} of {}", enc.len()),
                Err(error) => assert_ne!(error, DocxError::WrongPassword, "cut at {n}"),
            }
        }
    }
}
