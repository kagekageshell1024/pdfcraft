//! PdfCraft JA: a print job Windows can't convert for the printer, sent again as pictures.
//!
//! A printer with an older (v3, GDI) driver gets its job through a conversion inside Windows, and
//! some documents fail there with E_NOINTERFACE ("No such interface supported"), while the same
//! printer takes others and a newer driver takes the same document. What in a document brings it on
//! is not known, so such a job is sent once more with every sheet drawn as a picture, which leaves
//! that conversion nothing but images. The job keeps its printer, copies, sides and paper.

use std::sync::Arc;

/// The resolution of the pictures: small text stays sharp, and a long document still goes in minutes.
const PICTURE_DPI: f64 = 400.0;
/// E_NOINTERFACE, 0x80004002.
const NO_INTERFACE: i32 = -2_147_467_262;

/// What the spooler answered, and whether it took the job only as pictures.
#[derive(Debug, PartialEq, Eq)]
pub struct Sent {
    pub message: String,
    pub as_pictures: bool,
}

/// `bytes`, the spooler's copy of a job, through `submit`; once more as pictures when Windows
/// answers E_NOINTERFACE. Any other failure is returned as it is: a job the user cancelled, or one
/// that only took too long, must not come out after all.
pub fn send(bytes: Vec<u8>, submit: &mut dyn FnMut(&[u8]) -> Result<String, String>) -> Result<Sent, String> {
    let error = match submit(&bytes) {
        Ok(message) => return Ok(Sent { message, as_pictures: false }),
        Err(error) => error,
    };
    if !no_interface(&error) {
        return Err(error);
    }
    let Some(pictures) = crate::spooler::drawn_as_pictures(Arc::new(bytes), PICTURE_DPI, true) else { return Err(error) };
    match submit(&pictures) {
        Ok(message) => Ok(Sent { message, as_pictures: true }),
        Err(again) => Err(format!("{error} (sent again as pictures: {again})")),
    }
}

/// Whether `error` says E_NOINTERFACE: the print crates pass on only Windows' own words for it, in
/// the language Windows runs in. Not when copies of the job have gone out already, each as a job
/// of its own: they would come out twice.
fn no_interface(error: &str) -> bool {
    if error.contains("copies were sent") {
        return false;
    }
    let words = std::io::Error::from_raw_os_error(NO_INTERFACE).to_string();
    let words = words.split(" (os error").next().unwrap_or_default().trim().trim_end_matches(['.', '。']);
    ["0x80004002", "No such interface supported", "インターフェイスがサポートされていません"].iter().any(|known| error.contains(known))
        || (cfg!(windows) && !words.is_empty() && error.contains(words))
}

#[cfg(test)]
mod tests {
    use pdfcraft_cos::{Dict, Document, Object, SaveOptions, Stream, write_full};

    use super::*;

    /// A one-page PDF with a red rectangle drawn as a path.
    fn red() -> Vec<u8> {
        let mut doc = Document::new_empty();
        let pages = doc.root().and_then(|r| doc.get(r).as_dict().and_then(|d| d.reference(b"Pages"))).unwrap();
        let content = doc.add(Object::Stream(Stream::from_raw(Dict::new(), b"1 0 0 rg 20 20 60 60 re f".to_vec())));
        let mut page = Dict::new();
        page.set("Type", Object::name("Page"));
        page.set("Parent", Object::Ref(pages));
        page.set("MediaBox", Object::Array([0, 0, 100, 100].map(Object::Int).to_vec()));
        page.set("Contents", Object::Ref(content));
        let page = doc.add(Object::Dict(page));
        doc.update_dict(pages, |d| {
            d.set("Count", Object::Int(1));
            d.set("Kids", Object::Array(vec![Object::Ref(page)]));
        })
        .unwrap();
        write_full(&doc, &SaveOptions::default()).unwrap()
    }

    fn images(pdf: &[u8]) -> usize {
        let doc = Document::open(Arc::new(pdf.to_vec())).unwrap();
        doc.scan_objects().filter(|(_, o)| matches!(&**o, Object::Stream(s) if s.dict.name(b"Subtype") == Some(b"Image"))).count()
    }

    #[test]
    fn a_job_windows_cannot_convert_goes_again_as_pictures() {
        for error in ["spooler: Render error: インターフェイスがサポートされていません", "Print job failed: No such interface supported"]
        {
            let mut got = Vec::new();
            let sent = send(red(), &mut |pdf| {
                got.push(images(pdf));
                if got.len() == 1 { Err(error.to_string()) } else { Ok("spooled".to_string()) }
            });
            assert_eq!(sent, Ok(Sent { message: "spooled".to_string(), as_pictures: true }));
            assert_eq!(got, [0, 1], "{error}");
        }
    }

    #[test]
    fn a_job_that_failed_both_ways_says_both() {
        let mut tries = 0;
        let error = send(red(), &mut |_| {
            tries += 1;
            Err(if tries == 1 { "No such interface supported".to_string() } else { "the printer is gone".to_string() })
        });
        assert_eq!(error, Err("No such interface supported (sent again as pictures: the printer is gone)".to_string()));
        assert_eq!(tries, 2);
    }

    /// One that was cancelled, or whose first copies came out, is not printed again.
    #[test]
    fn no_other_failure_is_sent_again() {
        for error in ["Print job failed, was canceled, or timed out: cancelled", "1 of 2 copies were sent: No such interface supported"] {
            let mut tries = 0;
            assert_eq!(
                send(red(), &mut |_| {
                    tries += 1;
                    Err(error.to_string())
                }),
                Err(error.to_string())
            );
            assert_eq!(tries, 1, "{error}");
        }
    }
}
