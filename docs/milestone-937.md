# Milestone 937: printing

Audit item T-40 (printing). A frus application could not print. An invoice, a ticket or a
report had to be saved and printed from another application.

## API

`frus::printing`, in frus-shell:

```rust
use frus::printing::{print_pdf, PrintOutcome};

match print_pdf("Invoice 2041", &pdf).await? {
    PrintOutcome::Sent => {}
    PrintOutcome::Cancelled => {}
    PrintOutcome::Opened => {}
}
```

- `print_pdf(name, pdf)` opens the system's print dialog for a whole PDF document. `name` is the
  job's name in the printer's queue and the file name offered by "Save as PDF"; it is made one
  line and never empty.
- `PrintOutcome` is one of:
  - `Sent`: the person printed it, or saved it from the dialog;
  - `Cancelled`: they closed the dialog without printing;
  - `Opened`: the document went to a browser's or a viewer's print, which does not say what
    came of it.
- `PrintError` is one of:
  - `NotPdf`: the bytes do not start as a PDF (`%PDF-` within the first kilobyte, as readers
    allow). Checked before anything opens.
  - `Busy`: a dialog of the application is still open.
  - `NoHandler`, `Unsupported`, `Failed(why)`.
- `is_supported()`.

**PDF in, not widgets.** The reference's printing plugin takes a PDF too; laying out pages is a
separate concern, done by a PDF crate or a server. A PDF is the one format every print system
takes as it is, so what is printed is what the application made, page size and all.

**One dialog at a time, held until it answers.** The outcome waits in one slot. When the
caller stops waiting, the dialog is still on screen, so the slot stays taken until the platform
answers. Otherwise that answer would reach the waiter of a later dialog.

## Per platform

- **Android**: `FrusPrint` in the bundled dex hands the document to `PrintManager.print`. Its
  `PrintDocumentAdapter`:
  - lays the document out once, as `CONTENT_TYPE_DOCUMENT` with an unknown page count;
  - writes the whole file, off the main thread, and answers `ALL_PAGES`: the spooler picks out
    the pages the person chose;
  - leaves the spooler's descriptor open, since closing it under the spooler is a double close;
  - answers on `onFinish` from the job's state: cancelled, or still only created, is
    `Cancelled`; failed is `Failed`; anything else is `Sent`.
- **Windows**: there is no print verb to lean on (this PC's PDF handler, Edge, has none), so
  frus prints itself, on a thread of its own:
  - `PrintDlgW`, owned by the application's window, offers the printer, the page range and the
    copies, which the driver makes (`PD_USEDEVMODECOPIESANDCOLLATE`);
  - `Windows.Data.Pdf` renders each page, at the printer's resolution up to 300 dots per inch,
    ignoring the high-contrast theme, through `IPdfRendererNative` on a WARP (software)
    Direct3D device frus makes. See "The exit that never ended" below;
  - GDI draws the pixels with `StretchDIBits` (halftone). The page keeps its size, centred on
    the sheet, and is shrunk to the printable area when larger.
- **The web**: the document goes into an iframe of no size, and the frame's `print()` runs once
  it has loaded. A browser with no PDF viewer of its own (`navigator.pdfViewerEnabled` false,
  phones mostly) opens the document in a tab instead. The next print replaces the frame and
  lets its address go.
- **macOS, Linux**: the document is written to `printing/<name>.pdf` in the cache folder and
  opened in the default viewer, which prints it. The answer is `Opened`.
- **iOS**: `Unsupported`; `UIPrintInteractionController` needs a Mac.

## The exit that never ended

The first Windows version let `Windows.Data.Pdf` render pages its own way
(`RenderWithOptionsToStreamAsync`). It printed correctly, but the test process never ended: one
core at full speed for hours. Neither `taskkill /F` nor the task manager could end it ("no
running instance"); a direct `TerminateProcess` could.

Sampling the one thread left showed it inside the Intel graphics driver (`igd10um64xe.dll`,
Iris Xe, 32.0.101.7088), called from `d3d11.dll` tearing down at exit. A small program narrowed
it down:

- rendering a page alone: the process exits;
- creating a DXGI factory alone: the process exits;
- a DXGI factory (even one released before) and then any page rendered: the process spins at
  exit, every time;
- the GDI printing itself plays no part.

Every frus application uses DXGI to draw its window. So on such a machine, an application that
printed once could not be closed. Rendering through `IPdfRendererNative` on a WARP device frus
creates keeps the graphics card's driver out of it. The same program exits every time, and a
page at 300 dpi takes about 0.3 s. `a_process_that_printed_still_exits` runs a DXGI factory and
a render in a child process and fails if that process does not end.

## Checked

- Unit tests: the job name, the file name, the PDF check, and the slot (answered, busy, failed
  to open, dropped wait held until the answer). On Linux and Windows.
- Windows (Iris Xe laptop):
  - page placement and software rendering;
  - the exit guard above;
  - `prints_to_microsoft_print_to_pdf` (run by hand): pages 2 to 3 of a three-page document
    printed to Microsoft Print to PDF without a dialog, and the file it wrote has 2 pages.
  - The dialog itself was opened by hand only with the first, GPU-rendering version.
- Android phone (EMUI 10), through frus-hello:
  - `is_supported()` is true;
  - bytes that are not a PDF give `NotPdf` before anything opens;
  - a second call while the dialog is open gives `Busy`;
  - the preview shows the three pages;
  - closing the dialog gives `Cancelled`;
  - "Save as PDF" offered "frus print check.pdf" and gave `Sent`. The saved file was a
    three-page PDF.
  - The phone also showed that `onFinish` comes while the job is still only created. The
    adapter now follows the job's state for up to three seconds before it answers; before that,
    a saved file came back `Cancelled`.
- Lint: clippy for Android, the web, Linux and Windows; rustdoc and the doctest.
- Not checked: the web in a browser, macOS and Linux viewers.
