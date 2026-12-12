// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Printing** (milestone 937): a PDF document handed to the system's own print dialog, where
//! the person picks the printer, the pages and the copies, or saves it as a PDF.
//!
//! ```no_run
//! use frus_shell::printing::{self, PrintOutcome};
//!
//! # async fn f(invoice: Vec<u8>) -> Result<(), printing::PrintError> {
//! match printing::print_pdf("Invoice 2041", &invoice).await? {
//!     PrintOutcome::Sent => log::info!("printing"),
//!     PrintOutcome::Cancelled => log::info!("not printed"),
//!     PrintOutcome::Opened => log::info!("the viewer prints it"),
//! }
//! # Ok(()) }
//! ```
//!
//! | Platform | What opens | Outcome |
//! | --- | --- | --- |
//! | Android | The print dialog of `PrintManager`, with its preview. | `Sent` or `Cancelled` |
//! | Windows | The print dialog; each page is rendered by Windows' own PDF renderer. | `Sent` or `Cancelled` |
//! | Web | The browser's print dialog for the document. | `Opened` |
//! | macOS, Linux | The document, in the default PDF viewer, which prints it. | `Opened` |
//! | iOS | [`PrintError::Unsupported`] for now. | |
//!
//! The application makes the PDF itself, with a PDF crate or from a server; frus prints it as
//! it is, page size and all, shrunk to the paper when it is larger.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

/// What became of a document handed to [`print_pdf`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintOutcome {
    /// The person printed it, or saved it from the print dialog: the job is the system's now.
    Sent,
    /// The person closed the print dialog without printing.
    Cancelled,
    /// The document went to a browser's or a viewer's print, which does not say what came of
    /// it.
    Opened,
}

/// Why a document could not be printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrintError {
    /// The bytes are not a PDF document.
    NotPdf,
    /// A print dialog of this application is already open.
    Busy,
    /// No application on the device prints, or opens, a PDF document.
    NoHandler,
    /// This platform cannot print.
    Unsupported,
    /// The platform failed; the text says why.
    Failed(String),
}

impl fmt::Display for PrintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PrintError::NotPdf => f.write_str("the document is not a PDF"),
            PrintError::Busy => f.write_str("a print dialog is already open"),
            PrintError::NoHandler => f.write_str("no application prints a PDF document"),
            PrintError::Unsupported => f.write_str("this platform cannot print"),
            PrintError::Failed(why) => write!(f, "printing failed: {why}"),
        }
    }
}

impl std::error::Error for PrintError {}

/// Whether this platform can print, through its own dialog or a viewer's.
pub fn is_supported() -> bool {
    platform::is_supported()
}

/// Opens the system's print dialog for `pdf`, a whole PDF document, under the job name `name`
/// (what the printer's queue and a saved file are called), and answers what the person did.
pub async fn print_pdf(name: &str, pdf: &[u8]) -> Result<PrintOutcome, PrintError> {
    if !is_pdf(pdf) {
        return Err(PrintError::NotPdf);
    }
    platform::print_pdf(&job_name(name), pdf).await
}

/// Whether `bytes` start as a PDF document does: `%PDF-` within its first kilobyte, as readers
/// allow.
pub(crate) fn is_pdf(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    head.windows(5).any(|window| window == b"%PDF-")
}

/// The job's name, on one line and not empty: queues and file names take no line breaks.
pub(crate) fn job_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        "Document".to_owned()
    } else {
        name.chars().take(120).collect()
    }
}

/// Where a print dialog's outcome waits.
type Answer = Result<PrintOutcome, PrintError>;

#[derive(Default)]
#[cfg_attr(not(any(android, windows, test)), allow(dead_code))]
pub(crate) struct Slot {
    state: Mutex<(Option<Answer>, Option<Waker>)>,
}

#[cfg_attr(not(any(android, windows, test)), allow(dead_code))]
impl Slot {
    fn answer(&self, answer: Answer) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.0 = Some(answer);
        if let Some(waker) = state.1.take() {
            waker.wake();
        }
    }

    fn poll(&self, waker: &Waker) -> Poll<Answer> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(answer) = state.0.take() {
            return Poll::Ready(answer);
        }
        state.1 = Some(waker.clone());
        Poll::Pending
    }
}

/// The print dialog open now, if any.
static OPEN: Mutex<Option<Arc<Slot>>> = Mutex::new(None);

fn open() -> MutexGuard<'static, Option<Arc<Slot>>> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens a dialog with `start`, which hands it to the platform, and waits for its outcome.
///
/// The dialog holds the slot until the platform answers, even when the wait is dropped: the
/// dialog is still on screen, and its outcome must not reach a later one's waiter. The
/// platforms always answer: Android when its print dialog finishes, Windows when its printing
/// thread ends.
#[cfg_attr(not(any(android, windows, test)), allow(dead_code))]
pub(crate) async fn waiting(start: impl FnOnce() -> bool) -> Answer {
    let slot = Arc::new(Slot::default());
    {
        let mut open = open();
        if open.is_some() {
            return Err(PrintError::Busy);
        }
        *open = Some(slot.clone());
    }
    if !start() {
        let mut open = open();
        if open.as_ref().is_some_and(|open| Arc::ptr_eq(open, &slot)) {
            *open = None;
        }
        return Err(PrintError::Failed(
            "the print dialog could not be opened".into(),
        ));
    }
    std::future::poll_fn(move |cx| slot.poll(cx.waker())).await
}

/// The platform's outcome for the open dialog. With none open, it is dropped.
#[cfg_attr(not(any(android, windows, test)), allow(dead_code))]
pub(crate) fn answered(answer: Answer) {
    let slot = open().take();
    match slot {
        Some(slot) => slot.answer(answer),
        None => log::debug!("printing: an outcome came with no dialog waiting"),
    }
}

#[cfg(android)]
use crate::android_printing as platform;

#[cfg(windows)]
use crate::printing_windows as platform;

#[cfg(web)]
use crate::printing_web as platform;

#[cfg(all(desktop, not(windows)))]
mod platform {
    //! The default PDF viewer, which has its own print command.

    use super::{PrintError, PrintOutcome};
    use crate::OpenUrlError;

    pub(super) fn is_supported() -> bool {
        true
    }

    pub(super) async fn print_pdf(name: &str, pdf: &[u8]) -> Result<PrintOutcome, PrintError> {
        let path = super::write_document(name, pdf)?;
        match crate::open_url::open_path(&path) {
            Ok(()) => Ok(PrintOutcome::Opened),
            Err(OpenUrlError::NoHandler) => Err(PrintError::NoHandler),
            Err(OpenUrlError::Unsupported) => Err(PrintError::Unsupported),
            Err(error) => Err(PrintError::Failed(error.to_string())),
        }
    }
}

#[cfg(ios)]
mod platform {
    use super::{PrintError, PrintOutcome};

    pub(super) fn is_supported() -> bool {
        false
    }

    pub(super) async fn print_pdf(_name: &str, _pdf: &[u8]) -> Result<PrintOutcome, PrintError> {
        Err(PrintError::Unsupported)
    }
}

/// Writes `pdf` to the application's cache folder under a name made from `name`, for a viewer
/// to open.
#[cfg(all(desktop, not(windows)))]
fn write_document(name: &str, pdf: &[u8]) -> Result<std::path::PathBuf, PrintError> {
    let folder = crate::cache_dir::app_cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("printing");
    std::fs::create_dir_all(&folder).map_err(|e| PrintError::Failed(e.to_string()))?;
    let path = folder.join(file_name(name));
    std::fs::write(&path, pdf).map_err(|e| PrintError::Failed(e.to_string()))?;
    Ok(path)
}

/// A file name for the document: its name with only safe characters, then `.pdf`.
#[cfg_attr(not(any(all(desktop, not(windows)), test)), allow(dead_code))]
pub(crate) fn file_name(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let stem: Vec<&str> = stem.split('-').filter(|part| !part.is_empty()).collect();
    let stem: String = stem.join("-").chars().take(60).collect();
    if stem.is_empty() {
        "document.pdf".to_owned()
    } else {
        format!("{stem}.pdf")
    }
}

/// A small PDF document of `pages` pages, each with its number written on it, for the tests.
#[cfg(test)]
pub(crate) fn sample_pdf(pages: usize) -> Vec<u8> {
    let mut objects: Vec<String> = Vec::new();
    // 1: catalog, 2: page tree, 3: font, then a page and its content for each page.
    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {pages} >>",
        kids.join(" ")
    ));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
    for page in 0..pages {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
             /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            5 + 2 * page
        ));
        let text = format!(
            "0 0 0 RG 4 w 40 40 515 762 re S BT /F1 48 Tf 72 700 Td (Page {}) Tj ET",
            page + 1
        );
        objects.push(format!(
            "<< /Length {} >>\nstream\n{text}\nendstream",
            text.len()
        ));
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_is_known_by_its_header() {
        assert!(is_pdf(b"%PDF-1.7\n..."));
        assert!(is_pdf(&sample_pdf(1)));
        // Readers allow some bytes before the header.
        let mut late = vec![b' '; 600];
        late.extend_from_slice(b"%PDF-1.4");
        assert!(is_pdf(&late));
        assert!(!is_pdf(b""));
        assert!(!is_pdf(b"%PDF"));
        assert!(!is_pdf(b"PK\x03\x04 a zip"));
        let mut too_late = vec![b' '; 1024];
        too_late.extend_from_slice(b"%PDF-1.4");
        assert!(!is_pdf(&too_late));
    }

    #[test]
    fn something_else_is_refused_before_any_dialog() {
        let outcome = async_io::block_on(print_pdf("Report", b"not a document"));
        assert_eq!(outcome, Err(PrintError::NotPdf));
    }

    #[test]
    fn a_job_name_is_one_line_and_never_empty() {
        assert_eq!(job_name("Invoice 2041"), "Invoice 2041");
        assert_eq!(job_name("  Two\nlines\t here "), "Two lines here");
        assert_eq!(job_name(" \n "), "Document");
        assert_eq!(job_name(&"x".repeat(300)).len(), 120);
    }

    #[test]
    fn a_file_name_keeps_safe_characters() {
        assert_eq!(file_name("Invoice 2041 / March"), "Invoice-2041-March.pdf");
        assert_eq!(file_name("Reçu n°7"), "Reçu-n-7.pdf");
        assert_eq!(file_name("../.."), "document.pdf");
    }

    #[test]
    fn the_sample_document_is_well_formed() {
        let pdf = String::from_utf8(sample_pdf(2)).unwrap();
        assert!(pdf.starts_with("%PDF-1.4\n"));
        assert!(pdf.contains("/Count 2"));
        // Every offset in the table points at its object.
        let xref = pdf.find("xref\n").unwrap();
        for (index, line) in pdf[xref..].lines().skip(3).take(7).enumerate() {
            let offset: usize = line[..10].parse().unwrap();
            assert!(pdf[offset..].starts_with(&format!("{} 0 obj", index + 1)));
        }
        let start: usize = pdf
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(start, xref);
    }

    /// The open-dialog slot is global; the tests that use it run one at a time.
    static SLOT_TESTS: Mutex<()> = Mutex::new(());

    #[test]
    fn a_dialog_answers_its_waiter() {
        let _serial = SLOT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let outcome = async_io::block_on(waiting(|| {
            answered(Ok(PrintOutcome::Sent));
            true
        }));
        assert_eq!(outcome, Ok(PrintOutcome::Sent));
        assert!(open().is_none());
    }

    #[test]
    fn a_second_dialog_is_refused_while_one_is_open() {
        let _serial = SLOT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let outcome = async_io::block_on(waiting(|| {
            let second = async_io::block_on(waiting(|| true));
            assert_eq!(second, Err(PrintError::Busy));
            answered(Ok(PrintOutcome::Cancelled));
            true
        }));
        assert_eq!(outcome, Ok(PrintOutcome::Cancelled));
    }

    #[test]
    fn a_dialog_that_cannot_open_fails_and_lets_go() {
        let _serial = SLOT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let outcome = async_io::block_on(waiting(|| false));
        assert!(matches!(outcome, Err(PrintError::Failed(_))));
        assert!(open().is_none());
        // A late outcome with nothing waiting is dropped quietly.
        answered(Ok(PrintOutcome::Sent));
    }

    #[test]
    fn a_dropped_wait_holds_the_dialog_until_it_answers() {
        use std::future::Future;
        let _serial = SLOT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        {
            let mut future = std::pin::pin!(waiting(|| true));
            assert!(future.as_mut().poll(&mut cx).is_pending());
        }
        // The dialog is still on screen: a second one waits for it.
        assert_eq!(async_io::block_on(waiting(|| true)), Err(PrintError::Busy));
        answered(Ok(PrintOutcome::Cancelled));
        assert!(open().is_none());
    }
}
