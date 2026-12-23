//! Printing: the printers this computer knows and handing a PDF to one of them.
//!
//! Linux and macOS print through CUPS (`craft-print`, which runs `lpstat` and `lp`), after
//! the app's own print window. The browser and Windows have a dialog of their own and skip
//! that window: the browser's print dialog opens on the PDF (on a phone the share sheet,
//! which prints it), and on Windows the PDF opens in the default viewer, to print from there. Everything goes through [`PrintSystem`], so a
//! test never reaches a real printer.

use std::sync::Arc;

/// A printer the system knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printer {
    /// The name the system knows it by.
    pub name: String,
    /// The name shown.
    pub label: String,
    /// Whether it is the system's default printer.
    pub default: bool,
}

/// Which sides of the paper are printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sides {
    /// One side of each sheet.
    One,
    /// Both sides, turned over the long edge (upright pages).
    LongEdge,
    /// Both sides, turned over the short edge (pages on their side).
    ShortEdge,
}

/// How a PDF is printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintJob {
    /// The printer (`None`: the system's default).
    pub printer: Option<Printer>,
    /// How many copies.
    pub copies: u32,
    /// Which sides are printed (`None`: as the printer is set up).
    pub sides: Option<Sides>,
    /// The score's paper, in millimetres: its short side, then its long one.
    pub paper_mm: (u16, u16),
    /// Print on the paper the printer is set to, larger pages made smaller to fit it,
    /// instead of asking for the score's paper.
    pub shrink: bool,
    /// The job's name in the print queue.
    pub title: String,
}

/// Where printing goes.
pub trait PrintSystem: std::fmt::Debug + Send + Sync {
    /// Whether it asks for the printer and the copies itself, so the app's print window is
    /// not shown.
    fn has_own_dialog(&self) -> bool;

    /// The printers there are. It may take seconds (printers on the network are asked).
    fn printers(&self) -> Vec<Printer>;

    /// Hands over `pdf`, which has `pages` pages: a message for the status bar, or why it
    /// was not printed.
    fn print(&self, pdf: &[u8], job: &PrintJob, pages: usize) -> Result<String, String>;
}

/// This computer's print system.
pub(crate) fn system() -> Arc<dyn PrintSystem> {
    #[cfg(test)]
    {
        Arc::new(NoPrinting)
    }
    #[cfg(not(test))]
    {
        Arc::new(SystemPrinting)
    }
}

/// The unit tests' print system: it has no printer and prints nothing.
#[cfg(test)]
#[derive(Debug)]
struct NoPrinting;

#[cfg(test)]
impl PrintSystem for NoPrinting {
    fn has_own_dialog(&self) -> bool {
        false
    }

    fn printers(&self) -> Vec<Printer> {
        Vec::new()
    }

    fn print(&self, _pdf: &[u8], _job: &PrintJob, _pages: usize) -> Result<String, String> {
        Err("tests do not print".to_owned())
    }
}

/// What this computer prints with.
#[cfg_attr(test, allow(dead_code))]
#[derive(Debug)]
struct SystemPrinting;

#[cfg(not(any(target_arch = "wasm32", target_os = "windows")))]
impl PrintSystem for SystemPrinting {
    fn has_own_dialog(&self) -> bool {
        false
    }

    fn printers(&self) -> Vec<Printer> {
        craft_print::printers()
            .into_iter()
            .map(|printer| Printer {
                label: if printer.description.trim().is_empty() {
                    // A CUPS queue name has underscores where its printer's has spaces.
                    printer.name.replace('_', " ")
                } else {
                    printer.description
                },
                name: printer.name,
                default: printer.default,
            })
            .collect()
    }

    fn print(&self, pdf: &[u8], job: &PrintJob, pages: usize) -> Result<String, String> {
        craft_print::submit(pdf, &cups_job(job)).map_err(|error| error.to_string())?;
        Ok(sent_text(job, pages))
    }
}

/// `job` as `craft-print` takes it.
#[cfg(not(any(target_arch = "wasm32", target_os = "windows")))]
fn cups_job(job: &PrintJob) -> craft_print::Job {
    craft_print::Job {
        printer: job.printer.as_ref().map(|printer| printer.name.clone()),
        copies: job.copies,
        duplex: job.sides.map(|sides| match sides {
            Sides::One => craft_print::Duplex::Off,
            Sides::LongEdge => craft_print::Duplex::LongEdge,
            Sides::ShortEdge => craft_print::Duplex::ShortEdge,
        }),
        scaling: if job.shrink {
            craft_print::Scaling::ShrinkToFit
        } else {
            craft_print::Scaling::Exact
        },
        // The score's paper by name: a printer set to another one (often Letter) would cut
        // the page, or wait for paper it does not have.
        options: if job.shrink {
            Vec::new()
        } else {
            vec![("media".to_owned(), media_name(job.paper_mm))]
        },
        title: job.title.clone(),
        ..craft_print::Job::default()
    }
}

/// CUPS's name for paper of `short` × `long` millimetres.
#[cfg(not(any(target_arch = "wasm32", target_os = "windows")))]
fn media_name((short, long): (u16, u16)) -> String {
    gscore_model::PaperSize::of(short, long).map_or_else(
        || format!("Custom.{short}x{long}mm"),
        |size| size.name().to_owned(),
    )
}

/// What the status bar says once `job` is in the print queue.
#[cfg(not(any(target_arch = "wasm32", target_os = "windows")))]
fn sent_text(job: &PrintJob, pages: usize) -> String {
    let printer = job
        .printer
        .as_ref()
        .map_or("the default printer", |printer| printer.label.as_str());
    let pages = match pages {
        1 => "1 page".to_owned(),
        pages => format!("{pages} pages"),
    };
    match job.copies {
        0 | 1 => format!("Sent {pages} to {printer}"),
        copies => format!("Sent {pages} to {printer} ({copies} copies)"),
    }
}

#[cfg(target_arch = "wasm32")]
impl PrintSystem for SystemPrinting {
    fn has_own_dialog(&self) -> bool {
        true
    }

    fn printers(&self) -> Vec<Printer> {
        Vec::new()
    }

    fn print(&self, pdf: &[u8], job: &PrintJob, _pages: usize) -> Result<String, String> {
        // A phone's browser cannot be relied on to print a PDF inside a page: an iPhone
        // prints its first page or an empty one. Its share sheet takes the whole PDF, and
        // printing is one of the choices there.
        if phone::is_touch_device() {
            return phone::share(pdf, &job.title);
        }
        craft_print::browser::print_pdf(pdf)?;
        Ok("Opened the browser's print dialog".to_owned())
    }
}

/// Printing on a phone or tablet: the PDF goes to the system's share sheet.
#[cfg(target_arch = "wasm32")]
mod phone {
    use js_sys::{Array, Function, Object, Reflect, Uint8Array};
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    /// Whether the main pointer is a finger.
    pub(super) fn is_touch_device() -> bool {
        call(
            &js_sys::global(),
            "matchMedia",
            &JsValue::from_str("(pointer: coarse)"),
        )
        .and_then(|query| Reflect::get(&query, &JsValue::from_str("matches")).ok())
        .and_then(|matches| matches.as_bool())
        .unwrap_or(false)
    }

    /// Opens the share sheet on `pdf`, or saves the file where there is none (or the
    /// browser refuses it, because too much time went by since the tap).
    pub(super) fn share(pdf: &[u8], title: &str) -> Result<String, String> {
        let name = format!("{}.pdf", title.replace(['/', '\\', ':'], "-"));
        let sheet = share_data(pdf, &name).and_then(|data| {
            let navigator: JsValue = web_sys::window()?.navigator().into();
            let can = call(&navigator, "canShare", &data)?;
            can.is_truthy()
                .then(|| call(&navigator, "share", &data))?
                .and_then(|promise| promise.dyn_into::<js_sys::Promise>().ok())
        });
        let Some(sheet) = sheet else {
            crate::tasks::download(&name, pdf)?;
            return Ok(format!("Saved {name}: print it from there"));
        };
        let pdf = pdf.to_vec();
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(error) = JsFuture::from(sheet).await {
                let reason = Reflect::get(&error, &JsValue::from_str("name"))
                    .ok()
                    .and_then(|name| name.as_string());
                // Closing the sheet is an answer, not a failure.
                if reason.as_deref() != Some("AbortError") {
                    let _ = crate::tasks::download(&name, &pdf);
                }
            }
        });
        Ok("Choose Print in the share sheet".to_owned())
    }

    /// What is shared: the file alone. With a text beside it a phone shares two things,
    /// and offers no printing.
    fn share_data(pdf: &[u8], name: &str) -> Option<JsValue> {
        let options = web_sys::FilePropertyBag::new();
        options.set_type("application/pdf");
        let parts = Array::of1(&Uint8Array::from(pdf));
        let file =
            web_sys::File::new_with_u8_array_sequence_and_options(&parts, name, &options).ok()?;
        let data = Object::new();
        Reflect::set(&data, &JsValue::from_str("files"), &Array::of1(&file)).ok()?;
        Some(data.into())
    }

    /// `object.name(argument)`, where the browser has such a function.
    fn call(object: &JsValue, name: &str, argument: &JsValue) -> Option<JsValue> {
        Reflect::get(object, &JsValue::from_str(name))
            .ok()?
            .dyn_into::<Function>()
            .ok()?
            .call1(object, argument)
            .ok()
    }
}

#[cfg(target_os = "windows")]
impl PrintSystem for SystemPrinting {
    fn has_own_dialog(&self) -> bool {
        true
    }

    fn printers(&self) -> Vec<Printer> {
        Vec::new()
    }

    fn print(&self, pdf: &[u8], job: &PrintJob, _pages: usize) -> Result<String, String> {
        let folder = std::env::temp_dir().join("GuitarScore print");
        let path = viewer_file::write(&folder, &job.title, pdf)?;
        // Explorer opens a file with the program the user chose for its kind. Its exit code
        // says nothing (it is 1 when all went well), so it is not waited for.
        std::process::Command::new("explorer.exe")
            .arg(&path)
            .spawn()
            .map_err(|error| format!("the PDF viewer could not be started: {error}"))?;
        Ok("Opened the PDF to print it from there".to_owned())
    }
}

/// The PDF files opened in a viewer for printing (Windows).
#[cfg(any(target_os = "windows", all(test, not(target_arch = "wasm32"))))]
mod viewer_file {
    use std::io::Write as _;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    /// How long a file is kept: its viewer may still show it, and the app cannot know.
    const KEPT: Duration = Duration::from_secs(24 * 60 * 60);
    /// The longest part of a title used as the file's name, in characters.
    const NAME_LENGTH: usize = 80;

    /// Writes `pdf` into `folder` under `title`'s name (a new file each time, as a viewer
    /// may hold the last one) and removes the PDF files written there more than a day ago.
    pub(super) fn write(folder: &Path, title: &str, pdf: &[u8]) -> Result<PathBuf, String> {
        let failed = |error: std::io::Error| format!("the PDF could not be written: {error}");
        std::fs::create_dir_all(folder).map_err(failed)?;
        remove_old(folder);
        let name = file_stem(title);
        for number in 1..1000 {
            let path = folder.join(match number {
                1 => format!("{name}.pdf"),
                number => format!("{name} ({number}).pdf"),
            });
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path);
            match file {
                Ok(mut file) => {
                    file.write_all(pdf).map_err(failed)?;
                    return Ok(path);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(failed(error)),
            }
        }
        Err("the PDF could not be written: too many files of that name".to_owned())
    }

    /// Removes `folder`'s PDF files older than [`KEPT`]. One that cannot go stays.
    fn remove_old(folder: &Path) {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let old = entry
                .metadata()
                .and_then(|data| data.modified())
                .is_ok_and(|time| time.elapsed().is_ok_and(|age| age > KEPT));
            if old && path.extension().is_some_and(|extension| extension == "pdf") {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    /// `title` as a file name Windows takes, without an extension.
    fn file_stem(title: &str) -> String {
        let safe: String = title
            .chars()
            .map(|character| match character {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
                other if other.is_control() => ' ',
                other => other,
            })
            .take(NAME_LENGTH)
            .collect();
        let safe = safe.trim().trim_end_matches('.').trim_end();
        // Some names are devices whatever their extension (CON, NUL, COM1).
        let device = ["con", "prn", "aux", "nul"]
            .iter()
            .any(|name| safe.eq_ignore_ascii_case(name))
            || (safe.len() == 4
                && ["com", "lpt"]
                    .iter()
                    .any(|name| safe.to_ascii_lowercase().starts_with(name)));
        if safe.is_empty() || device {
            format!("Score {safe}").trim_end().to_owned()
        } else {
            safe.to_owned()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_title_becomes_a_name_windows_takes() {
            for (title, name) in [
                ("Song", "Song"),
                ("AC/DC: \"Live\"?", "AC-DC- -Live--"),
                ("  dots...", "dots"),
                ("a\nb", "a b"),
                ("", "Score"),
                ("...", "Score"),
                ("con", "Score con"),
                ("LPT1", "Score LPT1"),
                ("Contact", "Contact"),
            ] {
                assert_eq!(file_stem(title), name, "{title:?}");
            }
            assert_eq!(file_stem(&"ä".repeat(300)).chars().count(), NAME_LENGTH);
        }

        #[test]
        fn every_print_writes_a_new_file_and_removes_old_ones() {
            let folder = std::env::temp_dir().join(format!("gscore-print-{}", std::process::id()));
            let first = write(&folder, "Song", b"one").unwrap();
            let second = write(&folder, "Song", b"two").unwrap();
            assert_ne!(first, second);
            assert_eq!(std::fs::read(&first).unwrap(), b"one");
            assert_eq!(std::fs::read(&second).unwrap(), b"two");
            let days_ago = crate::SystemTime::now() - 2 * KEPT;
            let other = folder.join("notes.txt");
            std::fs::write(&other, b"kept").unwrap();
            for path in [&first, &other] {
                let file = std::fs::File::options().append(true).open(path).unwrap();
                file.set_modified(days_ago).unwrap();
            }
            write(&folder, "Next", b"three").unwrap();
            assert!(!first.exists(), "an old PDF goes");
            assert!(second.exists() && other.exists(), "anything else stays");
            std::fs::remove_dir_all(folder).unwrap();
        }
    }
}

#[cfg(all(test, not(any(target_arch = "wasm32", target_os = "windows"))))]
mod tests {
    use super::*;

    #[test]
    fn a_job_reaches_the_print_command_as_chosen() {
        let mut job = PrintJob {
            printer: Some(Printer {
                name: "Office_1".to_owned(),
                label: "Office 1".to_owned(),
                default: false,
            }),
            copies: 2,
            sides: None,
            paper_mm: (210, 297),
            shrink: false,
            title: "Song".to_owned(),
        };
        let command = |job: &PrintJob| craft_print::lp_args(&cups_job(job)).join(" ");
        let text = command(&job);
        assert!(text.contains("-d Office_1 -n 2 -t Song"), "{text}");
        assert!(text.contains("fit-to-page=false"), "{text}");
        assert!(text.contains("media=A4"), "the score's paper: {text}");
        assert!(!text.contains("sides="), "the printer decides: {text}");
        assert_eq!(sent_text(&job, 3), "Sent 3 pages to Office 1 (2 copies)");
        for (sides, option) in [
            (Sides::One, "sides=one-sided"),
            (Sides::LongEdge, "sides=two-sided-long-edge"),
            (Sides::ShortEdge, "sides=two-sided-short-edge"),
        ] {
            job.sides = Some(sides);
            assert!(command(&job).contains(option), "{option}");
        }
        job.shrink = true;
        job.copies = 1;
        job.printer = None;
        let text = command(&job);
        assert!(text.contains("print-scaling=auto-fit"), "{text}");
        assert!(!text.contains("-d "), "{text}");
        assert!(!text.contains("media="), "the printer's paper: {text}");
        assert_eq!(media_name((216, 279)), "Letter");
        assert_eq!(media_name((200, 250)), "Custom.200x250mm");
        assert_eq!(sent_text(&job, 1), "Sent 1 page to the default printer");
    }
}
