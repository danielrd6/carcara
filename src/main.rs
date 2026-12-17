// Hide the console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod formula;
mod graph;
mod graphfile;
mod i18n;
mod nlfit;
mod plot;
mod regdialog;
mod regress;
mod sheet;

use fltk::{
    app, dialog,
    draw,
    enums::{Align, CallbackTrigger, Color, Event, Font, FrameType, Key, Shortcut},
    frame::Frame,
    group::Flex,
    input::Input,
    menu::{MenuBar, MenuFlag},
    prelude::*,
    table::{Table, TableContext},
    window::Window,
};
use formula::{col_name, CellRef, Value};
use i18n::Lang;
use sheet::Sheet;
use std::{cell::RefCell, path::PathBuf, rc::Rc};

const ROWS_MIN: usize = 1000;
pub(crate) const COLS: usize = 52; // A..AZ
const FONT_SIZE: i32 = 14;
const ROW_H: i32 = 22;
const COL_W: i32 = 90;

const C_SEL: Color = Color::from_hex(0xcce0ff);
const C_CURSOR: Color = Color::from_hex(0x1a56db);
const C_GRID: Color = Color::from_hex(0xd4d4d4);
const C_HEAD: Color = Color::from_hex(0xeeeeee);
const C_HEAD_SEL: Color = Color::from_hex(0xc8d4e8);
const C_ERR: Color = Color::from_hex(0xc00000);

type Change = Vec<(CellRef, String)>;

struct App {
    sheet: Sheet,
    cur: CellRef,
    anchor: CellRef,
    editing: bool,
    dragging: bool,
    file: Option<PathBuf>,
    dirty: bool,
    undo: Vec<Change>,
    redo: Vec<Change>,
    /// Last internal copy: (top-left of source, text put on clipboard).
    clip: Option<(CellRef, String)>,
    lang: Lang,
    /// One-off message for the status bar, cleared by the next key or click.
    notice: Option<String>,
    /// The graphs as last saved or opened (see `graph_state`), to tell
    /// whether they have changed since.
    saved_graphs: String,
}

#[derive(Clone)]
struct Ui {
    win: Window,
    menu: MenuBar,
    table: Table,
    editor: Input,
    fbar: Input,
    name: Frame,
    status: Frame,
    graphs: Rc<RefCell<Vec<graph::GraphWin>>>,
    graph_count: Rc<RefCell<usize>>,
}

type St = Rc<RefCell<App>>;

impl App {
    fn sel(&self) -> (CellRef, CellRef) {
        (
            CellRef::new(self.cur.row.min(self.anchor.row), self.cur.col.min(self.anchor.col)),
            CellRef::new(self.cur.row.max(self.anchor.row), self.cur.col.max(self.anchor.col)),
        )
    }

    fn in_sel(&self, r: usize, c: usize) -> bool {
        let (a, b) = self.sel();
        r >= a.row && r <= b.row && c >= a.col && c <= b.col
    }

    /// Apply a batch of edits as one undoable step.
    fn apply(&mut self, ch: Change) {
        if ch.is_empty() {
            return;
        }
        let old: Change = ch.iter().map(|(r, _)| (*r, self.sheet.input(*r).to_string())).collect();
        self.sheet.set_many(ch);
        self.undo.push(old);
        self.redo.clear();
        self.dirty = true;
    }

    fn undo_redo(&mut self, is_undo: bool) {
        let stack = if is_undo { self.undo.pop() } else { self.redo.pop() };
        if let Some(ch) = stack {
            let back: Change = ch.iter().map(|(r, _)| (*r, self.sheet.input(*r).to_string())).collect();
            if let Some((r, _)) = ch.first() {
                self.cur = *r;
                self.anchor = *r;
            }
            self.sheet.set_many(ch);
            if is_undo { self.redo.push(back) } else { self.undo.push(back) }
            self.dirty = true;
        }
    }
}

// ------------------------------------------------------------------ UI sync

/// The graphs as saved in the file, in order, with whether each window is open.
fn graph_specs(ui: &Ui) -> Vec<(plot::PlotSpec, bool)> {
    let mut g: Vec<(usize, plot::PlotSpec, bool)> = ui.graphs.borrow().iter().map(|g| (g.number, g.spec.borrow().clone(), g.win.shown())).collect();
    g.sort_by_key(|x| x.0);
    g.into_iter().map(|(_, s, o)| (s, o)).collect()
}

/// The graphs' content, for "unsaved changes": opening or closing a graph
/// window doesn't count as a change.
fn graph_state(ui: &Ui) -> String {
    let specs: Vec<_> = graph_specs(ui).into_iter().map(|(s, _)| (s, true)).collect();
    graphfile::to_lines(&specs).join("\n")
}

/// Changes since the file was saved or opened, in the sheet or the graphs.
fn modified(s: &App, ui: &Ui) -> bool {
    s.dirty || graph_state(ui) != s.saved_graphs
}

fn set_title(s: &App, ui: &Ui) {
    let title = format!(
        "{}{} — carcará",
        if modified(s, ui) { "*" } else { "" },
        s.file.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or(s.lang.t().untitled.into())
    );
    ui.win.clone().set_label(&title);
}

/// A graph was made, changed or deleted: update the title (unsaved changes)
/// and, once the current event is handled, the Graph menu.
pub(crate) fn graphs_changed(st: &St, ui: &Ui) {
    if let Ok(s) = st.try_borrow() {
        set_title(&s, ui);
    }
    let (st, ui) = (st.clone(), ui.clone());
    app::add_timeout3(0.0, move |_| build_menu(&st, &ui));
}

/// Close and forget every graph (File → New / Open).
fn remove_graphs(ui: &Ui) {
    // take them out first: hiding a window can deliver events at once
    // (Windows, macOS), and those may need the list
    let gone: Vec<graph::GraphWin> = ui.graphs.borrow_mut().drain(..).collect();
    for g in gone {
        let mut w = g.win.clone();
        w.hide();
        app::add_timeout3(0.0, move |_| Window::delete(w.clone()));
    }
    *ui.graph_count.borrow_mut() = 0;
}

fn refresh(s: &App, ui: &mut Ui) {
    ui.name.set_label(&s.cur.name());
    if !s.editing {
        ui.fbar.set_value(s.sheet.input(s.cur));
    }
    let (rows, _) = s.sheet.extent();
    let want = (rows + 100).max(ROWS_MIN) as i32;
    if ui.table.rows() < want {
        ui.table.set_rows(want);
    }
    ui.status.set_label(&status_text(s));
    // live update: every open graph is redrawn from the current sheet
    let views: Vec<Frame> = match ui.graphs.try_borrow() {
        Ok(gs) => gs.iter().filter(|g| g.win.shown()).map(|g| g.view.clone()).collect(),
        Err(_) => Vec::new(),
    };
    for mut v in views {
        v.redraw();
    }
    set_title(s, ui);
    ui.table.redraw();
}

fn status_text(s: &App) -> String {
    let t = s.lang.t();
    if let Some(n) = &s.notice {
        return n.clone();
    }
    let (a, b) = s.sel();
    if a == b {
        if let Some(e) = s.sheet.parse_error(s.cur) {
            return format!("{}: {}", t.formula_error, s.lang.parse_error(e));
        }
        return match s.sheet.get(s.cur) {
            Value::Error(e) => format!("{}  {}", e, s.lang.error_hint(e)),
            Value::Text(x) if formula::looks_like_comma_decimal(&x) => t.comma_hint.to_string(),
            _ => String::new(),
        };
    }
    let mut nums = Vec::new();
    for r in a.row..=b.row {
        for c in a.col..=b.col {
            if let Value::Number(x) = s.sheet.get(CellRef::new(r, c)) {
                nums.push(x);
            }
        }
    }
    let mut out = format!("{}:{}  ({} × {})", a.name(), b.name(), b.row - a.row + 1, b.col - a.col + 1);
    if !nums.is_empty() {
        let n = nums.len() as f64;
        let sum: f64 = nums.iter().sum();
        out += &format!(
            "    {}: {}   {}: {}   {}: {}",
            t.count,
            nums.len(),
            t.sum,
            formula::format_number(sum),
            t.mean,
            formula::format_number(sum / n)
        );
    }
    out
}

/// Scroll so the cursor cell is visible.
/// Computed from the table geometry, so it also handles columns of
/// different widths.
fn ensure_visible(s: &App, t: &mut Table) {
    const SB: i32 = 18; // scrollbar allowance
    let (r, c) = (s.cur.row as i32, s.cur.col as i32);

    let top = t.row_position();
    let n_rows = ((t.h() - t.col_header_height() - SB) / ROW_H).max(1);
    if r < top {
        t.set_row_position(r);
    } else if r >= top + n_rows {
        t.set_row_position(r - n_rows + 1);
    }

    let left = t.col_position();
    let avail = t.w() - t.row_header_width() - SB;
    if c < left {
        t.set_col_position(c);
    } else {
        // columns may have different widths: find the leftmost column that
        // still lets column c fit completely
        let mut width = 0;
        let mut new_left = c;
        while new_left >= 0 {
            width += t.col_width(new_left);
            if width > avail {
                new_left += 1;
                break;
            }
            new_left -= 1;
        }
        let new_left = new_left.clamp(0, c);
        if new_left > left {
            t.set_col_position(new_left);
        }
    }
}

fn cell_at(t: &Table, x: i32, y: i32) -> Option<CellRef> {
    // Only the data area counts: cells partly hidden under a scrollbar must
    // not steal clicks meant for the scrollbar. (Both scrollbars are always
    // shown, since the sheet is always larger than the window.)
    let sb = if t.scrollbar_size() > 0 { t.scrollbar_size() } else { app::scrollbar_size() };
    let inside = x >= t.x() + t.row_header_width()
        && x < t.x() + t.w() - sb
        && y >= t.y() + t.col_header_height()
        && y < t.y() + t.h() - sb;
    if !inside {
        return None;
    }
    // Note the order: (top row, bottom row, left col, right col).
    let (rt, rb, cl, cr) = t.visible_cells();
    for r in rt.max(0)..=rb {
        for c in cl.max(0)..=cr {
            if let Some((cx, cy, cw, ch)) = t.find_cell(TableContext::Cell, r, c) {
                if x >= cx && x < cx + cw && y >= cy && y < cy + ch {
                    return Some(CellRef::new(r as usize, c as usize));
                }
            }
        }
    }
    None
}

// ------------------------------------------------------------------ editing

fn begin_edit(s: &mut App, ui: &mut Ui, initial: Option<&str>) {
    ensure_visible(s, &mut ui.table);
    let Some((x, y, w, h)) = ui.table.find_cell(TableContext::Cell, s.cur.row as i32, s.cur.col as i32) else {
        return;
    };
    s.editing = true;
    let text = initial.map(|t| t.to_string()).unwrap_or_else(|| s.sheet.input(s.cur).to_string());
    ui.editor.resize(x, y, w.max(160), h);
    ui.editor.set_value(&text);
    ui.fbar.set_value(&text);
    ui.editor.show();
    let _ = ui.editor.take_focus();
    let n = text.len() as i32;
    let _ = ui.editor.set_position(n);
    let _ = ui.editor.set_mark(n);
}

/// Finish in-cell editing. `commit` = keep the typed text.
fn end_edit(s: &mut App, ui: &mut Ui, commit: bool) {
    if !s.editing {
        return;
    }
    s.editing = false;
    ui.editor.hide();
    if commit {
        let v = ui.editor.value();
        if v != s.sheet.input(s.cur) {
            s.apply(vec![(s.cur, v)]);
        }
    }
    let _ = ui.table.take_focus();
}

fn move_cur(s: &mut App, ui: &mut Ui, dr: i64, dc: i64, extend: bool) {
    let r = (s.cur.row as i64 + dr).clamp(0, ui.table.rows() as i64 - 1) as usize;
    let c = (s.cur.col as i64 + dc).clamp(0, COLS as i64 - 1) as usize;
    s.cur = CellRef::new(r, c);
    if !extend {
        s.anchor = s.cur;
    }
    ensure_visible(s, &mut ui.table);
}

// ------------------------------------------------------------------ commands

fn copy(s: &mut App, cut: bool) {
    let (a, b) = s.sel();
    let text = s.sheet.to_tsv(a, b);
    app::copy(&text);
    s.clip = Some((a, text));
    if cut {
        clear_sel(s);
    }
}

fn clear_sel(s: &mut App) {
    let (a, b) = s.sel();
    let mut ch = Vec::new();
    for r in a.row..=b.row {
        for c in a.col..=b.col {
            let k = CellRef::new(r, c);
            if !s.sheet.input(k).is_empty() {
                ch.push((k, String::new()));
            }
        }
    }
    s.apply(ch);
}

/// Paste onto the selection (see `sheet::paste_plan` for the rules). If the
/// text is our own last copy, relative references move with each cell.
fn paste(s: &mut App, text: &str) {
    let src = match &s.clip {
        Some((src, t)) if t.trim_end() == text.trim_end() => Some(*src),
        _ => None,
    };
    let (a, b) = s.sel();
    let (edits, end) = sheet::paste_plan(text, src, a, b, COLS);
    if edits.is_empty() {
        return;
    }
    s.apply(edits);
    // cursor at the top-left, pasted area selected
    s.cur = a;
    s.anchor = end;
}

/// Ctrl+D / Ctrl+R: copy the first row (column) of the selection over the rest,
/// shifting relative references. With a single cell, copy from above (left).
fn fill(s: &mut App, down: bool) {
    let (mut a, b) = s.sel();
    if down && a.row == b.row {
        if a.row == 0 {
            return;
        }
        a.row -= 1;
    }
    if !down && a.col == b.col {
        if a.col == 0 {
            return;
        }
        a.col -= 1;
    }
    let mut ch = Vec::new();
    if down {
        for c in a.col..=b.col {
            let src = s.sheet.input(CellRef::new(a.row, c)).to_string();
            for r in a.row + 1..=b.row {
                ch.push((CellRef::new(r, c), formula::shift_refs(&src, (r - a.row) as i64, 0)));
            }
        }
    } else {
        for r in a.row..=b.row {
            let src = s.sheet.input(CellRef::new(r, a.col)).to_string();
            for c in a.col + 1..=b.col {
                ch.push((CellRef::new(r, c), formula::shift_refs(&src, 0, (c - a.col) as i64)));
            }
        }
    }
    s.apply(ch);
}

fn confirm_discard(s: &App, ui: &Ui) -> bool {
    if !modified(s, ui) {
        return true;
    }
    let t = s.lang.t();
    // FLTK's second button is the Enter default: make that the safe "Cancel".
    dialog::choice2_default(t.unsaved, t.discard, t.cancel, "") == Some(0)
}

/// Simple modal message box with a translated "Close" button.
fn info(s: &App, msg: &str) {
    use fltk::button::Button;
    draw::set_font(Font::Helvetica, FONT_SIZE);
    let (tw, th) = draw::measure(msg, false);
    let (w, h) = ((tw + 40).max(300), th + 80);
    let mut win = Window::default().with_size(w, h).with_label("carcará");
    let mut text = Frame::new(20, 15, tw, th, None);
    text.set_label(msg);
    text.set_align(Align::Left | Align::Top | Align::Inside);
    let mut ok = Button::new(w - 110, h - 45, 90, 30, None);
    ok.set_label(s.lang.t().close);
    win.end();
    win.make_modal(true);
    win.show();
    let mut w2 = win.clone();
    ok.set_callback(move |_| w2.hide());
    let _ = ok.take_focus();
    while win.shown() {
        app::wait();
    }
}

/// Translate the buttons of FLTK's built-in dialogs.
fn apply_dialog_labels(l: Lang) {
    let t = l.t();
    dialog::set_close_label(t.close);
    dialog::set_cancel_label(t.cancel);
}

fn save(s: &mut App, ui: &Ui, save_as: bool) {
    let path = match (&s.file, save_as) {
        (Some(p), false) => p.clone(),
        _ => {
            let mut d = dialog::NativeFileChooser::new(dialog::NativeFileChooserType::BrowseSaveFile);
            d.set_filter(&format!("{}\t*.csv", s.lang.t().csv_files));
            d.set_option(dialog::NativeFileChooserOptions::SaveAsConfirm);
            d.show();
            let mut p = d.filename();
            if p.as_os_str().is_empty() {
                return;
            }
            if p.extension().is_none() {
                p.set_extension("csv");
            }
            p
        }
    };
    let text = s.sheet.to_csv_with(&graphfile::to_lines(&graph_specs(ui)));
    match std::fs::write(&path, text) {
        Ok(()) => {
            s.file = Some(path);
            s.dirty = false;
            s.saved_graphs = graph_state(ui);
        }
        Err(e) => info(s, &format!("{}\n{}", s.lang.t().cant_save, e)),
    }
}

/// File → Open. Returns the graphs read from the file, which the caller
/// opens once the app state is no longer borrowed.
fn open(s: &mut App, ui: &Ui) -> Option<Vec<(plot::PlotSpec, bool)>> {
    if !confirm_discard(s, ui) {
        return None;
    }
    let mut d = dialog::NativeFileChooser::new(dialog::NativeFileChooserType::BrowseFile);
    d.set_filter(&format!("{}\t*.{{csv,txt,tsv,dat}}", s.lang.t().text_files));
    d.show();
    let p = d.filename();
    if p.as_os_str().is_empty() {
        return None;
    }
    match std::fs::read(&p) {
        Ok(bytes) => {
            // Accept UTF-8, and fall back to Latin-1 (common in Brazilian Windows exports).
            let text = match String::from_utf8(bytes) {
                Ok(t) => t,
                Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
            };
            let graphs = load(s, &text);
            s.file = Some(p);
            s.dirty = false;
            s.undo.clear();
            s.redo.clear();
            s.cur = CellRef::new(0, 0);
            s.anchor = s.cur;
            Some(graphs)
        }
        Err(e) => {
            info(s, &format!("{}\n{}", s.lang.t().cant_open, e));
            None
        }
    }
}

fn load(s: &mut App, text: &str) -> Vec<(plot::PlotSpec, bool)> {
    let (n, lines) = s.sheet.load_text_with_graphs(text.trim_start_matches('\u{feff}'));
    if n > 0 {
        s.notice = Some(s.lang.t().converted_commas.replace("{}", &n.to_string()));
    }
    graphfile::from_lines(&lines)
}

// ------------------------------------------------------------------ menu

/// (Re)build the whole menu bar in the current language.
fn build_menu(st: &St, ui: &Ui) {
    let lang = st.borrow().lang;
    let t = lang.t();
    let mut menu = ui.menu.clone();
    menu.clear();

    let add = |menu: &mut MenuBar, path: String, sc: Shortcut, flag: MenuFlag, f: fn(&mut App, &mut Ui)| {
        let st = st.clone();
        let mut ui = ui.clone();
        menu.add(&path, sc, flag, move |_| {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            end_edit(&mut s, &mut ui, true);
            s.notice = None;
            f(&mut s, &mut ui);
            refresh(&s, &mut ui);
        });
    };
    // ⌘ on macOS, Ctrl on Windows and Linux
    let cmd = Shortcut::Command;
    let n = MenuFlag::Normal;
    let div = MenuFlag::MenuDivider;
    let f = |item: &str| format!("{}/{}", t.m_file, item);
    let e = |item: &str| format!("{}/{}", t.m_edit, item);

    {
        let st = st.clone();
        let mut ui = ui.clone();
        menu.add(&f(t.m_new), cmd | 'n', n, move |_| {
            {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                end_edit(&mut s, &mut ui, true);
                s.notice = None;
                if !confirm_discard(&s, &ui) {
                    return;
                }
                s.sheet.clear();
                s.file = None;
                s.dirty = false;
                s.undo.clear();
                s.redo.clear();
                remove_graphs(&ui);
                s.saved_graphs = graph_state(&ui);
                refresh(&s, &mut ui);
            }
            graphs_changed(&st, &ui);
        });
    }
    {
        let st = st.clone();
        let mut ui = ui.clone();
        menu.add(&f(t.m_open), cmd | 'o', n, move |_| {
            let graphs = {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                end_edit(&mut s, &mut ui, true);
                s.notice = None;
                open(&mut s, &ui)
            };
            if let Some(graphs) = graphs {
                remove_graphs(&ui);
                for (spec, show) in graphs {
                    graph::open_window(&st, &ui, spec, show);
                }
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.saved_graphs = graph_state(&ui);
                }
                graphs_changed(&st, &ui);
                let _ = ui.table.take_focus();
            }
            if let Ok(s) = st.try_borrow() {
                refresh(&s, &mut ui);
            }
        });
    }
    add(&mut menu, f(t.m_save), cmd | 's', n, |s, ui| save(s, ui, false));
    add(&mut menu, f(t.m_save_as), cmd | Shortcut::Shift | 's', div, |s, ui| save(s, ui, true));
    add(&mut menu, f(t.m_quit), cmd | 'q', n, |s, ui| {
        if confirm_discard(s, ui) {
            ui.win.hide();
            app::quit(); // also closes any graph windows
        }
    });
    add(&mut menu, e(t.m_undo), cmd | 'z', n, |s, _| s.undo_redo(true));
    add(&mut menu, e(t.m_redo), cmd | 'y', div, |s, _| s.undo_redo(false));
    add(&mut menu, e(t.m_cut), cmd | 'x', n, |s, _| copy(s, true));
    add(&mut menu, e(t.m_copy), cmd | 'c', n, |s, _| copy(s, false));
    {
        let table = ui.table.clone();
        menu.add(&e(t.m_paste), cmd | 'v', n, move |_| app::paste_text(&table));
    }
    add(&mut menu, e(t.m_delete), Shortcut::None, div, |s, _| clear_sel(s));
    add(&mut menu, e(t.m_fill_down), cmd | 'd', n, |s, _| fill(s, true));
    add(&mut menu, e(t.m_fill_right), cmd | 'r', n, |s, _| fill(s, false));

    {
        let st = st.clone();
        let mut ui = ui.clone();
        let has_graphs = !ui.graphs.borrow().is_empty();
        menu.add(&format!("{}/{}", t.m_graph, t.m_new_graph), cmd | 'g', if has_graphs { div } else { n }, move |_| {
            let (a, b) = {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                end_edit(&mut s, &mut ui, true);
                s.sel()
            };
            graph::new_graph(&st, &ui, a, b);
        });
    }
    // one entry per graph of the file, open or closed: shows its window
    {
        let mut entries: Vec<(usize, String)> = ui.graphs.borrow().iter().map(|g| (g.number, g.title(lang))).collect();
        entries.sort_by_key(|e| e.0);
        for (number, title) in entries {
            // in menu paths '/' starts a submenu, '\\' escapes and '&' marks a shortcut letter
            let label = format!("{}: {}", number, title).replace('\\', "\\\\").replace('/', "\\/").replace('&', "&&");
            let ui = ui.clone();
            menu.add(&format!("{}/{}", t.m_graph, label), Shortcut::None, n, move |_| {
                // the borrow must end before show(), which can deliver events
                let w = ui.graphs.borrow().iter().find(|g| g.number == number).map(|g| g.win.clone());
                if let Some(mut w) = w {
                    w.show(); // also brings it to the front if it is open
                }
            });
        }
    }
    {
        let st = st.clone();
        let mut ui = ui.clone();
        menu.add(&format!("{}/{}", t.m_analysis, t.m_linreg), cmd | 'l', n, move |_| {
            let spec = {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                end_edit(&mut s, &mut ui, true);
                let (a, b) = s.sel();
                regdialog::guess(&s.sheet, a, b)
            };
            let result = regdialog::dialog(&st, &spec);
            let _ = ui.table.take_focus(); // the modal dialog took the keyboard
            if let Some((edits, out)) = result {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                // widen the label column so labels next to values aren't cut
                // (the title and data rows run over the empty cells instead)
                draw::set_font(Font::Helvetica, FONT_SIZE);
                let need = edits
                    .iter()
                    .filter(|(k, _)| k.col == out.col && k.row >= out.row + 2)
                    .map(|(_, v)| draw::width(v) as i32 + 14)
                    .max()
                    .unwrap_or(COL_W);
                if need > ui.table.col_width(out.col as i32) {
                    ui.table.set_col_width(out.col as i32, need);
                }
                s.apply(edits);
                // select the coefficients so they are easy to find
                s.cur = CellRef::new(out.row + 3, out.col + 1);
                s.anchor = CellRef::new(out.row + 4, out.col + 2);
                ensure_visible(&s, &mut ui.table);
                refresh(&s, &mut ui);
            }
        });
    }
    for l in Lang::ALL {
        let flag = if l == lang { MenuFlag::Radio | MenuFlag::Value } else { MenuFlag::Radio };
        let st = st.clone();
        let ui = ui.clone();
        menu.add(&format!("{}/{}", t.m_language, l.native_name()), Shortcut::None, flag, move |_| {
            set_lang(&st, &ui, l);
        });
    }
    add(&mut menu, format!("{}/{}", t.m_help, t.m_formulas), Shortcut::None, n, |s, _| {
        let list: Vec<String> = formula::FUNCTIONS.chunks(9).map(|c| c.join(", ")).collect();
        let mut msg = s.lang.t().help.replace("{}", &list.join(",\n"));
        msg += &format!("\n\nLINFIT(x; y; [σy; [σx]]; \"…\"):  {}", regress::QUANTITIES.join(", "));
        info(s, &msg);
    });
    menu.redraw();
}

fn set_lang(st: &St, ui: &Ui, l: Lang) {
    {
        let Ok(mut s) = st.try_borrow_mut() else { return };
        if s.lang == l {
            return;
        }
        s.lang = l;
        i18n::save_lang(l);
        apply_dialog_labels(l);
    }
    // Rebuild after the menu has finished handling this click.
    let st = st.clone();
    let mut ui = ui.clone();
    app::add_timeout3(0.0, move |_| {
        build_menu(&st, &ui);
        if let Ok(s) = st.try_borrow() {
            let gs: Vec<graph::GraphWin> = ui.graphs.borrow().clone();
            for mut g in gs {
                g.relabel(s.lang);
            }
            refresh(&s, &mut ui);
        }
    });
}

// ------------------------------------------------------------------ drawing

fn draw_header(txt: &str, x: i32, y: i32, w: i32, h: i32, hl: bool) {
    draw::push_clip(x, y, w, h);
    draw::draw_box(FrameType::FlatBox, x, y, w, h, if hl { C_HEAD_SEL } else { C_HEAD });
    draw::set_draw_color(C_GRID);
    draw::draw_line(x + w - 1, y, x + w - 1, y + h - 1);
    draw::draw_line(x, y + h - 1, x + w - 1, y + h - 1);
    draw::set_draw_color(Color::Black);
    draw::set_font(Font::Helvetica, FONT_SIZE);
    draw::draw_text2(txt, x, y, w, h, Align::Center);
    draw::pop_clip();
}

/// Drop significant digits until the number fits the column, then give up with ###.
fn fit_number(x: f64, width: i32) -> String {
    draw::set_font(Font::Helvetica, FONT_SIZE);
    for sig in (1..=10).rev() {
        let t = formula::format_number_sig(x, sig);
        if draw::width(&t) as i32 <= width {
            return t;
        }
    }
    "###".into()
}

/// Width of the text box used for left-aligned text, which may run past the
/// cell into empty neighbours (as in Excel). The same box is used by the
/// cell itself and by each neighbour drawing its part, so the pieces line up.
const OVERFLOW_W: i32 = 4000;

fn draw_cell(s: &App, t: &Table, r: usize, c: usize, x: i32, y: i32, w: i32, h: i32) {
    let k = CellRef::new(r, c);
    draw::push_clip(x, y, w, h);
    let sel = s.in_sel(r, c) && s.sel().0 != s.sel().1;
    draw::set_draw_color(if sel && k != s.cur { C_SEL } else { Color::White });
    draw::draw_rectf(x, y, w, h);
    draw::set_draw_color(C_GRID);
    draw::draw_line(x + w - 1, y, x + w - 1, y + h - 1);
    draw::draw_line(x, y + h - 1, x + w - 1, y + h - 1);

    let v = s.sheet.get(k);
    let (txt, align, col) = match &v {
        Value::Empty => {
            // text from the nearest non-empty cell on the left may run into this one
            let mut dx = 0;
            for k2 in (c.saturating_sub(20)..c).rev() {
                dx += t.col_width(k2 as i32);
                match s.sheet.get(CellRef::new(r, k2)) {
                    Value::Empty => continue,
                    Value::Text(txt) => {
                        draw::set_font(Font::Helvetica, FONT_SIZE);
                        if draw::width(&txt) as i32 + 4 > dx {
                            draw::set_draw_color(Color::Black);
                            draw::draw_text2(&txt, x - dx + 4, y, OVERFLOW_W, h, Align::Left | Align::Inside);
                        }
                        break;
                    }
                    _ => break,
                }
            }
            (String::new(), Align::Left, Color::Black)
        }
        Value::Number(n) => (fit_number(*n, w - 8), Align::Right, Color::Black),
        Value::Bool(_) => (v.display(), Align::Right, Color::Black),
        Value::Text(t) => (t.clone(), Align::Left, Color::Black),
        Value::Error(_) => (v.display(), Align::Center, C_ERR),
    };
    if !txt.is_empty() {
        draw::set_draw_color(col);
        draw::set_font(Font::Helvetica, FONT_SIZE);
        if align == Align::Left {
            // clipped by this cell; empty neighbours draw the rest
            draw::draw_text2(&txt, x + 4, y, OVERFLOW_W, h, Align::Left | Align::Inside);
        } else {
            draw::draw_text2(&txt, x + 4, y, w - 8, h, align | Align::Inside | Align::Clip);
        }
    }
    if k == s.cur {
        draw::set_draw_color(C_CURSOR);
        draw::draw_rect(x, y, w, h);
        draw::draw_rect(x + 1, y + 1, w - 2, h - 2);
    }
    draw::pop_clip();
}

// ------------------------------------------------------------------ main

fn main() {
    let a = app::App::default().with_scheme(app::Scheme::Gtk);
    app::set_font_size(FONT_SIZE);
    let (sw, sh) = app::screen_size();
    let mut win = Window::default()
        .with_size((sw as i32 * 3 / 4).clamp(640, 1200), (sh as i32 * 3 / 4).clamp(480, 900))
        .with_label("carcará");
    win.make_resizable(true);

    let mut col = Flex::default_fill().column();
    col.set_margin(0);
    col.set_pad(0);
    let mut menu = MenuBar::default();
    menu.set_frame(FrameType::FlatBox);
    col.fixed(&menu, 26);

    let mut bar = Flex::default().row();
    bar.set_margin(2);
    bar.set_pad(4);
    let mut name = Frame::default();
    name.set_frame(FrameType::DownBox);
    name.set_color(Color::White);
    bar.fixed(&name, 70);
    let mut fx = Frame::default().with_label("fx");
    fx.set_label_font(Font::HelveticaItalic);
    bar.fixed(&fx, 20);
    let fbar = Input::default();
    bar.end();
    col.fixed(&bar, 30);

    let mut table = Table::default();
    table.set_rows(ROWS_MIN as i32);
    table.set_cols(COLS as i32);
    table.set_row_header(true);
    table.set_row_header_width(56);
    table.set_col_header(true);
    table.set_col_header_height(ROW_H);
    table.set_row_height_all(ROW_H);
    table.set_col_width_all(COL_W);
    table.set_col_resize(true);
    table.set_color(Color::White);
    table.end();

    let mut status = Frame::default();
    status.set_align(Align::Left | Align::Inside);
    status.set_frame(FrameType::FlatBox);
    col.fixed(&status, 22);
    col.end();

    let mut editor = Input::default();
    editor.set_frame(FrameType::BorderBox);
    editor.hide();
    win.end();
    win.show();

    let st: St = Rc::new(RefCell::new(App {
        sheet: Sheet::new(),
        cur: CellRef::new(0, 0),
        anchor: CellRef::new(0, 0),
        editing: false,
        dragging: false,
        file: None,
        dirty: false,
        undo: Vec::new(),
        redo: Vec::new(),
        clip: None,
        lang: i18n::load_lang(),
        notice: None,
        saved_graphs: String::new(),
    }));
    let ui = Ui { graphs: Rc::new(RefCell::new(Vec::new())), graph_count: Rc::new(RefCell::new(0)), win: win.clone(), menu: menu.clone(), table: table.clone(), editor: editor.clone(), fbar: fbar.clone(), name, status };

    // Optional: open a file given on the command line (e.g. via "Open with").
    // a file given on the command line (or opened by double click); its
    // graphs are opened once the main window is up
    let mut start_graphs = Vec::new();
    if let Some(p) = std::env::args().nth(1) {
        if let Ok(t) = std::fs::read_to_string(&p) {
            let mut s = st.borrow_mut();
            start_graphs = load(&mut s, &t);
            s.file = Some(PathBuf::from(p));
        }
    }

    // ---- drawing
    {
        let st = st.clone();
        table.draw_cell(move |t, ctx, r, c, x, y, w, h| {
            let Ok(s) = st.try_borrow() else { return };
            match ctx {
                TableContext::ColHeader => {
                    let (a, b) = s.sel();
                    draw_header(&col_name(c as usize), x, y, w, h, (c as usize) >= a.col && (c as usize) <= b.col)
                }
                TableContext::RowHeader => {
                    let (a, b) = s.sel();
                    draw_header(&(r + 1).to_string(), x, y, w, h, (r as usize) >= a.row && (r as usize) <= b.row)
                }
                TableContext::Cell => draw_cell(&s, t, r as usize, c as usize, x, y, w, h),
                _ => {}
            }
            let _ = t;
        });
    }

    apply_dialog_labels(st.borrow().lang);
    build_menu(&st, &ui);

    // ---- table events
    {
        let st = st.clone();
        let mut ui = ui.clone();
        // Our handler runs first; FLTK's table only gets events we don't use
        // (scrollbars, column resizing, mouse wheel). By default it would also
        // move its own hidden cursor on every key and scroll after it.
        table.super_handle_first(false);
        table.handle(move |t, ev| {
            let Ok(mut s) = st.try_borrow_mut() else { return false };
            if matches!(ev, Event::KeyDown | Event::Push) {
                s.notice = None;
            }
            let handled = match ev {
                Event::Focus | Event::Unfocus => true,
                Event::Push => {
                    let (x, y) = app::event_coords();
                    match cell_at(t, x, y) {
                        Some(k) => {
                            end_edit(&mut s, &mut ui, true);
                            s.cur = k;
                            if !app::is_event_shift() {
                                s.anchor = k;
                            }
                            s.dragging = true;
                            let _ = t.take_focus();
                            if app::event_clicks() {
                                begin_edit(&mut s, &mut ui, None);
                            }
                            true
                        }
                        None => false, // headers, scrollbars, column resizing
                    }
                }
                Event::Drag if s.dragging => {
                    let (x, y) = app::event_coords();
                    if let Some(k) = cell_at(t, x, y) {
                        s.cur = k;
                    }
                    true
                }
                Event::Released if s.dragging => {
                    s.dragging = false;
                    true
                }
                Event::MouseWheel => {
                    end_edit(&mut s, &mut ui, true);
                    false
                }
                Event::Paste => {
                    let text = app::event_text();
                    paste(&mut s, &text);
                    true
                }
                Event::KeyDown => {
                    let key = app::event_key();
                    let shift = app::is_event_shift();
                    // jumps use ⌘ on macOS, Ctrl elsewhere (as in Numbers/Excel)
                    let cmd = app::is_event_command();
                    let jump: i64 = if cmd { 100_000 } else { 1 };
                    let page = ((t.h() - ROW_H) / ROW_H).max(1) as i64;
                    match key {
                        Key::Up => { move_cur(&mut s, &mut ui, -jump, 0, shift); true }
                        Key::Down => { move_cur(&mut s, &mut ui, jump, 0, shift); true }
                        Key::Left => { move_cur(&mut s, &mut ui, 0, -jump, shift); true }
                        Key::Right => { move_cur(&mut s, &mut ui, 0, jump, shift); true }
                        Key::PageUp => { move_cur(&mut s, &mut ui, -page, 0, shift); true }
                        Key::PageDown => { move_cur(&mut s, &mut ui, page, 0, shift); true }
                        Key::Home => {
                            let dr = if cmd { -(s.cur.row as i64) } else { 0 };
                            let dc = -(s.cur.col as i64);
                            move_cur(&mut s, &mut ui, dr, dc, shift);
                            true
                        }
                        Key::Tab => { move_cur(&mut s, &mut ui, 0, if shift { -1 } else { 1 }, false); true }
                        Key::Enter | Key::KPEnter => {
                            if shift { move_cur(&mut s, &mut ui, -1, 0, false) } else { begin_edit(&mut s, &mut ui, None) }
                            true
                        }
                        Key::F2 => { begin_edit(&mut s, &mut ui, None); true }
                        Key::Delete | Key::BackSpace => {
                            clear_sel(&mut s);
                            if key == Key::BackSpace { begin_edit(&mut s, &mut ui, Some("")); }
                            true
                        }
                        Key::Escape => { s.anchor = s.cur; true }
                        _ => {
                            let txt = app::event_text();
                            let printable = txt.chars().next().map_or(false, |c| !c.is_control());
                            if printable && !cmd && !app::is_event_ctrl() && !app::is_event_alt() {
                                begin_edit(&mut s, &mut ui, Some(&txt));
                                true
                            } else {
                                false
                            }
                        }
                    }
                }
                _ => false,
            };
            if handled {
                refresh(&s, &mut ui);
            }
            handled
        });
    }

    // ---- in-cell editor
    {
        let st = st.clone();
        let mut ui = ui.clone();
        editor.set_trigger(CallbackTrigger::Changed);
        let mut fb = fbar.clone();
        editor.set_callback(move |e| fb.set_value(&e.value()));
        editor.super_handle_first(false);
        editor.handle(move |_, ev| {
            if ev != Event::KeyDown {
                return false;
            }
            let Ok(mut s) = st.try_borrow_mut() else { return false };
            let shift = app::is_event_shift();
            let (dr, dc, commit) = match app::event_key() {
                Key::Enter | Key::KPEnter => (if shift { -1 } else { 1 }, 0, true),
                Key::Tab => (0, if shift { -1 } else { 1 }, true),
                Key::Up => (-1, 0, true),
                Key::Down => (1, 0, true),
                Key::Escape => (0, 0, false),
                _ => return false,
            };
            end_edit(&mut s, &mut ui, commit);
            move_cur(&mut s, &mut ui, dr, dc, false);
            refresh(&s, &mut ui);
            true
        });
    }

    // ---- formula bar
    {
        let st = st.clone();
        let mut ui = ui.clone();
        let mut fbar2 = fbar.clone();
        fbar2.super_handle_first(false);
        fbar2.handle(move |f, ev| {
            let Ok(mut s) = st.try_borrow_mut() else { return false };
            match ev {
                Event::Focus => {
                    if s.editing {
                        // move editing from the cell to the bar, keeping the text
                        let v = ui.editor.value();
                        s.editing = false;
                        ui.editor.hide();
                        f.set_value(&v);
                    }
                    false
                }
                Event::KeyDown => match app::event_key() {
                    Key::Enter | Key::KPEnter => {
                        let v = f.value();
                        let k = s.cur;
                        if v != s.sheet.input(k) {
                            s.apply(vec![(k, v)]);
                        }
                        let _ = ui.table.take_focus();
                        refresh(&s, &mut ui);
                        true
                    }
                    Key::Escape => {
                        let _ = ui.table.take_focus();
                        refresh(&s, &mut ui);
                        true
                    }
                    _ => false,
                },
                _ => false,
            }
        });
    }

    // ---- closing the window
    {
        let (st, ui) = (st.clone(), ui.clone());
        win.set_callback(move |w| {
            if app::event() == Event::Close || app::event_key() != Key::Escape {
                if let Ok(s) = st.try_borrow() {
                    if confirm_discard(&s, &ui) {
                        w.hide();
                        app::quit();
                    }
                }
            }
        });
    }

    if !start_graphs.is_empty() {
        for (spec, show) in start_graphs {
            graph::open_window(&st, &ui, spec, show);
        }
        st.borrow_mut().saved_graphs = graph_state(&ui);
        graphs_changed(&st, &ui);
    }
    {
        let s = st.borrow();
        let mut ui = ui.clone();
        refresh(&s, &mut ui);
    }
    let _ = table.take_focus();
    a.run().unwrap();
}
