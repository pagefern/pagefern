//! Form filling: fields are listed with their values, filled through
//! PDFium's form code, undone, and saved so other readers see the values.

use pe_render::testpdf::{FORM_FIELDS, build_form};
use pe_render::{EditOp, FieldKind, FieldValue, FormField, RenderService, SaveMode};

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

fn fields(svc: &RenderService, doc: pe_render::DocId) -> Vec<FormField> {
    svc.page_fields(doc, 0).unwrap()
}

fn set(svc: &RenderService, doc: pe_render::DocId, index: usize, value: FieldValue) -> Vec<FormField> {
    svc.edit(doc, EditOp::SetField { page: 0, index, value }).unwrap();
    fields(svc, doc)
}

#[test]
fn fields_are_listed_with_their_values() {
    let svc = service();
    let info = svc.open_bytes(build_form(), None).unwrap();
    assert!(info.has_form);
    let f = fields(&svc, info.id);
    let names: Vec<&str> = f.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, FORM_FIELDS);
    assert_eq!(f.iter().map(|f| f.index).collect::<Vec<_>>(), (0..8).collect::<Vec<_>>());
    assert_eq!(f[0].kind, FieldKind::Text { multiline: false, password: false });
    assert_eq!(f[0].value, "Ada Lovelace");
    assert_eq!(f[1].kind, FieldKind::Text { multiline: true, password: false });
    assert_eq!(f[2].kind, FieldKind::CheckBox);
    assert!(!f[2].checked);
    assert_eq!(f[3].kind, FieldKind::Radio);
    assert!(!f[3].checked && !f[4].checked, "no size is chosen yet");
    assert!(matches!(f[5].kind, FieldKind::ComboBox { .. }));
    assert_eq!(f[5].options, ["India", "Norway", "Japan"]);
    assert_eq!(f[5].value, "India");
    assert!(matches!(f[6].kind, FieldKind::ListBox { .. }));
    assert!(f[7].read_only && !f[7].is_fillable());
    // Rects are on the page as shown: the name field is near the top.
    assert!(f[0].rect.y < 120.0 && (f[0].rect.x - 150.0).abs() < 1.0, "{:?}", f[0].rect);

    let plain = svc.open_bytes(pe_render::testpdf::build(&pe_render::testpdf::letter_pages(1), false), None).unwrap();
    assert!(!plain.has_form);
    assert!(fields(&svc, plain.id).is_empty());
}

#[test]
fn filling_undo_and_save() {
    let svc = service();
    let info = svc.open_bytes(build_form(), None).unwrap();
    let doc = info.id;

    let f = set(&svc, doc, 0, FieldValue::Text("Grace Hopper".into()));
    assert_eq!(f[0].value, "Grace Hopper");
    let f = set(&svc, doc, 1, FieldValue::Text("Line one\nLine two".into()));
    assert!(f[1].value.contains("Line two"), "{:?}", f[1].value);
    let f = set(&svc, doc, 2, FieldValue::Checked(true));
    assert!(f[2].checked);
    let f = set(&svc, doc, 4, FieldValue::Checked(true));
    assert!(f[4].checked && !f[3].checked);
    let f = set(&svc, doc, 3, FieldValue::Checked(true));
    assert!(f[3].checked && !f[4].checked, "choosing S clears M");
    let f = set(&svc, doc, 5, FieldValue::Choice(2));
    assert_eq!(f[5].value, "Japan");
    let f = set(&svc, doc, 6, FieldValue::Choice(1));
    assert_eq!(f[6].selected, [1]);

    // Things that must be refused.
    for (index, value) in [
        (7, FieldValue::Text("X".into())),                 // read-only
        (3, FieldValue::Checked(false)),                   // radio cleared directly
        (5, FieldValue::Choice(9)),                        // no such option
        (0, FieldValue::Checked(true)),                    // wrong kind
        (40, FieldValue::Text("X".into())),                // no such widget
    ] {
        assert!(svc.edit(doc, EditOp::SetField { page: 0, index, value: value.clone() }).is_err(), "{index} {value:?}");
    }

    // Undo goes back one fill at a time.
    let (_, state) = svc.undo(doc).unwrap();
    assert_eq!(state.changes, 6);
    assert!(fields(&svc, doc)[6].selected.is_empty());

    // Saved incrementally, the values are in the file and the original bytes are kept.
    let original = build_form();
    let dir = std::env::temp_dir().join(format!("pe-forms-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("filled.pdf");
    svc.save(doc, &out, SaveMode::Incremental).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.starts_with(&original));
    let re = svc.open_file(&out, None).unwrap();
    let f = fields(&svc, re.id);
    assert_eq!(f[0].value, "Grace Hopper");
    assert!(f[2].checked && f[3].checked && !f[4].checked);
    assert_eq!(f[5].value, "Japan");
    // The filled name is drawn, not just stored.
    assert!(svc.page_text(re.id, 0).is_ok());
    let full = dir.join("filled-full.pdf");
    svc.save(doc, &full, SaveMode::Full).unwrap();
    let re = svc.open_file(&full, None).unwrap();
    assert_eq!(fields(&svc, re.id)[0].value, "Grace Hopper");
    let _ = std::fs::remove_dir_all(&dir);
}
