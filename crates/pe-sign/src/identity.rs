//! A signing identity from a PKCS#12 file: the private key, its certificate
//! and the rest of the chain.

use crate::{Error, Result};
use const_oid::ObjectIdentifier;
use der::{Decode, Encode};
use spki::AlgorithmIdentifierOwned;
use x509_cert::Certificate;

pub(crate) const RSA_ENCRYPTION: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
pub(crate) const EC_PUBLIC_KEY: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
pub(crate) const SECP256R1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");
pub(crate) const SECP384R1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.132.0.34");
pub(crate) const SHA256_WITH_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
pub(crate) const ECDSA_WITH_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.2");
pub(crate) const ECDSA_WITH_SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.3");
pub(crate) const SHA1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.14.3.2.26");
pub(crate) const SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
pub(crate) const SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.2");
pub(crate) const SHA512: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.3");

/// The kind of key in an [`Identity`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Rsa,
    P256,
    P384,
}

enum Key {
    Rsa(Box<rsa::RsaPrivateKey>),
    P256(p256::ecdsa::SigningKey),
    P384(p384::ecdsa::SigningKey),
}

/// A private key with its certificate chain, ready to sign.
pub struct Identity {
    key: Key,
    /// The signer's certificate, DER.
    pub(crate) cert: Vec<u8>,
    /// The other certificates of the chain, DER, in the file's order.
    pub(crate) chain: Vec<Vec<u8>>,
    /// The common name of the signer, or the whole subject.
    pub name: String,
    /// The common name of the issuer, or its whole name.
    pub issuer: String,
    /// When the certificate stops being valid, seconds since 1970.
    pub not_after: i64,
    /// When it starts being valid, seconds since 1970.
    pub not_before: i64,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity").field("name", &self.name).field("issuer", &self.issuer).field("kind", &self.kind()).finish()
    }
}

/// The common name in `name`, or the whole name when it has none.
pub(crate) fn common_name(name: &x509_cert::name::Name) -> String {
    let cn = ObjectIdentifier::new_unwrap("2.5.4.3");
    for rdn in name.0.iter() {
        for atv in rdn.0.iter() {
            if atv.oid == cn {
                if let Ok(s) = atv.value.decode_as::<der::asn1::Utf8StringRef>() {
                    return s.to_string();
                }
                if let Ok(s) = atv.value.decode_as::<der::asn1::PrintableStringRef>() {
                    return s.to_string();
                }
                if let Ok(s) = atv.value.decode_as::<der::asn1::Ia5StringRef>() {
                    return s.to_string();
                }
                if let Ok(s) = atv.value.decode_as::<der::asn1::TeletexStringRef>() {
                    return s.to_string();
                }
                if let Ok(s) = atv.value.decode_as::<der::asn1::BmpString>() {
                    return s.to_string();
                }
            }
        }
    }
    name.to_string()
}

impl Identity {
    /// Opens a PKCS#12 (`.p12` / `.pfx`) file. Keys may be RSA, or ECDSA on
    /// P-256 or P-384; the file may use the modern (AES) or the older
    /// (3DES / RC2) encryption.
    pub fn from_pkcs12(data: &[u8], password: &str) -> Result<Identity> {
        let store = p12_keystore::KeyStore::from_pkcs12(data, password).map_err(|_| Error::BadPassword)?;
        let (_, chain) = store.private_key_chain().ok_or(Error::NoKey)?;
        let certs: Vec<Vec<u8>> = chain.chain().iter().map(|c| c.as_der().to_vec()).collect();
        Self::from_parts(chain.key(), &certs)
    }

    /// A key and its certificates from PEM text: one unencrypted
    /// `PRIVATE KEY` block and one or more `CERTIFICATE` blocks, in one file
    /// or in several joined together.
    pub fn from_pem(text: &str) -> Result<Identity> {
        let mut key = None;
        let mut certs = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find("-----BEGIN ") {
            let block = &rest[start..];
            let Some(end_at) = block.find("-----END ") else { break };
            let close = block[end_at + 9..].find("-----").map(|i| end_at + 9 + i + 5).unwrap_or(block.len());
            let (label, der) = pem_rfc7468::decode_vec(&block.as_bytes()[..close]).map_err(|e| Error::Crypto(format!("a PEM block can't be read: {e}")))?;
            match label {
                "PRIVATE KEY" => key = Some(der),
                "CERTIFICATE" => certs.push(der),
                "ENCRYPTED PRIVATE KEY" => return Err(Error::UnsupportedKey("the PEM key is encrypted; use a .p12 file with a password instead".into())),
                "RSA PRIVATE KEY" | "EC PRIVATE KEY" => {
                    return Err(Error::UnsupportedKey(format!("{label} PEM; convert it with: openssl pkcs8 -topk8 -nocrypt -in key.pem -out key-pkcs8.pem")));
                }
                _ => {}
            }
            rest = &block[close..];
        }
        let key = key.ok_or(Error::NoKey)?;
        if certs.is_empty() {
            return Err(Error::Crypto("the PEM text has no CERTIFICATE block".into()));
        }
        Identity::from_parts(&key, &certs)
    }

    /// A key (PKCS#8 DER) with its certificates (DER, the signer's among
    /// them).
    pub fn from_parts(pkcs8: &[u8], certs: &[Vec<u8>]) -> Result<Identity> {
        let info = pkcs8::PrivateKeyInfo::from_der(pkcs8).map_err(|e| Error::UnsupportedKey(e.to_string()))?;
        let (key, public) = if info.algorithm.oid == RSA_ENCRYPTION {
            use rsa::pkcs8::DecodePrivateKey;
            let k = rsa::RsaPrivateKey::from_pkcs8_der(pkcs8).map_err(|e| Error::UnsupportedKey(e.to_string()))?;
            let public = {
                use rsa::pkcs8::EncodePublicKey;
                rsa::RsaPublicKey::from(&k).to_public_key_der().map_err(|e| Error::Crypto(e.to_string()))?
            };
            (Key::Rsa(Box::new(k)), public.as_bytes().to_vec())
        } else if info.algorithm.oid == EC_PUBLIC_KEY {
            let curve = info.algorithm.parameters.and_then(|p| p.decode_as::<ObjectIdentifier>().ok());
            use p256::pkcs8::{DecodePrivateKey, EncodePublicKey};
            match curve {
                Some(c) if c == SECP256R1 => {
                    let k = p256::SecretKey::from_pkcs8_der(pkcs8).map_err(|e| Error::UnsupportedKey(e.to_string()))?;
                    let public = k.public_key().to_public_key_der().map_err(|e| Error::Crypto(e.to_string()))?;
                    (Key::P256(p256::ecdsa::SigningKey::from(k)), public.as_bytes().to_vec())
                }
                Some(c) if c == SECP384R1 => {
                    let k = p384::SecretKey::from_pkcs8_der(pkcs8).map_err(|e| Error::UnsupportedKey(e.to_string()))?;
                    let public = k.public_key().to_public_key_der().map_err(|e| Error::Crypto(e.to_string()))?;
                    (Key::P384(p384::ecdsa::SigningKey::from(k)), public.as_bytes().to_vec())
                }
                other => return Err(Error::UnsupportedKey(format!("elliptic curve {}", other.map(|o| o.to_string()).unwrap_or_default()))),
            }
        } else {
            return Err(Error::UnsupportedKey(info.algorithm.oid.to_string()));
        };
        let public = spki::SubjectPublicKeyInfoRef::from_der(&public).map_err(|e| Error::Crypto(e.to_string()))?;
        let mut mine = None;
        let mut rest = Vec::new();
        for der in certs {
            let Ok(cert) = Certificate::from_der(der) else { continue };
            let spki = &cert.tbs_certificate.subject_public_key_info;
            if mine.is_none() && spki.subject_public_key.raw_bytes() == public.subject_public_key.raw_bytes() {
                mine = Some(cert);
            } else {
                rest.push(der.clone());
            }
        }
        let cert = mine.ok_or(Error::KeyMismatch)?;
        let validity = &cert.tbs_certificate.validity;
        Ok(Identity {
            key,
            name: common_name(&cert.tbs_certificate.subject),
            issuer: common_name(&cert.tbs_certificate.issuer),
            not_before: validity.not_before.to_unix_duration().as_secs() as i64,
            not_after: validity.not_after.to_unix_duration().as_secs() as i64,
            cert: cert.to_der()?,
            chain: rest,
        })
    }

    pub fn kind(&self) -> KeyKind {
        match self.key {
            Key::Rsa(_) => KeyKind::Rsa,
            Key::P256(_) => KeyKind::P256,
            Key::P384(_) => KeyKind::P384,
        }
    }

    /// The digest this identity signs with: SHA-384 for P-384 keys,
    /// SHA-256 otherwise.
    pub(crate) fn digest_oid(&self) -> ObjectIdentifier {
        if matches!(self.key, Key::P384(_)) { SHA384 } else { SHA256 }
    }

    pub(crate) fn signature_algorithm(&self) -> AlgorithmIdentifierOwned {
        match self.key {
            Key::Rsa(_) => AlgorithmIdentifierOwned { oid: SHA256_WITH_RSA, parameters: Some(der::asn1::Null.into()) },
            Key::P256(_) => AlgorithmIdentifierOwned { oid: ECDSA_WITH_SHA256, parameters: None },
            Key::P384(_) => AlgorithmIdentifierOwned { oid: ECDSA_WITH_SHA384, parameters: None },
        }
    }

    /// Signs `message` (the DER of the signed attributes).
    pub(crate) fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        use rsa::signature::{SignatureEncoding, Signer};
        Ok(match &self.key {
            Key::Rsa(k) => {
                let signer = rsa::pkcs1v15::SigningKey::<sha2::Sha256>::new((**k).clone());
                signer.try_sign(message).map_err(|e| Error::Crypto(e.to_string()))?.to_vec()
            }
            Key::P256(k) => {
                let sig: p256::ecdsa::DerSignature = k.try_sign(message).map_err(|e| Error::Crypto(e.to_string()))?;
                sig.to_vec()
            }
            Key::P384(k) => {
                let sig: p384::ecdsa::DerSignature = k.try_sign(message).map_err(|e| Error::Crypto(e.to_string()))?;
                sig.to_vec()
            }
        })
    }

    /// The largest signature this key makes, in bytes.
    pub(crate) fn max_signature_len(&self) -> usize {
        match &self.key {
            Key::Rsa(k) => {
                use rsa::traits::PublicKeyParts;
                k.size()
            }
            Key::P256(_) => 72,
            Key::P384(_) => 104,
        }
    }
}

/// The digest of `parts` joined, by the algorithm `oid`.
pub(crate) fn digest(oid: &ObjectIdentifier, parts: &[&[u8]]) -> Option<Vec<u8>> {
    use sha2::Digest;
    fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
        let mut d = D::new();
        for p in parts {
            d.update(p);
        }
        d.finalize().to_vec()
    }
    Some(match *oid {
        o if o == SHA1 => run::<sha1::Sha1>(parts),
        o if o == SHA256 => run::<sha2::Sha256>(parts),
        o if o == SHA384 => run::<sha2::Sha384>(parts),
        o if o == SHA512 => run::<sha2::Sha512>(parts),
        _ => return None,
    })
}
