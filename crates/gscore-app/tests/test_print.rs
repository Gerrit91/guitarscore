//! Printing (M21): the print window and what it hands over. A stand-in takes the jobs, so no
//! test reaches a real printer.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::{GuitarScoreApp, PrintJob, PrintSystem, Printer, Sides};

mod common;

/// A print system that keeps what it is given.
#[derive(Debug, Default)]
struct Kept {
    own_dialog: bool,
    printers: Vec<Printer>,
    fails: bool,
    jobs: Mutex<Vec<(PrintJob, usize, Vec<u8>)>>,
}

impl PrintSystem for Kept {
    fn has_own_dialog(&self) -> bool {
        self.own_dialog
    }

    fn printers(&self) -> Vec<Printer> {
        self.printers.clone()
    }

    fn print(&self, pdf: &[u8], job: &PrintJob, pages: usize) -> Result<String, String> {
        if self.fails {
            return Err("the printer is on fire".to_owned());
        }
        self.jobs
            .lock()
            .unwrap()
            .push((job.clone(), pages, pdf.to_vec()));
        Ok("Sent".to_owned())
    }
}

fn two_printers() -> Vec<Printer> {
    ["Office", "Attic"]
        .into_iter()
        .map(|name| Printer {
            name: name.to_lowercase(),
            label: format!("{name} printer"),
            default: name == "Attic",
        })
        .collect()
}

fn app(system: &Arc<Kept>, gpu: bool) -> Harness<'static, GuitarScoreApp> {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp");
    let builder = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .with_max_steps(64);
    let builder = if gpu { builder.wgpu() } else { builder };
    let system: Arc<dyn PrintSystem> = system.clone();
    let mut harness = builder.build_eframe(|cc| {
        let mut app = GuitarScoreApp::new(&cc.egui_ctx, Some(file));
        app.set_print_system(system);
        app
    });
    settle(&mut harness);
    harness
}

/// Runs frames until the background work is done.
fn settle(harness: &mut Harness<'static, GuitarScoreApp>) {
    let started = Instant::now();
    harness.run_steps(2);
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
}

fn open_window(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    settle(harness);
}

#[test]
fn the_print_window_prints_all_tracks_shown_on_the_default_printer() {
    let kept = Arc::new(Kept {
        printers: two_printers(),
        ..Kept::default()
    });
    let mut harness = app(&kept, false);
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label_contains("Print…").click();
    settle(&mut harness);
    harness.get_by_label("Print the pages").click();
    settle(&mut harness);
    assert!(
        harness.query_by_label("Print the pages").is_none(),
        "closed"
    );
    assert_eq!(harness.state().status(), Some("Sent"));
    assert_eq!(harness.state().settings().printer.as_deref(), Some("attic"));
    let jobs = kept.jobs.lock().unwrap();
    let [(job, pages, pdf)] = jobs.as_slice() else {
        panic!("one job: {}", jobs.len());
    };
    assert_eq!(job.printer.as_ref().unwrap().name, "attic");
    assert_eq!((job.copies, job.sides, job.shrink), (1, None, false));
    assert_eq!(job.title, "The Shelter");
    assert_eq!(job.paper_mm, (210, 297));
    assert!(*pages >= 1 && pdf.starts_with(b"%PDF-"));
}

#[test]
fn a_range_of_pages_and_the_other_choices_reach_the_printer() {
    let kept = Arc::new(Kept {
        printers: two_printers(),
        ..Kept::default()
    });
    let mut harness = app(&kept, false);
    // All tracks fill more pages than one track.
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("All tracks").click();
    settle(&mut harness);
    open_window(&mut harness);
    harness
        .get_by_role_and_label(Role::ComboBox, "Printer")
        .click();
    harness.run();
    harness.get_by_label("Office printer").click();
    harness.run();
    harness
        .get_by_role_and_label(Role::ComboBox, "Sides")
        .click();
    harness.run();
    harness
        .get_by_label("Both sides, turned over the long edge")
        .click();
    harness.run();
    harness.get_by_label("Shrink to fit the paper").click();
    harness.run();
    harness.get_by_label("From").click();
    harness.run();
    // The range starts as every page; typed, its last page is the second one.
    harness.get_by_label("Last page").focus();
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run();
    harness.get_by_label("Last page").type_text("2");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    harness.get_by_label("Print the pages").click();
    settle(&mut harness);
    let jobs = kept.jobs.lock().unwrap();
    let [(job, pages, _)] = jobs.as_slice() else {
        panic!("one job: {}", jobs.len());
    };
    assert_eq!(job.printer.as_ref().unwrap().name, "office");
    assert_eq!((job.sides, job.shrink), (Some(Sides::LongEdge), true));
    assert_eq!(*pages, 2, "only the first two pages");
}

#[test]
fn without_a_printer_nothing_can_be_printed_and_escape_closes() {
    let kept = Arc::new(Kept::default());
    let mut harness = app(&kept, false);
    open_window(&mut harness);
    harness.get_by_label("No printer found");
    harness.get_by_label("Print the pages").click();
    harness.run();
    assert!(kept.jobs.lock().unwrap().is_empty());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Print the pages").is_none());
}

#[test]
fn a_system_with_its_own_dialog_gets_the_score_at_once_and_a_failure_is_said() {
    let kept = Arc::new(Kept {
        own_dialog: true,
        ..Kept::default()
    });
    let mut harness = app(&kept, false);
    open_window(&mut harness);
    assert!(harness.query_by_label("Print the pages").is_none());
    assert_eq!(kept.jobs.lock().unwrap().len(), 1);

    let broken = Arc::new(Kept {
        own_dialog: true,
        fails: true,
        ..Kept::default()
    });
    let mut harness = app(&broken, false);
    open_window(&mut harness);
    harness.get_by_label_contains("Not printed: the printer is on fire");
}

/// The number of pages of a PDF and the width of its first one, in whole points.
fn pages_of(pdf: &[u8]) -> (usize, u32) {
    let text = String::from_utf8_lossy(pdf);
    let widths: Vec<u32> = text
        .split("/MediaBox [0 0 ")
        .skip(1)
        .filter_map(|rest| rest.split('.').next()?.parse().ok())
        .collect();
    (widths.len(), widths.first().copied().unwrap_or_default())
}

#[test]
fn two_pages_to_a_sheet_are_previewed_and_printed() {
    let kept = Arc::new(Kept {
        printers: two_printers(),
        ..Kept::default()
    });
    let mut harness = app(&kept, false);
    // Three pages with the plain spacing.
    harness.state_mut().view_mut().note_spacing = gscore_layout::NoteSpacing::PLAIN;
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("All tracks").click();
    settle(&mut harness);
    open_window(&mut harness);
    harness.get_by_label("Print preview: Page 1 of 3");
    harness.get_by_label("Next sheet").click();
    harness.run();
    harness.get_by_label("Print preview: Page 2 of 3");
    harness
        .get_by_role_and_label(Role::ComboBox, "Pages per sheet")
        .click();
    harness.run();
    harness.get_by_label("2 pages, side by side").click();
    harness.run();
    harness.get_by_label("Print preview: Sheet 2 of 2 (page 3)");
    harness.get_by_label("Previous sheet").click();
    harness.run();
    harness.get_by_label("Print preview: Sheet 1 of 2 (pages 1 to 2)");
    harness.get_by_label("Print the pages").click();
    settle(&mut harness);
    let jobs = kept.jobs.lock().unwrap();
    let [(_, pages, pdf)] = jobs.as_slice() else {
        panic!("one job: {}", jobs.len());
    };
    assert_eq!(*pages, 3);
    assert_eq!(pages_of(pdf), (2, 841), "two sheets of A4 turned sideways");
}

#[test]
fn landscape_lays_this_print_out_again_and_leaves_the_song_alone() {
    let kept = Arc::new(Kept {
        printers: two_printers(),
        ..Kept::default()
    });
    let mut harness = app(&kept, false);
    let setup = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().page_setup()
    };
    let before = setup(&harness);
    open_window(&mut harness);
    harness.get_by_label("Landscape").click();
    settle(&mut harness);
    harness.get_by_label("Print the pages").click();
    settle(&mut harness);
    let jobs = kept.jobs.lock().unwrap();
    let [(job, pages, pdf)] = jobs.as_slice() else {
        panic!("one job: {}", jobs.len());
    };
    assert_eq!(pages_of(pdf), (*pages, 841), "A4 turned sideways");
    assert_eq!(job.paper_mm, (210, 297), "the same paper in the tray");
    assert_eq!(setup(&harness), before);
    assert!(!harness.state().document().unwrap().is_dirty());
}

#[test]
fn the_page_layout_settings_open_from_the_print_window_and_its_preview_follows() {
    let kept = Arc::new(Kept {
        printers: two_printers(),
        ..Kept::default()
    });
    let mut harness = app(&kept, false);
    open_window(&mut harness);
    harness.get_by_label("Page layout settings…").click();
    harness.run();
    harness.get_by_label("Paper size");
    // Escape closes the settings first and leaves the print window.
    harness.key_press(Key::Escape);
    settle(&mut harness);
    assert!(harness.query_by_label("Paper size").is_none());
    harness.get_by_label("Print the pages");
    // On much smaller paper the song needs more pages: the preview follows.
    let pages = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .query_by_label("Print preview: Page 1 of 1")
            .is_some()
    };
    assert!(pages(&harness));
    let mut small = harness.state().document().unwrap().song().page_setup();
    (small.width_mm, small.height_mm) = (100, 100);
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(gscore_edit::Command::SetPageSetup { setup: small })
        .unwrap();
    settle(&mut harness);
    harness.run_steps(2);
    settle(&mut harness);
    assert!(!pages(&harness));
}

#[test]
fn the_toolbar_button_opens_the_print_window() {
    let kept = Arc::new(Kept {
        printers: two_printers(),
        ..Kept::default()
    });
    let mut harness = app(&kept, false);
    let save = harness.get_by_label("Save").rect();
    let print = harness.get_by_label("Print").rect();
    assert!(print.left() >= save.right(), "right of Save");
    assert!((print.center().y - save.center().y).abs() < 1.0);
    harness.get_by_label("Print").click();
    settle(&mut harness);
    harness.get_by_label("Print preview: Page 1 of 1");
}

#[test]
fn the_print_window_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let kept = Arc::new(Kept {
        printers: two_printers(),
        ..Kept::default()
    });
    let mut harness = app(&kept, true);
    open_window(&mut harness);
    harness.hover_at(egui::pos2(990.0, 690.0));
    harness.run();
    harness.snapshot("print_window");
    // Two pages of all tracks on a sheet.
    harness.key_press(Key::Escape);
    harness.run();
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("All tracks").click();
    settle(&mut harness);
    open_window(&mut harness);
    harness
        .get_by_role_and_label(Role::ComboBox, "Pages per sheet")
        .click();
    harness.run();
    harness.get_by_label("2 pages, side by side").click();
    harness.run();
    harness.hover_at(egui::pos2(990.0, 690.0));
    harness.run();
    harness.snapshot("print_window_two_pages");
}
