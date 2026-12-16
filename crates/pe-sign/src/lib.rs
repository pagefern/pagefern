//! Certificate signatures for PDF files.
//!
//! * [`Identity::from_pkcs12`] opens a `.p12` / `.pfx` file (a private key
//!   with its certificate chain, protected by a password).
//! * [`sign`] adds a PAdES baseline signature (`ETSI.CAdES.detached`, CMS
//!   with the ESS signing-certificate-v2 attribute) as an incremental update,
//!   so the bytes of the file before it, and every earlier signature, stay
//!   exactly as they were. The signature can be invisible or show a small
//!   box on a page with the signer's name, the date and the reason.
//! * [`verify`] checks every signature in a file: whether the signed bytes
//!   are unchanged, whether the signature matches the certificate in it, and
//!   whether the file was changed after signing.
//!
//! Everything is pure Rust (RustCrypto and lopdf); nothing goes online. The
//! signer's identity is not checked against a list of trusted authorities:
//! [`SignatureInfo::self_signed`] and the issuer tell the reader whose word
//! the certificate carries.

mod appearance;
mod cmsio;
mod date;
mod identity;
mod pdf;
mod verify;

pub use date::{format_pdf_date, format_readable, now_unix, pdf_date_to_unix};
pub use identity::{Identity, KeyKind};
pub use pdf::{Corner, Placement, SignOptions, sign};
pub use verify::{SignatureInfo, Status, verify};

/// What can go wrong.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the password is wrong, or the file is not a PKCS#12 (.p12 / .pfx) file")]
    BadPassword,
    #[error("the certificate file holds no private key")]
    NoKey,
    #[error("this kind of key can't sign yet: {0}")]
    UnsupportedKey(String),
    #[error("the private key does not match any certificate in the file")]
    KeyMismatch,
    #[error("password-protected PDF files can't be signed yet; save an unlocked copy first")]
    Encrypted,
    #[error("can't read the PDF: {0}")]
    Pdf(String),
    #[error("signing failed: {0}")]
    Crypto(String),
}

impl From<lopdf::Error> for Error {
    fn from(e: lopdf::Error) -> Self {
        Error::Pdf(e.to_string())
    }
}

impl From<der::Error> for Error {
    fn from(e: der::Error) -> Self {
        Error::Crypto(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
