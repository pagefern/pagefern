//! Signing and checking, end to end, on small hand-made PDF files.

use pe_sign::{Corner, Error, Identity, KeyKind, Placement, SignOptions, Status, sign, verify};
use std::fmt::Write as _;

const PASSWORD: &str = "pagefern-test";

fn identity(name: &str) -> Identity {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    Identity::from_pkcs12(&std::fs::read(path).unwrap(), PASSWORD).unwrap()
}

/// The bodies of a two-page document: catalog, pages, two pages, contents.
fn bodies() -> Vec<String> {
    let content = "BT /F1 24 Tf 72 700 Td (Hello) Tj ET";
    vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 612 792] >>".into(),
        "<< /Type /Page /Parent 2 0 R /Contents 5 0 R /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> >>".into(),
        "<< /Type /Page /Parent 2 0 R /Annots [] >>".into(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
    ]
}

/// A PDF with a classic cross-reference table.
fn classic_pdf() -> Vec<u8> {
    classic_of(&bodies())
}

fn classic_of(bodies: &[String]) -> Vec<u8> {
    let mut s = String::from("%PDF-1.7\n");
    let mut offsets = Vec::new();
    for (i, b) in bodies.iter().enumerate() {
        offsets.push(s.len());
        write!(s, "{} 0 obj\n{b}\nendobj\n", i + 1).unwrap();
    }
    let xref = s.len();
    write!(s, "xref\n0 {}\n0000000000 65535 f\r\n", offsets.len() + 1).unwrap();
    for o in &offsets {
        write!(s, "{o:010} 00000 n\r\n").unwrap();
    }
    write!(s, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).unwrap();
    s.into_bytes()
}

/// A PDF whose cross-references are in a stream.
fn xref_stream_pdf() -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, b) in bodies().iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{b}\nendobj\n", i + 1).into_bytes());
    }
    let xref = out.len();
    let n = offsets.len() + 2;
    let mut data = vec![0u8, 0, 0, 0, 0, 0xff, 0xff];
    for o in offsets.iter().chain([&xref]) {
        data.push(1);
        data.extend((*o as u32).to_be_bytes());
        data.extend([0, 0]);
    }
    out.extend(format!("{} 0 obj\n<< /Type /XRef /Size {n} /W [1 4 2] /Root 1 0 R /Length {} >>\nstream\n", n - 1, data.len()).into_bytes());
    out.extend(data);
    out.extend(format!("\nendstream\nendobj\nstartxref\n{xref}\n%%EOF\n").into_bytes());
    out
}

fn options(placement: Placement) -> SignOptions {
    SignOptions { reason: Some("I approve this document".into()), location: Some("Kochi".into()), placement, time: Some(1_800_000_000), ..Default::default() }
}

#[test]
fn opens_each_kind_of_key_file() {
    assert_eq!(identity("rsa.p12").kind(), KeyKind::Rsa);
    assert_eq!(identity("ec256.p12").kind(), KeyKind::P256);
    let chain = identity("chain384-3des.p12");
    assert_eq!(chain.kind(), KeyKind::P384);
    assert_eq!(chain.name, "Zoë Example");
    assert_eq!(chain.issuer, "Pagefern Test CA");
    let bad = std::fs::read(format!("{}/tests/data/rsa.p12", env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert!(matches!(Identity::from_pkcs12(&bad, "wrong"), Err(Error::BadPassword)));
}

#[test]
fn invisible_signature_is_intact() {
    let pdf = classic_pdf();
    let signed = sign(&pdf, &identity("rsa.p12"), &options(Placement::Invisible)).unwrap();
    assert!(signed.starts_with(&pdf), "the original bytes stay as they were");
    let sigs = verify(&signed).unwrap();
    assert_eq!(sigs.len(), 1);
    let s = &sigs[0];
    assert_eq!(s.status, Status::Intact, "{s:?}");
    assert!(s.covers_whole_file);
    assert_eq!(s.signer, "Test Signer RSA");
    assert!(s.self_signed);
    assert_eq!(s.kind, "ETSI.CAdES.detached");
    assert_eq!(s.reason.as_deref(), Some("I approve this document"));
    assert_eq!(s.time, Some(1_800_000_000));
    assert_eq!(s.cert_valid_then, Some(true));
    assert_eq!(s.page, None);
    lopdf::Document::load_mem(&signed).unwrap();
}

#[test]
fn visible_signature_and_a_second_signer() {
    let pdf = classic_pdf();
    let once = sign(&pdf, &identity("ec256.p12"), &options(Placement::Corner { page: 1, corner: Corner::BottomRight })).unwrap();
    let twice = sign(&once, &identity("chain384-3des.p12"), &options(Placement::Rect { page: 0, rect: [72.0, 72.0, 300.0, 130.0] })).unwrap();
    let sigs = verify(&twice).unwrap();
    assert_eq!(sigs.len(), 2);
    assert_eq!(sigs[0].field, "Signature1");
    assert_eq!(sigs[0].status, Status::Intact);
    assert_eq!(sigs[0].page, Some(1));
    assert!(!sigs[0].covers_whole_file, "the second signature came after it");
    assert_eq!(sigs[1].field, "Signature2");
    assert_eq!(sigs[1].status, Status::Intact, "{:?}", sigs[1]);
    assert!(sigs[1].covers_whole_file);
    assert_eq!(sigs[1].signer, "Zoë Example");
    assert!(!sigs[1].self_signed);
    assert_eq!(sigs[1].page, Some(0));
}

#[test]
fn a_changed_byte_is_caught() {
    let signed = sign(&classic_pdf(), &identity("rsa.p12"), &options(Placement::Invisible)).unwrap();
    let mut changed = signed.clone();
    let at = changed.windows(5).position(|w| w == b"Hello").unwrap();
    changed[at] = b'J';
    let sigs = verify(&changed).unwrap();
    assert_eq!(sigs[0].status, Status::Altered);
}

#[test]
fn files_with_cross_reference_streams() {
    let pdf = xref_stream_pdf();
    lopdf::Document::load_mem(&pdf).expect("the test file reads");
    let signed = sign(&pdf, &identity("ec256.p12"), &options(Placement::Corner { page: 0, corner: Corner::TopLeft })).unwrap();
    let doc = lopdf::Document::load_mem(&signed).unwrap();
    assert_eq!(doc.get_pages().len(), 2);
    let sigs = verify(&signed).unwrap();
    assert_eq!(sigs.len(), 1);
    assert_eq!(sigs[0].status, Status::Intact);
}

#[test]
fn unsigned_files_have_no_signatures() {
    assert!(verify(&classic_pdf()).unwrap().is_empty());
}

#[test]
fn fills_an_empty_field_in_the_file() {
    let mut b = bodies();
    b[0] = "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [6 0 R] >> >>".into();
    b[3] = "<< /Type /Page /Parent 2 0 R /Annots [6 0 R] >>".into();
    b.push("<< /Type /Annot /Subtype /Widget /FT /Sig /T (Approver) /Rect [300 80 500 140] /F 4 /P 4 0 R >>".into());
    let pdf = classic_of(&b);
    let signed = sign(&pdf, &identity("rsa.p12"), &options(Placement::Field { name: "Approver".into() })).unwrap();
    let sigs = verify(&signed).unwrap();
    assert_eq!(sigs.len(), 1);
    assert_eq!(sigs[0].field, "Approver");
    assert_eq!(sigs[0].status, Status::Intact, "{:?}", sigs[0]);
    assert_eq!(sigs[0].page, Some(1));
    let doc = lopdf::Document::load_mem(&signed).unwrap();
    let fields = doc.get_dictionary((1, 0)).unwrap().get(b"AcroForm").unwrap().as_dict().unwrap().get(b"Fields").unwrap().as_array().unwrap().len();
    assert_eq!(fields, 1, "no second field");
    let widget = doc.get_dictionary((6, 0)).unwrap();
    assert!(widget.has(b"AP"), "the box shows who signed");

    let again = sign(&signed, &identity("ec256.p12"), &options(Placement::Field { name: "Approver".into() }));
    assert!(matches!(again, Err(Error::Pdf(m)) if m.contains("already signed")));
    let missing = sign(&pdf, &identity("rsa.p12"), &options(Placement::Field { name: "Nobody".into() }));
    assert!(matches!(missing, Err(Error::Pdf(m)) if m.contains("no signature field")));
}

#[test]
fn reads_a_key_and_certificate_from_pem() {
    let text = std::fs::read_to_string(format!("{}/tests/data/ec256.pem", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let id = Identity::from_pem(&text).unwrap();
    assert_eq!(id.kind(), KeyKind::P256);
    assert_eq!(id.name, "Test Signer P-256");
    let signed = sign(&classic_pdf(), &id, &options(Placement::Invisible)).unwrap();
    assert_eq!(verify(&signed).unwrap()[0].status, Status::Intact);
    let no_key: String = text.lines().take_while(|l| !l.contains("PRIVATE KEY")).collect::<Vec<_>>().join("\n");
    assert!(matches!(Identity::from_pem(&no_key), Err(Error::NoKey)));
}
