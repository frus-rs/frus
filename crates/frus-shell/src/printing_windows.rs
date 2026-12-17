// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Printing on Windows** (milestone 937): the print dialog (`PrintDlgW`), where the person
//! picks the printer, the pages and the copies, then each page rendered by `Windows.Data.Pdf`,
//! Windows' own PDF renderer, to pixels the printer's device context draws.
//!
//! The pages are rendered in software, on a WARP Direct3D device frus makes, never on the
//! graphics card: when `Windows.Data.Pdf` renders on its own device, in a process that also
//! uses DXGI (every frus application does, to draw its window), some graphics drivers (Intel's
//! Iris Xe among them) spin forever when the process exits, at full speed on one core, and
//! the process cannot even be ended from the task manager.
//!
//! All of it runs on a thread of its own: the dialog is modal and the rendering slow, and the
//! application's window keeps drawing meanwhile.

use std::ops::RangeInclusive;
use std::path::Path;

use windows::core::Interface;
use windows::Data::Pdf::{PdfDocument, PdfPage};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_COLOR_F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateDevice, ID2D1DeviceContext, ID2D1Image, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_MAP_OPTIONS_READ,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Pdf::{
    IPdfRendererNative, PdfCreateRenderer, PDF_RENDER_PARAMS,
};
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::Graphics::Gdi::{
    DeleteDC, GetDeviceCaps, SetBrushOrgEx, SetStretchBltMode, StretchDIBits, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, HDC, HORZRES, LOGPIXELSX, LOGPIXELSY,
    PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY, VERTRES,
};
use windows_sys::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, PrintDlgW, PD_NOSELECTION, PD_PAGENUMS, PD_RETURNDC,
    PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGW,
};

use crate::printing::{self, PrintError, PrintOutcome};

/// The finest a page is rendered, in dots per inch: a page at a printer's 600 or 1200 would
/// take hundreds of megabytes, for no difference a reader sees.
const MAX_DPI: f64 = 300.0;

pub(crate) fn is_supported() -> bool {
    true
}

pub(crate) async fn print_pdf(name: &str, pdf: &[u8]) -> Result<PrintOutcome, PrintError> {
    let name = name.to_owned();
    let pdf = pdf.to_vec();
    printing::waiting(move || {
        std::thread::Builder::new()
            .name("frus-print".into())
            .spawn(move || printing::answered(print_with_dialog(&name, &pdf)))
            .is_ok()
    })
    .await
}

fn failed(error: windows::core::Error) -> PrintError {
    PrintError::Failed(error.message())
}

/// Shows the dialog, then prints the pages the person chose to the printer they chose.
fn print_with_dialog(name: &str, pdf: &[u8]) -> Result<PrintOutcome, PrintError> {
    let document = load(pdf)?;
    let pages = document.PageCount().map_err(failed)?;
    if pages == 0 {
        return Err(PrintError::Failed("the document has no page".into()));
    }
    let last = pages.min(u32::from(u16::MAX)) as u16;
    let mut dialog = PRINTDLGW {
        lStructSize: std::mem::size_of::<PRINTDLGW>() as u32,
        hwndOwner: crate::share::own_window().unwrap_or(std::ptr::null_mut()),
        Flags: PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOSELECTION,
        nFromPage: 1,
        nToPage: last,
        nMinPage: 1,
        nMaxPage: last,
        nCopies: 1,
        ..Default::default()
    };
    // SAFETY: `dialog` is a whole PRINTDLGW, its size set; the handles it returns are freed
    // below, each once.
    let chosen = unsafe { PrintDlgW(&mut dialog) } != 0;
    unsafe {
        if !dialog.hDevMode.is_null() {
            GlobalFree(dialog.hDevMode);
        }
        if !dialog.hDevNames.is_null() {
            GlobalFree(dialog.hDevNames);
        }
    }
    if !chosen {
        // SAFETY: a plain query of the last dialog's error.
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(PrintOutcome::Cancelled),
            code => Err(PrintError::Failed(format!(
                "the print dialog failed ({code:#x})"
            ))),
        };
    }
    let hdc = dialog.hDC;
    if hdc.is_null() {
        return Err(PrintError::Failed(
            "the printer gave no device context".into(),
        ));
    }
    let range = if dialog.Flags & PD_PAGENUMS != 0 {
        u32::from(dialog.nFromPage.max(1))..=u32::from(dialog.nToPage.min(last).max(1))
    } else {
        1..=pages
    };
    let printed = print_document(hdc, name, &document, range, None);
    // SAFETY: the dialog's device context, ours to delete, used no more.
    unsafe { DeleteDC(hdc) };
    printed.map(|()| PrintOutcome::Sent)
}

/// `pdf` as a document Windows renders.
pub(crate) fn load(pdf: &[u8]) -> Result<PdfDocument, PrintError> {
    let stream = InMemoryRandomAccessStream::new().map_err(failed)?;
    let writer = DataWriter::CreateDataWriter(&stream).map_err(failed)?;
    writer.WriteBytes(pdf).map_err(failed)?;
    writer
        .StoreAsync()
        .map_err(failed)?
        .join()
        .map_err(failed)?;
    writer.DetachStream().map_err(failed)?;
    stream.Seek(0).map_err(failed)?;
    PdfDocument::LoadFromStreamAsync(&stream)
        .map_err(failed)?
        .join()
        .map_err(|error| {
            PrintError::Failed(format!(
                "Windows could not read the document: {}",
                error.message()
            ))
        })
}

/// Prints pages `range` (counted from 1) of `document` to `hdc` as one job named `name`, into
/// the file `output` when given (for a printer that writes files, such as Microsoft Print to
/// PDF).
pub(crate) fn print_document(
    hdc: HDC,
    name: &str,
    document: &PdfDocument,
    range: RangeInclusive<u32>,
    output: Option<&Path>,
) -> Result<(), PrintError> {
    let renderer = Renderer::new()?;
    let name = wide(name);
    let output = output.map(|path| wide(&path.to_string_lossy()));
    let info = DOCINFOW {
        cbSize: std::mem::size_of::<DOCINFOW>() as i32,
        lpszDocName: name.as_ptr(),
        lpszOutput: output
            .as_ref()
            .map_or(std::ptr::null(), |path| path.as_ptr()),
        ..Default::default()
    };
    // SAFETY: `hdc` is a printer's device context; `info` and the texts it points at outlive
    // the call.
    if unsafe { StartDocW(hdc, &info) } <= 0 {
        return Err(PrintError::Failed("the printer refused the job".into()));
    }
    for index in range {
        let page = document.GetPage(index - 1).map_err(failed);
        // SAFETY: a page of the job started above.
        let drawn = page.and_then(|page| unsafe {
            if StartPage(hdc) <= 0 {
                return Err(PrintError::Failed("the printer refused a page".into()));
            }
            let drawn = draw_page(hdc, &renderer, &page);
            if EndPage(hdc) <= 0 && drawn.is_ok() {
                return Err(PrintError::Failed("the printer refused a page".into()));
            }
            drawn
        });
        if let Err(error) = drawn {
            // SAFETY: the job started above, given up.
            unsafe { AbortDoc(hdc) };
            return Err(error);
        }
    }
    // SAFETY: the job started above, ended once.
    if unsafe { EndDoc(hdc) } <= 0 {
        return Err(PrintError::Failed(
            "the printer did not finish the job".into(),
        ));
    }
    Ok(())
}

/// Where a page goes on the paper, in the printer's pixels from its printable area's corner,
/// and how many pixels it is rendered at.
#[derive(Debug, PartialEq)]
pub(crate) struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub render_width: u32,
    pub render_height: u32,
}

/// What a printer's device context says of its paper.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Paper {
    /// Dots per inch, across and down.
    pub dpi: (f64, f64),
    /// The printable area, in dots.
    pub printable: (f64, f64),
    /// The whole sheet, in dots.
    pub physical: (f64, f64),
    /// Where the printable area starts on the sheet, in dots.
    pub offset: (f64, f64),
}

/// Places a page of `size` (in 1/96 inch) on `paper`: at its own size, centred on the sheet,
/// shrunk to the printable area when it is larger.
pub(crate) fn place(size: (f64, f64), paper: Paper) -> Placement {
    let (width, height) = (size.0 / 96.0 * paper.dpi.0, size.1 / 96.0 * paper.dpi.1);
    let scale = (paper.printable.0 / width)
        .min(paper.printable.1 / height)
        .min(1.0);
    let (width, height) = ((width * scale).floor(), (height * scale).floor());
    let centred = |sheet: f64, offset: f64, printable: f64, drawn: f64| {
        ((sheet - drawn) / 2.0 - offset).clamp(0.0, (printable - drawn).max(0.0))
    };
    let x = centred(paper.physical.0, paper.offset.0, paper.printable.0, width);
    let y = centred(paper.physical.1, paper.offset.1, paper.printable.1, height);
    let finer = |dpi: f64| (MAX_DPI / dpi).min(1.0);
    Placement {
        x: x.round() as i32,
        y: y.round() as i32,
        width: width as i32,
        height: height as i32,
        render_width: ((width * finer(paper.dpi.0)).round() as u32).max(1),
        render_height: ((height * finer(paper.dpi.1)).round() as u32).max(1),
    }
}

/// Renders `page` with `renderer` and draws it on the page started on `hdc`.
fn draw_page(hdc: HDC, renderer: &Renderer, page: &PdfPage) -> Result<(), PrintError> {
    // SAFETY: plain queries of a printer's device context.
    let caps = |index| f64::from(unsafe { GetDeviceCaps(hdc, index as i32) });
    let paper = Paper {
        dpi: (caps(LOGPIXELSX), caps(LOGPIXELSY)),
        printable: (caps(HORZRES), caps(VERTRES)),
        physical: (caps(PHYSICALWIDTH), caps(PHYSICALHEIGHT)),
        offset: (caps(PHYSICALOFFSETX), caps(PHYSICALOFFSETY)),
    };
    let size = page.Size().map_err(failed)?;
    let placed = place((f64::from(size.Width), f64::from(size.Height)), paper);

    let pixels = renderer.render(page, placed.render_width, placed.render_height)?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            // Each row is `pitch` bytes, four a pixel; only `width` of them are drawn.
            biWidth: (pixels.pitch / 4) as i32,
            // Negative: the rows go from the top down.
            biHeight: -(pixels.height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };

    // SAFETY: `info` describes `pixels.bgra` exactly (rows of `pitch` bytes, `height` of them),
    // and both outlive the call.
    let drawn = unsafe {
        SetStretchBltMode(hdc, HALFTONE);
        SetBrushOrgEx(hdc, 0, 0, std::ptr::null_mut());
        StretchDIBits(
            hdc,
            placed.x,
            placed.y,
            placed.width,
            placed.height,
            0,
            0,
            pixels.width as i32,
            pixels.height as i32,
            pixels.bgra.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        )
    };
    if drawn == 0 {
        return Err(PrintError::Failed("the page could not be drawn".into()));
    }
    Ok(())
}

/// A page rendered: `height` rows of `pitch` bytes, blue, green, red and alpha for each pixel,
/// `width` pixels of each row the page's.
pub(crate) struct Pixels {
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
}

/// `Windows.Data.Pdf`'s renderer on a WARP (software) Direct3D device of frus's own: see the
/// module's documentation for why never on the graphics card. Made once for a print job.
pub(crate) struct Renderer {
    context: ID2D1DeviceContext,
    pdf: IPdfRendererNative,
}

impl Renderer {
    pub(crate) fn new() -> Result<Renderer, PrintError> {
        let mut device: Option<ID3D11Device> = None;
        // SAFETY: plain creations; every out-parameter is a live local.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
            .map_err(failed)?;
            let device = device
                .ok_or_else(|| PrintError::Failed("no Direct3D device to render on".into()))?;
            let dxgi: IDXGIDevice = device.cast().map_err(failed)?;
            let context = D2D1CreateDevice(&dxgi, None)
                .and_then(|d2d| d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE))
                .map_err(failed)?;
            let pdf = PdfCreateRenderer(&dxgi).map_err(failed)?;
            Ok(Renderer { context, pdf })
        }
    }

    /// Renders all of `page` to `width` x `height` pixels, on white, in the document's own
    /// colours whatever the screen's contrast theme.
    pub(crate) fn render(
        &self,
        page: &PdfPage,
        width: u32,
        height: u32,
    ) -> Result<Pixels, PrintError> {
        let bitmap = |options| {
            let properties = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: options,
                ..Default::default()
            };
            // SAFETY: `properties` outlives the call; no initial pixels.
            unsafe {
                self.context
                    .CreateBitmap(D2D_SIZE_U { width, height }, None, 0, &properties)
            }
            .map_err(failed)
        };
        let target = bitmap(D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?;
        let readable = bitmap(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?;
        let size = page.Size().map_err(failed)?;
        let params = PDF_RENDER_PARAMS {
            SourceRect: D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: size.Width,
                bottom: size.Height,
            },
            DestinationWidth: width,
            DestinationHeight: height,
            BackgroundColor: D2D_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            IgnoreHighContrast: 1,
        };
        // SAFETY: drawing on this renderer's own context, into a bitmap of its own; the mapped
        // pixels are copied out before the bitmap is unmapped.
        unsafe {
            self.context.SetTarget(&target);
            self.context.BeginDraw();
            self.context.Clear(Some(&D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            }));
            let rendered = self
                .pdf
                .RenderPageToDeviceContext(page, &self.context, Some(&params));
            let ended = self.context.EndDraw(None, None);
            self.context.SetTarget(None::<&ID2D1Image>);
            rendered.and(ended).map_err(failed)?;
            readable
                .CopyFromBitmap(None, &target, None)
                .map_err(failed)?;
            let mapped = readable.Map(D2D1_MAP_OPTIONS_READ).map_err(failed)?;
            let bgra =
                std::slice::from_raw_parts(mapped.bits, mapped.pitch as usize * height as usize)
                    .to_vec();
            readable.Unmap().map_err(failed)?;
            Ok(Pixels {
                bgra,
                width,
                height,
                pitch: mapped.pitch,
            })
        }
    }
}

/// `text` as a nul-ended UTF-16 string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An A4 sheet on a 600 dpi printer with a sixth of an inch unprintable at each edge.
    fn a4_at_600() -> Paper {
        Paper {
            dpi: (600.0, 600.0),
            printable: (4760.0, 6814.0),
            physical: (4960.0, 7014.0),
            offset: (100.0, 100.0),
        }
    }

    #[test]
    fn a_page_smaller_than_the_paper_keeps_its_size_and_is_centred() {
        // A5, 148 x 210 mm, in 1/96 inch.
        let placed = place((559.37, 793.7), a4_at_600());
        assert_eq!((placed.width, placed.height), (3496, 4960));
        // Centred on the sheet, counted from the printable area.
        assert_eq!(placed.x, (4960 - 3496) / 2 - 100);
        assert_eq!(placed.y, (7014 - 4960) / 2 - 100);
        // Rendered at 300 dpi, half the printer's.
        assert_eq!((placed.render_width, placed.render_height), (1748, 2480));
    }

    #[test]
    fn a_page_as_large_as_the_sheet_shrinks_to_the_printable_area() {
        // A4 itself, 595 x 842 points.
        let placed = place((595.0 * 96.0 / 72.0, 842.0 * 96.0 / 72.0), a4_at_600());
        assert_eq!(placed.width, 4760, "the width is what limits it");
        assert!(placed.height <= 6814);
        assert_eq!(placed.x, 0);
        assert_eq!(
            placed.y,
            (f64::from(7014 - placed.height) / 2.0 - 100.0).round() as i32
        );
        // Its shape is kept.
        let shape = f64::from(placed.width) / f64::from(placed.height);
        assert!((shape - 595.0 / 842.0).abs() < 0.001);
    }

    #[test]
    fn a_landscape_page_on_portrait_paper_fits_across() {
        let placed = place((1122.5, 793.7), a4_at_600());
        assert_eq!(placed.width, 4760);
        assert!(placed.height < 6814);
    }

    #[test]
    fn a_coarse_printer_gets_its_own_resolution() {
        let paper = Paper {
            dpi: (150.0, 150.0),
            printable: (1240.0, 1754.0),
            physical: (1240.0, 1754.0),
            offset: (0.0, 0.0),
        };
        let placed = place((96.0, 96.0), paper);
        assert_eq!((placed.width, placed.render_width), (150, 150));
    }

    #[test]
    fn a_page_renders_in_software_on_white() {
        let document = load(&printing::sample_pdf(1)).unwrap();
        let page = document.GetPage(0).unwrap();
        // One pixel a point: the sample's frame is 4 points wide, 40 in from each edge.
        let pixels = Renderer::new().unwrap().render(&page, 595, 842).unwrap();
        assert_eq!((pixels.width, pixels.height), (595, 842));
        assert!(pixels.pitch >= 595 * 4);
        assert_eq!(pixels.bgra.len(), pixels.pitch as usize * 842);
        let at = |x: usize, y: usize| {
            let i = y * pixels.pitch as usize + x * 4;
            &pixels.bgra[i..i + 4]
        };
        assert_eq!(at(5, 5), [255, 255, 255, 255], "the margin is white");
        assert!(at(40, 421)[0] < 64, "the frame's left side is dark");
        assert_eq!(
            at(300, 421),
            [255, 255, 255, 255],
            "inside the frame is white"
        );
    }

    /// A process that drew with DXGI and printed must still exit: rendering on the graphics
    /// card made some drivers spin forever in the process's exit. Runs the helper below in a
    /// process of its own.
    #[test]
    #[allow(clippy::zombie_processes)] // A hung child is killed, never waited for: see below.
    fn a_process_that_printed_still_exits() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "printing_windows::tests::render_beside_dxgi",
                "--exact",
                "--include-ignored",
                "--quiet",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        while started.elapsed() < std::time::Duration::from_secs(60) {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "the helper failed: {status}");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Ended, not waited for: a process stuck in a driver may never be reaped, and waiting
        // would hang this test in its place.
        let _ = child.kill();
        panic!("the process did not exit after rendering");
    }

    /// The helper: a DXGI factory, as a window's drawing makes, then a page rendered on a
    /// thread that ends, as a print job's.
    #[test]
    #[ignore = "run by a_process_that_printed_still_exits"]
    fn render_beside_dxgi() {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
        let _factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.unwrap();
        std::thread::spawn(|| {
            let document = load(&printing::sample_pdf(1)).unwrap();
            let page = document.GetPage(0).unwrap();
            Renderer::new().unwrap().render(&page, 2480, 3508).unwrap();
        })
        .join()
        .unwrap();
    }

    #[test]
    fn windows_reads_the_sample_document() {
        let document = load(&printing::sample_pdf(3)).expect("loaded");
        assert_eq!(document.PageCount().unwrap(), 3);
        let size = document.GetPage(0).unwrap().Size().unwrap();
        // 595 x 842 points, in 1/96 inch.
        assert!((size.Width - 793.3).abs() < 1.0, "{}", size.Width);
        assert!((size.Height - 1122.7).abs() < 1.0, "{}", size.Height);
        assert!(matches!(
            load(b"%PDF-1.4 broken"),
            Err(PrintError::Failed(_))
        ));
    }

    /// Prints the sample document to Microsoft Print to PDF, into a file, without a dialog:
    /// the whole path from rendering to the printer's device context. Run by hand.
    #[test]
    #[ignore = "needs the Microsoft Print to PDF printer"]
    fn prints_to_microsoft_print_to_pdf() {
        use windows_sys::Win32::Graphics::Gdi::CreateDCW;
        let out = std::env::temp_dir().join("frus-print-check.pdf");
        let _ = std::fs::remove_file(&out);
        let printer = wide("Microsoft Print to PDF");
        // SAFETY: a printer's device context, deleted below.
        let hdc = unsafe {
            CreateDCW(
                std::ptr::null(),
                printer.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        assert!(!hdc.is_null(), "no Microsoft Print to PDF printer");
        let document = load(&printing::sample_pdf(3)).unwrap();
        let printed = print_document(hdc, "frus print check", &document, 2..=3, Some(&out));
        unsafe { DeleteDC(hdc) };
        printed.unwrap();
        let written = std::fs::read(&out).expect("the printer wrote the file");
        assert!(printing::is_pdf(&written));
        let pages = load(&written).unwrap().PageCount().unwrap();
        assert_eq!(pages, 2);
        eprintln!("printed {} bytes to {}", written.len(), out.display());
    }

    /// Opens the real dialog with the sample document. Run by hand.
    #[test]
    #[ignore = "opens the print dialog"]
    fn opens_the_print_dialog() {
        let outcome = print_with_dialog("frus print check", &printing::sample_pdf(3));
        eprintln!("outcome: {outcome:?}");
        assert!(outcome.is_ok());
    }
}
