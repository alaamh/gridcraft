//! The view-only lock in the app (`file.viewOnly`, `VIEW_ONLY_HIDES`, FINDINGS UPS-12 and UPS-14
//! in Ask AI): one command, after which there is no title bar (Search, Share, Save), no File tab
//! and no command search, whatever the address asked for and whatever key is pressed; and the
//! page hears whether a workbook it sent opened.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::rc::Rc;

use egui_kittest::kittest::Queryable;
use gridcraft_engine::Session;
use serde_json::json;

use crate::{Inbox, Services, SheetApp};

fn harness(app: SheetApp) -> egui_kittest::Harness<'static, SheetApp> {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    h
}

fn book() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("cell.set", json!({"cell": "A1", "input": "kept"})).unwrap();
    s
}

const HIDDEN: &[&str] = &["File", "Share", "Search commands"];

fn none_drawn(h: &egui_kittest::Harness<'static, SheetApp>) {
    for label in HIDDEN {
        assert!(h.query_all_by_label(label).next().is_none(), "{label} is drawn while view only");
    }
    assert!(h.state().backstage.is_none(), "the File tab is open");
    assert!(h.state().dialog.as_ref().is_none_or(|d| d.name != "commandSearch"), "the command search is open");
}

#[test]
fn unlocked_the_file_tab_share_and_the_search_are_there() {
    let h = harness(SheetApp::new(book(), Services::default()));
    for label in HIDDEN {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
}

#[test]
fn locked_there_is_no_title_bar_file_tab_or_command_search_and_nothing_brings_them_back() {
    let mut app = SheetApp::new(book(), Services::default());
    app.run("file.viewOnly", json!({})).unwrap();
    let mut h = harness(app);
    none_drawn(&h);
    // A host asking for the chrome back, the File view or the search, and the keys for them.
    h.state_mut().chrome = crate::Chrome { title_bar: true, file_tab: true };
    h.state_mut().open_backstage(crate::backstage::Page::Home);
    h.state_mut().open_dialog("commandSearch", json!({}));
    h.run_steps(3);
    none_drawn(&h);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::F);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Q);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    none_drawn(&h);
    // Typing into a cell changes nothing.
    let before = h.state().session.active().unwrap().wb.clone();
    h.event(egui::Event::Text("typed".into()));
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().wb.sheets[0].cells, before.sheets[0].cells, "the locked workbook changed");
}

/// What the page heard about each workbook it sent: (name, opened or why not).
type Heard = Rc<RefCell<Vec<(String, Result<(), String>)>>>;

#[test]
fn a_workbook_from_the_page_says_whether_it_opened() {
    let heard: Heard = Rc::default();
    let to = heard.clone();
    let inbox: Inbox = Default::default();
    let services = Services {
        inbox: Some(inbox.clone()),
        on_opened: Some(Box::new(move |name: &str, r: Result<(), &str>| to.borrow_mut().push((name.to_string(), r.map_err(str::to_string))))),
        ..Default::default()
    };
    let mut app = SheetApp::new(book(), services);
    inbox.lock().unwrap().push(("sent.csv".into(), b"a,b\n1,2\n".to_vec()));
    inbox.lock().unwrap().push(("junk.xlsx".into(), b"PK\x03\x04 not a workbook".to_vec()));
    app.poll_async_opens();
    let heard = heard.borrow().clone();
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert_eq!(heard[0], ("sent.csv".to_string(), Ok(())));
    assert!(heard[1].0 == "junk.xlsx" && heard[1].1.is_err(), "{heard:?}");
}
