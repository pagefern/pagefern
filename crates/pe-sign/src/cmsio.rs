//! The CMS (PKCS#7) part: building a detached SignedData for PAdES, and
//! checking one.

use crate::identity::{self, Identity, SHA256};
use crate::{Error, Result};
use cms::cert::{CertificateChoices, IssuerAndSerialNumber};
use cms::content_info::{CmsVersion, ContentInfo};
use cms::signed_data::{CertificateSet, EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo, SignerInfos};
use const_oid::ObjectIdentifier;
use der::asn1::{OctetString, SetOfVec};
use der::{Any, Decode, Encode};
use spki::AlgorithmIdentifierOwned;
use x509_cert::Certificate;
use x509_cert::attr::Attribute;

const ID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
const ID_SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
const ID_CONTENT_TYPE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");
const ID_MESSAGE_DIGEST: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");
const ID_SIGNING_TIME: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.5");
const ID_SIGNING_CERT_V2: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.16.2.47");

/// One DER TLV with a short tag.
fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let n = content.len();
    if n < 0x80 {
        out.push(n as u8);
    } else {
        let bytes: Vec<u8> = n.to_be_bytes().iter().copied().skip_while(|b| *b == 0).collect();
        out.push(0x80 | bytes.len() as u8);
        out.extend(bytes);
    }
    out.extend_from_slice(content);
    out
}

fn attribute(oid: ObjectIdentifier, value: Any) -> Result<Attribute> {
    let mut values = SetOfVec::new();
    values.insert(value)?;
    Ok(Attribute { oid, values })
}

/// The detached CMS SignedData (DER) for a document whose byte ranges
/// digest to `doc_digest` (by `id`'s digest algorithm).
pub(crate) fn build(id: &Identity, doc_digest: &[u8]) -> Result<Vec<u8>> {
    let cert = Certificate::from_der(&id.cert)?;
    let digest_alg = AlgorithmIdentifierOwned { oid: id.digest_oid(), parameters: None };

    // ESS signing-certificate-v2: the SHA-256 of the signer's certificate
    // (SHA-256 is the default hash, so the algorithm is left out).
    let cert_hash = identity::digest(&SHA256, &[&id.cert]).expect("sha256");
    let ess_cert_id = tlv(0x30, &tlv(0x04, &cert_hash));
    let signing_cert = tlv(0x30, &tlv(0x30, &ess_cert_id));

    let attrs = vec![
        attribute(ID_CONTENT_TYPE, Any::encode_from(&ID_DATA)?)?,
        attribute(ID_MESSAGE_DIGEST, Any::encode_from(&OctetString::new(doc_digest)?)?)?,
        attribute(ID_SIGNING_CERT_V2, Any::from_der(&signing_cert)?)?,
    ];
    let signed_attrs: SetOfVec<Attribute> = SetOfVec::try_from(attrs)?;
    let to_sign = signed_attrs.to_der()?;
    let signature = id.sign(&to_sign)?;

    let signer = SignerInfo {
        version: CmsVersion::V1,
        sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
            issuer: cert.tbs_certificate.issuer.clone(),
            serial_number: cert.tbs_certificate.serial_number.clone(),
        }),
        digest_alg: digest_alg.clone(),
        signed_attrs: Some(signed_attrs),
        signature_algorithm: id.signature_algorithm(),
        signature: OctetString::new(signature)?,
        unsigned_attrs: None,
    };
    let mut certs = vec![CertificateChoices::Certificate(cert)];
    for der in &id.chain {
        if let Ok(c) = Certificate::from_der(der) {
            certs.push(CertificateChoices::Certificate(c));
        }
    }
    let signed = SignedData {
        version: CmsVersion::V1,
        digest_algorithms: SetOfVec::try_from(vec![digest_alg])?,
        encap_content_info: EncapsulatedContentInfo { econtent_type: ID_DATA, econtent: None },
        certificates: Some(CertificateSet(SetOfVec::try_from(certs)?)),
        crls: None,
        signer_infos: SignerInfos(SetOfVec::try_from(vec![signer])?),
    };
    let info = ContentInfo { content_type: ID_SIGNED_DATA, content: Any::encode_from(&signed)? };
    Ok(info.to_der()?)
}

/// What checking a CMS signature found.
pub(crate) struct Checked {
    /// The signer's certificate, when it was in the signature.
    pub cert: Option<Certificate>,
    /// The digest over the signed bytes matches the one that was signed.
    pub digest_ok: bool,
    /// The signature matches the signer's public key.
    pub signature_ok: bool,
    /// A reason the check could not be made, when it could not.
    pub unsupported: Option<String>,
    /// The signing-time attribute, seconds since 1970.
    pub signing_time: Option<i64>,
}

/// The first DER element of `bytes` (a signature's /Contents is padded
/// with zeros after it).
fn first_element(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < 2 {
        return None;
    }
    let first = bytes[1] as usize;
    let (len, head) = if first < 0x80 {
        (first, 2)
    } else {
        let n = first & 0x7f;
        if n == 0 || n > 4 || bytes.len() < 2 + n {
            return None;
        }
        (bytes[2..2 + n].iter().fold(0usize, |a, b| (a << 8) | *b as usize), 2 + n)
    };
    bytes.get(..head + len)
}

fn find_attr<'a>(attrs: &'a SetOfVec<Attribute>, oid: &ObjectIdentifier) -> Option<&'a Any> {
    attrs.iter().find(|a| a.oid == *oid).and_then(|a| a.values.iter().next())
}

/// Checks the detached CMS signature `contents` over `parts` (the byte
/// ranges of the file, in order).
pub(crate) fn check(contents: &[u8], parts: &[&[u8]]) -> Result<Checked> {
    let der = first_element(contents).ok_or_else(|| Error::Crypto("the signature is empty".into()))?;
    let info = ContentInfo::from_der(der)?;
    if info.content_type != ID_SIGNED_DATA {
        return Err(Error::Crypto(format!("not a signed-data signature ({})", info.content_type)));
    }
    let signed: SignedData = info.content.decode_as()?;
    let certs: Vec<Certificate> = signed
        .certificates
        .as_ref()
        .map(|set| set.0.iter().filter_map(|c| if let CertificateChoices::Certificate(c) = c { Some(c.clone()) } else { None }).collect())
        .unwrap_or_default();
    let si = signed.signer_infos.0.iter().next().ok_or_else(|| Error::Crypto("the signature has no signer".into()))?;
    let cert = match &si.sid {
        SignerIdentifier::IssuerAndSerialNumber(ias) => certs
            .iter()
            .find(|c| c.tbs_certificate.issuer == ias.issuer && c.tbs_certificate.serial_number == ias.serial_number)
            .cloned(),
        SignerIdentifier::SubjectKeyIdentifier(ski) => certs
            .iter()
            .find(|c| {
                c.tbs_certificate
                    .extensions
                    .as_ref()
                    .and_then(|exts| exts.iter().find(|e| e.extn_id == ObjectIdentifier::new_unwrap("2.5.29.14")))
                    .and_then(|e| OctetString::from_der(e.extn_value.as_bytes()).ok())
                    .is_some_and(|v| v.as_bytes() == ski.0.as_bytes())
            })
            .cloned(),
    };
    let mut out = Checked { cert: cert.clone(), digest_ok: false, signature_ok: false, unsupported: None, signing_time: None };
    let digest_oid = si.digest_alg.oid;
    let Some(doc_digest) = identity::digest(&digest_oid, parts) else {
        out.unsupported = Some(format!("digest algorithm {digest_oid}"));
        return Ok(out);
    };
    // With signed attributes the signature covers their DER; without, it
    // covers the document itself.
    let message: Vec<u8> = match &si.signed_attrs {
        Some(attrs) => {
            let signed_digest = find_attr(attrs, &ID_MESSAGE_DIGEST).and_then(|a| a.decode_as::<OctetString>().ok());
            out.digest_ok = signed_digest.is_some_and(|d| d.as_bytes() == doc_digest.as_slice());
            out.signing_time = find_attr(attrs, &ID_SIGNING_TIME)
                .and_then(|a| a.to_der().ok().and_then(|d| x509_cert::time::Time::from_der(&d).ok()))
                .map(|t| t.to_unix_duration().as_secs() as i64);
            attrs.to_der()?
        }
        None => {
            out.digest_ok = true;
            parts.concat()
        }
    };
    let Some(cert) = cert else {
        out.unsupported = Some("the signer's certificate is not in the signature".into());
        return Ok(out);
    };
    match verify_signature(&cert, &si.signature_algorithm.oid, &digest_oid, &message, si.signature.as_bytes()) {
        Ok(ok) => out.signature_ok = ok,
        Err(why) => out.unsupported = Some(why),
    }
    Ok(out)
}

/// Whether `sig` is `cert`'s signature over `message`. Err when the
/// algorithm isn't one this crate knows.
fn verify_signature(cert: &Certificate, sig_alg: &ObjectIdentifier, digest_oid: &ObjectIdentifier, message: &[u8], sig: &[u8]) -> std::result::Result<bool, String> {
    let spki = &cert.tbs_certificate.subject_public_key_info;
    let alg = sig_alg.to_string();
    let hash = identity::digest(digest_oid, &[message]).ok_or_else(|| format!("digest algorithm {digest_oid}"))?;
    if spki.algorithm.oid == identity::RSA_ENCRYPTION {
        if alg == "1.2.840.113549.1.1.10" {
            return Err("RSA-PSS signatures".into());
        }
        let der = spki.to_der().map_err(|e| e.to_string())?;
        use rsa::pkcs8::DecodePublicKey;
        let key = rsa::RsaPublicKey::from_public_key_der(&der).map_err(|e| e.to_string())?;
        let scheme = match digest_oid.to_string().as_str() {
            "1.3.14.3.2.26" => rsa::Pkcs1v15Sign::new::<sha1::Sha1>(),
            "2.16.840.1.101.3.4.2.1" => rsa::Pkcs1v15Sign::new::<sha2::Sha256>(),
            "2.16.840.1.101.3.4.2.2" => rsa::Pkcs1v15Sign::new::<sha2::Sha384>(),
            "2.16.840.1.101.3.4.2.3" => rsa::Pkcs1v15Sign::new::<sha2::Sha512>(),
            other => return Err(format!("digest algorithm {other}")),
        };
        return Ok(key.verify(scheme, &hash, sig).is_ok());
    }
    if spki.algorithm.oid == identity::EC_PUBLIC_KEY {
        use p256::ecdsa::signature::hazmat::PrehashVerifier;
        let curve = spki.algorithm.parameters.as_ref().and_then(|p| p.decode_as::<ObjectIdentifier>().ok());
        let point = spki.subject_public_key.raw_bytes();
        return match curve {
            Some(c) if c == identity::SECP256R1 => {
                let key = p256::ecdsa::VerifyingKey::from_sec1_bytes(point).map_err(|e| e.to_string())?;
                let Ok(sig) = p256::ecdsa::Signature::from_der(sig) else { return Ok(false) };
                Ok(key.verify_prehash(&hash, &sig).is_ok())
            }
            Some(c) if c == identity::SECP384R1 => {
                let key = p384::ecdsa::VerifyingKey::from_sec1_bytes(point).map_err(|e| e.to_string())?;
                let Ok(sig) = p384::ecdsa::Signature::from_der(sig) else { return Ok(false) };
                Ok(key.verify_prehash(&hash, &sig).is_ok())
            }
            other => Err(format!("elliptic curve {}", other.map(|o| o.to_string()).unwrap_or_default())),
        };
    }
    Err(format!("public key algorithm {}", spki.algorithm.oid))
}

/// Whether `cert` was signed by its own key (a self-signed certificate).
pub(crate) fn self_signed(cert: &Certificate) -> bool {
    cert.tbs_certificate.subject == cert.tbs_certificate.issuer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tlv_lengths() {
        assert_eq!(tlv(0x04, &[1, 2]), vec![0x04, 2, 1, 2]);
        let long = vec![0u8; 300];
        let t = tlv(0x30, &long);
        assert_eq!(&t[..4], &[0x30, 0x82, 0x01, 0x2c]);
        assert_eq!(first_element(&[t.clone(), vec![0, 0, 0]].concat()), Some(t.as_slice()));
    }
}
