//! The view-only lock (`file.viewOnly`): a host that shows a workbook to someone who may only
//! read it (Ask AI's file panel, its FINDINGS UPS-12) turns the lock on once, after it opens the
//! workbook. One command, where it took Protect Sheet on every sheet and Protect Workbook, each
//! with a password nobody sees.
//!
//! From then on, for every workbook of the session, open now or later:
//!
//! - every sheet is protected and the workbook's structure is protected, and they stay so:
//!   after every command any sheet a newly opened workbook brings is protected too;
//! - every command that is an undo step by kind is refused before it runs ([`refusal`]), and so
//!   are the changes that are not undo steps ([`EDITS_WITHOUT_UNDO`]): Undo and Redo, Save, Save
//!   As, the exports and Print, Cut, Close, recording or trusting scripts, the dictionary, hiding
//!   windows. Unprotecting a sheet or the workbook is an undo
//!   step, so nothing lifts the protection, with any password or none.
//!
//! Reading, selecting, moving between sheets, copying, finding, the views, zoom and calculation
//! stay. Nothing lifts the lock: no command turns it off, nothing in a workbook is read for it,
//! and a host that wants an editor starts a new session (in the browser, a new page load).

use std::sync::Arc;

use crate::cmd::CommandSpec;
use crate::{Json, Session, model};

/// Why a command is refused while the lock is on.
pub const VIEW_ONLY: &str = "the workbook is view only";

/// Commands that change a workbook, its file or its windows without being undo steps of their own.
/// Also refused: writing the workbook out in any form (Save As, the exports, Print), recording or
/// trusting scripts, and adding to the dictionary (RVW-758). The tests give every other command
/// that is not an undo step a verdict of its own.
pub const EDITS_WITHOUT_UNDO: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "edit.cut",
    "file.save",
    "file.saveAs",
    "file.exportCsv",
    "file.exportHtml",
    "file.exportPdf",
    "file.print",
    "file.close",
    "automate.recordActions",
    "automate.trustScripts",
    "macro.record",
    "review.addToDictionary",
    "view.hideWindow",
    "window.close",
];

/// Why the lock refuses command `spec` now, or `None` when it lets it run (or the lock is off).
pub fn refusal(s: &Session, spec: &CommandSpec) -> Option<&'static str> {
    if !s.view_only || spec.id == "file.viewOnly" {
        return None;
    }
    (spec.undoable || EDITS_WITHOUT_UNDO.contains(&spec.id)).then_some(VIEW_ONLY)
}

/// The protection a view-only sheet has: nothing but selecting.
fn read_only() -> model::SheetProtection {
    model::SheetProtection {
        password: None,
        legacy_password_hash: None,
        select_locked: true,
        select_unlocked: true,
        format_cells: false,
        format_columns: false,
        format_rows: false,
        insert_columns: false,
        insert_rows: false,
        delete_columns: false,
        delete_rows: false,
        sort: false,
        autofilter: false,
    }
}

impl Session {
    /// Whether the view-only lock is on.
    pub fn view_only(&self) -> bool {
        self.view_only
    }

    /// Turn the lock on for the rest of the session and protect every open workbook.
    pub(crate) fn lock_view_only(&mut self) {
        self.view_only = true;
        self.hold_view_only();
    }

    /// Every sheet of every open workbook protected, and its structure, if one is not.
    pub(crate) fn hold_view_only(&mut self) {
        if !self.view_only {
            return;
        }
        for d in &mut self.docs {
            let open = |wb: &model::Workbook| !wb.protected_structure || wb.sheets.iter().any(|sh| sh.protection.is_none());
            if !open(&d.wb) {
                continue;
            }
            let wb = Arc::make_mut(&mut d.wb);
            wb.protected_structure = true;
            for sh in &mut wb.sheets {
                if sh.protection.is_none() {
                    Arc::make_mut(sh).protection = Some(read_only());
                }
            }
            d.calc.rebuild(&d.wb);
        }
    }
}

/// `file.viewOnly`: the host's view-only lock. It only turns it on.
pub(crate) fn command(s: &mut Session, p: &Json) -> crate::Result<Json> {
    if p.as_object().is_some_and(|o| o.iter().any(|(k, v)| k != "on" || v != &Json::Bool(true))) {
        return Err(crate::EngineError::Other("the view-only lock takes no parameters and can't be lifted in this session".into()));
    }
    s.lock_view_only();
    Ok(serde_json::json!({"viewOnly": true}))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use crate::Session;

    /// Two sheets with values and an edit to undo, locked as a host locks it.
    fn locked() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("home.insertSheet", json!({"name": "Two"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": 0})).unwrap();
        s.execute("cell.set", json!({"cell": "A1", "input": "kept"})).unwrap();
        s.execute("cell.set", json!({"cell": "A2", "input": "undo me"})).unwrap();
        assert_eq!(s.execute("file.viewOnly", json!({})).unwrap(), json!({"viewOnly": true}));
        s
    }

    fn refused(s: &mut Session, id: &str, p: serde_json::Value) {
        let e = s.execute(id, p).expect_err(id).to_string();
        assert!(e.contains(super::VIEW_ONLY), "{id}: {e}");
    }

    #[test]
    fn one_command_protects_every_sheet_and_refuses_every_change() {
        let mut s = locked();
        let before = s.doc().unwrap().wb.clone();
        assert!(s.view_only());
        assert!(before.protected_structure);
        assert!(before.sheets.iter().all(|sh| sh.protection.is_some()), "every sheet is protected");
        for sheet in [0, 1] {
            s.execute("sheet.activate", json!({"sheet": sheet})).unwrap();
            refused(&mut s, "cell.set", json!({"cell": "B1", "input": "x"}));
        }
        s.execute("sheet.activate", json!({"sheet": 0})).unwrap();
        for (id, p) in [
            ("edit.undo", json!({})),
            ("edit.redo", json!({})),
            ("edit.cut", json!({})),
            ("edit.paste", json!({})),
            ("file.save", json!({})),
            ("file.close", json!({})),
            ("home.insertSheet", json!({"name": "Three"})),
            ("review.unprotectSheet", json!({})),
            ("review.unprotectSheet", json!({"password": ""})),
            ("review.protectWorkbook", json!({"on": false})),
            ("range.setValues", json!({"range": "C1", "values": [[1]]})),
        ] {
            refused(&mut s, id, p);
        }
        assert!(s.execute("file.viewOnly", json!({"on": false})).is_err(), "the lock is turned off");
        let after = &s.doc().unwrap().wb;
        assert_eq!(after.sheets.len(), 2);
        assert_eq!(s.doc().unwrap().wb.sheet(0).map(|sh| sh.protection.is_some()), Some(true));
        assert_eq!(after.sheets[0].cells, before.sheets[0].cells, "the locked workbook changed");
    }

    #[test]
    fn reading_moving_and_the_views_still_run() {
        let mut s = locked();
        for (id, p) in [
            ("selection.set", json!({"range": "A1:B2"})),
            ("edit.copy", json!({})),
            ("sheet.next", json!({})),
            ("sheet.previous", json!({})),
            ("edit.find", json!({"what": "kept"})),
            ("formulas.calculateNow", json!({})),
            ("file.saveBytes", json!({})),
        ] {
            s.execute(id, p).unwrap_or_else(|e| panic!("{id}: {e}"));
        }
    }

    #[test]
    fn a_workbook_opened_after_it_is_protected_too() {
        let mut s = locked();
        s.execute("file.new", json!({})).unwrap();
        let wb = &s.doc().unwrap().wb;
        assert!(wb.protected_structure && wb.sheets.iter().all(|sh| sh.protection.is_some()), "the new workbook");
        refused(&mut s, "cell.set", json!({"cell": "A1", "input": "x"}));
    }

    /// Every command that is not an undo step and that the lock lets run on purpose: reading,
    /// selecting, moving, the views and dialogs, calculation, copying, a new or opened workbook
    /// (protected as it opens) and the bytes the host asks for.
    const READS: &[&str] = &[
        "file.new",
        "file.open",
        "file.viewOnly",
        "file.saveBytes",
        "file.options",
        "file.printPreview",
        "window.activate",
        "window.list",
        "selection.set",
        "selection.move",
        "selection.next",
        "selection.nextCorner",
        "edit.selectAll",
        "selection.currentRegion",
        "selection.row",
        "selection.column",
        "edit.goTo",
        "edit.goToSpecial",
        "edit.copy",
        "edit.clearClipboard",
        "edit.find",
        "edit.beginEdit",
        "sheet.activate",
        "sheet.next",
        "sheet.previous",
        "insert.chartRecommendations",
        "control.list",
        "data.validate",
        "data.circleInvalid",
        "formulas.functions",
        "formulas.nameManager",
        "formulas.tracePrecedents",
        "formulas.traceDependents",
        "formulas.traceError",
        "formulas.selectPrecedents",
        "formulas.selectDependents",
        "formulas.removeArrows",
        "formulas.errorChecking",
        "formulas.evaluateFormula",
        "formulas.evaluate",
        "formulas.calculateNow",
        "formulas.calculateSheet",
        "review.workbookStatistics",
        "review.checkAccessibility",
        "review.previousComment",
        "review.nextComment",
        "review.showComments",
        "review.showAllNotes",
        "view.formulaBar",
        "view.statusBar",
        "document.inspect",
        "sheet.read",
        "cell.get",
        "sheet.cells",
        "selection.stats",
        "history.list",
        "app.commands",
        "arrange.selectionPane",
        "view.normal",
        "view.pageLayout",
        "view.pageBreakPreview",
        "view.customViews",
        "view.split",
        "view.newWindow",
        "view.arrangeAll",
        "view.unhideWindow",
        "view.switchWindows",
        "view.ruler",
        "view.showPageBreaks",
        "view.macros",
        "data.queriesConnections",
        "automate.allScripts",
        "automate.stopAction",
        "home.addIns",
        "formulas.recentlyUsed",
        "formulas.financial",
        "formulas.logical",
        "formulas.text",
        "formulas.dateTime",
        "formulas.lookupReference",
        "formulas.mathTrig",
        "formulas.moreFunctions",
        "formulas.watchWindow",
        "macro.list",
        "macro.get",
        "macro.check",
        "draw.pen",
        "draw.eraser",
        "draw.lasso",
        "review.spelling",
        "review.thesaurus",
        "pivot.fields",
        "pivot.fieldList",
        "pivot.list",
        "data.scenarioManager",
        "data.validationList",
        "view.zoom",
        "view.zoom100",
        "view.zoomToSelection",
    ];

    /// Every registered command has a verdict under the lock (RVW-758): refused as an undo step,
    /// refused by name, or let run on purpose. A new command must be put in one of them.
    #[test]
    fn every_command_has_a_verdict_under_the_lock() {
        let s = locked();
        for spec in crate::cmd::command_specs() {
            let refused = super::refusal(&s, spec).is_some();
            let allowed = READS.contains(&spec.id);
            assert!(refused != allowed, "{}: refused {refused}, in READS {allowed}", spec.id);
        }
        for id in READS {
            assert!(crate::cmd::command_specs().iter().any(|c| c.id == *id), "{id} is not a command");
        }
    }

    #[test]
    fn scripts_exports_and_the_dictionary_are_refused() {
        let mut s = locked();
        for id in [
            "macro.record",
            "automate.trustScripts",
            "review.addToDictionary",
            "file.saveAs",
            "file.exportCsv",
            "file.exportHtml",
            "file.exportPdf",
            "file.print",
        ] {
            refused(&mut s, id, json!({}));
        }
    }

    #[test]
    fn unlocked_the_same_edits_run() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        assert!(!s.view_only());
    }
}
