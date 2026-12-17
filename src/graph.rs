//! Graph GUI: the "new graph" dialog and the graph windows (drawing, live
//! update, printing, image export). The data side lives in `plot.rs`.

use crate::formula::{col_name, CellRef};
use crate::i18n::Lang;
use crate::nlfit::{self, ModelError};
use crate::plot::{self, ErrSpec, FitModel, FitProblem, FitResult, PlotSpec, Point, Series, Style, MAX_SERIES};
use crate::sheet::Sheet;
use crate::{St, Ui};
use fltk::{
    app,
    browser::HoldBrowser,
    button::{Button, CheckButton, RadioRoundButton},
    dialog, draw,
    draw::LineStyle,
    enums::{Align, CallbackTrigger, Color, Font, FrameType},
    frame::Frame,
    group::Flex,
    image::RgbImage,
    input::Input,
    menu::Choice,
    prelude::*,
    printer::Printer,
    surface::{ImageSurface, SvgFileSurface},
    window::Window,
};
use std::{cell::RefCell, path::PathBuf, rc::Rc};

/// Okabe–Ito colour-blind-safe palette; shapes differ too, for B&W printing.
const COLORS: [u32; MAX_SERIES] = [0x0072b2, 0xd55e00, 0x009e73, 0xe69f00, 0xcc79a7];

// ================================================================ dialogs

/// Escape text for an FLTK menu/choice label ('/' makes submenus, '&' shortcuts).
/// `add_choice` also splits on '|'.
pub(crate) fn menu_label(s: &str) -> String {
    s.replace('\\', "\\\\").replace('/', "\\/").replace('&', "&&").replace('|', "¦")
}

pub(crate) fn fit_problem_text(p: &FitProblem, lang: Lang) -> String {
    let t = lang.t();
    match p {
        FitProblem::TooFew(w, wo) => t.g_fit_few.replacen("{}", &w.to_string(), 1).replacen("{}", &wo.to_string(), 1),
        FitProblem::SameX => t.g_fit_samex.to_string(),
        FitProblem::BadSigma => t.g_fit_sigma.to_string(),
        FitProblem::Model(ModelError::Parse(e)) => t.g_fit_expr.replace("{}", &lang.parse_error(e)),
        FitProblem::Model(ModelError::NoParams) => t.g_fit_noparams.to_string(),
        FitProblem::Model(ModelError::TooMany(_)) => t.g_fit_toomany.replace("{}", &nlfit::MAX_PARAMS.to_string()),
        FitProblem::Eval(x) => t.g_fit_eval.replace("{}", &crate::formula::format_number(*x)),
        FitProblem::Flat(x) => t.g_fit_flat.replace("{}", &crate::formula::format_number(*x)),
        FitProblem::Singular => t.g_fit_singular.to_string(),
        FitProblem::NoConvergence => t.g_fit_noconv.to_string(),
    }
}

/// Error choice index: 0 = none, 1 = constant, 2.. = column (index - 2).
pub(crate) fn err_to_choice(e: ErrSpec) -> (i32, String) {
    match e {
        ErrSpec::None => (0, String::new()),
        ErrSpec::Const(v) => (1, crate::formula::format_number(v)),
        ErrSpec::Column(c) => (c as i32 + 2, String::new()),
    }
}

pub(crate) fn choice_to_err(idx: i32, val: &str) -> Result<ErrSpec, ()> {
    match idx {
        i if i <= 0 => Ok(ErrSpec::None),
        1 => crate::formula::parse_number(val).map(ErrSpec::Const).ok_or(()),
        i => Ok(ErrSpec::Column((i - 2) as usize)),
    }
}

/// Rows holding numbers in the selection's rows (if several rows are
/// selected) or anywhere in the sheet, for the given columns.
fn rows_for(sheet: &Sheet, cols: &[usize], a: CellRef, b: CellRef) -> (usize, usize) {
    if b.row > a.row {
        let mut sub = None;
        for r in a.row..=b.row {
            if cols.iter().any(|&c| matches!(sheet.get(CellRef::new(r, c)), crate::formula::Value::Number(_))) {
                sub = Some(match sub {
                    None => (r, r),
                    Some((f, _)) => (f, r),
                });
            }
        }
        sub.unwrap_or((a.row, b.row))
    } else {
        plot::numeric_rows(sheet, cols).unwrap_or((1, 1))
    }
}

/// Initial graph for "New graph", guessed from the selection (columns a..=b).
///   2 columns: X, Y          3 columns: X, Y, σY
///   4 columns: X, σX, Y, σY  5 or more: X, then one data set per column
/// With a single column selected, the first two numeric columns are used.
pub fn guess_spec(sheet: &Sheet, a: CellRef, b: CellRef, lang: Lang) -> PlotSpec {
    let t = lang.t();
    let (_, ncols) = sheet.extent();
    let width = b.col - a.col + 1;
    let mut series: Vec<Series> = Vec::new();
    let s = |x, y, ex, ey| Series {
        name: String::new(),
        x_col: x,
        y_col: y,
        ex,
        ey,
        style: Style::Points,
        fit: None,
        row_from: 0,
        row_to: 0,
        mark: 0,
    };
    match width {
        2 => series.push(s(a.col, a.col + 1, ErrSpec::None, ErrSpec::None)),
        3 => series.push(s(a.col, a.col + 1, ErrSpec::None, ErrSpec::Column(a.col + 2))),
        4 => series.push(s(a.col, a.col + 2, ErrSpec::Column(a.col + 1), ErrSpec::Column(a.col + 3))),
        w if w >= 5 => {
            for c in a.col + 1..=b.col.min(a.col + MAX_SERIES) {
                series.push(s(a.col, c, ErrSpec::None, ErrSpec::None));
            }
        }
        _ => {
            let numeric: Vec<usize> = (0..ncols).filter(|&c| plot::numeric_rows(sheet, &[c]).is_some()).collect();
            let x = numeric.first().copied().unwrap_or(0);
            let y = numeric.get(1).copied().unwrap_or(x + 1);
            series.push(s(x, y, ErrSpec::None, ErrSpec::None));
        }
    }
    let mut cols: Vec<usize> = series.iter().flat_map(|s| [s.x_col, s.y_col]).collect();
    cols.dedup();
    let (from, to) = rows_for(sheet, &cols, a, b);
    for (i, s) in series.iter_mut().enumerate() {
        s.row_from = from;
        s.row_to = to;
        s.mark = i;
        s.name = plot::header(sheet, s.y_col, from).unwrap_or_else(|| format!("{} {}", t.g_series, i + 1));
    }
    let mut spec = PlotSpec { series, ..Default::default() };
    labels_from_headers(sheet, &mut spec);
    spec
}

/// Fill empty axis labels from the column headers of the data: X from the
/// first data set's X column, Y only when there is a single data set.
pub fn labels_from_headers(sheet: &Sheet, spec: &mut PlotSpec) {
    let Some(s) = spec.series.first() else { return };
    if spec.x_label.trim().is_empty() {
        spec.x_label = plot::header(sheet, s.x_col, s.row_from).unwrap_or_default();
    }
    if spec.y_label.trim().is_empty() && spec.series.len() == 1 {
        spec.y_label = plot::header(sheet, s.y_col, s.row_from).unwrap_or_default();
    }
}

/// A new data set to offer for `spec`: the same X as the first data set and
/// the first numeric column not used yet as Y.
pub fn suggest_series(sheet: &Sheet, spec: &PlotSpec, lang: Lang) -> Series {
    let (_, ncols) = sheet.extent();
    let numeric: Vec<usize> = (0..ncols).filter(|&c| plot::numeric_rows(sheet, &[c]).is_some()).collect();
    let x = spec.series.first().map(|s| s.x_col).or(numeric.first().copied()).unwrap_or(0);
    let used: Vec<usize> = spec
        .series
        .iter()
        .flat_map(|s| {
            let mut v = vec![s.x_col, s.y_col];
            for e in [s.ex, s.ey] {
                if let ErrSpec::Column(c) = e {
                    v.push(c);
                }
            }
            v
        })
        .chain([x])
        .collect();
    let y = numeric.iter().copied().find(|c| !used.contains(c)).unwrap_or(x + 1);
    let (from, to) = plot::numeric_rows(sheet, &[x, y]).unwrap_or((1, 1));
    let name = plot::header(sheet, y, from).unwrap_or_else(|| format!("{} {}", lang.t().g_series, spec.series.len() + 1));
    Series {
        name,
        x_col: x,
        y_col: y,
        ex: ErrSpec::None,
        ey: ErrSpec::None,
        style: Style::Points,
        fit: None,
        row_from: from,
        row_to: to,
        mark: spec.free_mark(),
    }
}

fn rows_list(v: &[usize]) -> String {
    let list: Vec<String> = v.iter().take(8).map(|r| (r + 1).to_string()).collect();
    list.join(", ") + if v.len() > 8 { ", …" } else { "" }
}

/// Run a modal window until it is hidden.
fn run_modal(win: &mut Window) {
    win.make_modal(true);
    win.show();
    while win.shown() {
        app::wait();
    }
}

fn label(x: i32, y: i32, w: i32, text: &str) -> Frame {
    let mut f = Frame::new(x, y, w, 26, None);
    f.set_label(text);
    f.set_align(Align::Left | Align::Inside);
    f
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SeriesMode {
    /// First data set of a new graph ("Fazer o gráfico").
    New,
    Add,
    Edit,
}

/// Dialog for one data set. `spec` gives the graph's other settings (log
/// axes) for the live summary. Returns the edited data set, or None.
pub fn series_dialog(st: &St, spec: &PlotSpec, initial: &Series, mode: SeriesMode) -> Option<Series> {
    let (lang, col_names, headers) = {
        let s = st.borrow();
        let (_, ncols) = s.sheet.extent();
        let used_max = [initial.x_col, initial.y_col]
            .into_iter()
            .chain([initial.ex, initial.ey].into_iter().filter_map(|e| if let ErrSpec::Column(c) = e { Some(c) } else { None }))
            .max()
            .unwrap_or(0);
        let ncols = ncols.max(used_max + 1).max(2);
        let headers: Vec<Option<String>> = (0..ncols).map(|c| plot::header(&s.sheet, c, initial.row_from)).collect();
        let names: Vec<String> = (0..ncols)
            .map(|c| match &headers[c] {
                Some(h) => menu_label(&format!("{} — {}", col_name(c), h)),
                None => col_name(c),
            })
            .collect();
        (s.lang, names, headers)
    };
    let t = lang.t();
    const W: i32 = 560;
    const FX: i32 = 124; // fields start here
    let h = 370;
    let title = match mode {
        SeriesMode::New => t.g_new,
        SeriesMode::Add => t.g_add_series,
        SeriesMode::Edit => t.g_edit_series,
    };
    let mut win = Window::default().with_size(W, h).with_label(title);

    let row = |i: i32| 12 + 34 * i;
    label(10, row(0), 110, t.g_name);
    let mut name = Input::new(FX, row(0), W - FX - 10, 26, None);
    name.set_value(&initial.name);
    label(10, row(1), 110, t.g_x);
    let mut xc = Choice::new(FX, row(1), 320, 26, None);
    label(10, row(2), 110, t.g_y);
    let mut yc = Choice::new(FX, row(2), 320, 26, None);
    for c in &col_names {
        xc.add_choice(c);
        yc.add_choice(c);
    }
    xc.set_value(initial.x_col as i32);
    yc.set_value(initial.y_col as i32);
    let err_row = |i: i32, text: &str, e: ErrSpec| {
        label(10, row(i), 110, text);
        let mut c = Choice::new(FX, row(i), 220, 26, None);
        c.add_choice(&menu_label(t.g_none));
        c.add_choice(&menu_label(t.g_const));
        for n in &col_names {
            c.add_choice(n);
        }
        let mut v = Input::new(FX + 228, row(i), 90, 26, None);
        let (ci, cv) = err_to_choice(e);
        c.set_value(ci);
        v.set_value(&cv);
        (c, v)
    };
    let (mut exc, mut exv) = err_row(3, t.g_ex, initial.ex);
    let (mut eyc, mut eyv) = err_row(4, t.g_ey, initial.ey);
    label(10, row(5), 110, t.g_rows_from);
    let mut from = Input::new(FX, row(5), 70, 26, None);
    from.set_value(&(initial.row_from + 1).to_string());
    let mut lt = Frame::new(FX + 74, row(5), 40, 26, None);
    lt.set_label(t.g_rows_to);
    let mut to = Input::new(FX + 118, row(5), 70, 26, None);
    to.set_value(&(initial.row_to + 1).to_string());
    label(10, row(6), 110, t.g_style);
    let mut style = Choice::new(FX, row(6), 220, 26, None);
    for n in t.g_styles {
        style.add_choice(&menu_label(n));
    }
    style.set_value(Style::ALL.iter().position(|x| *x == initial.style).unwrap_or(0) as i32);
    let mut summary = Frame::new(10, row(7) + 8, W - 20, 64, None);
    summary.set_align(Align::Left | Align::Inside | Align::Wrap | Align::Top);
    summary.set_frame(FrameType::FlatBox);
    let mut cancel = Button::new(W - 330, h - 40, 110, 30, None);
    cancel.set_label(t.cancel);
    let mut ok = Button::new(W - 210, h - 40, 200, 30, None);
    ok.set_label(match mode {
        SeriesMode::New => t.g_ok,
        SeriesMode::Add => t.g_add,
        SeriesMode::Edit => t.g_ok_btn,
    });
    win.end();

    let (mark, fit) = (initial.mark, initial.fit.clone());
    let read = {
        let (name, xc, yc, exc, exv, eyc, eyv) = (name.clone(), xc.clone(), yc.clone(), exc.clone(), exv.clone(), eyc.clone(), eyv.clone());
        let (from, to, style) = (from.clone(), to.clone(), style.clone());
        move || -> Result<Series, &'static str> {
            let f: usize = from.value().trim().parse().map_err(|_| t.g_bad_rows)?;
            let l: usize = to.value().trim().parse().map_err(|_| t.g_bad_rows)?;
            if f == 0 || l < f {
                return Err(t.g_bad_rows);
            }
            Ok(Series {
                name: name.value(),
                x_col: xc.value().max(0) as usize,
                y_col: yc.value().max(0) as usize,
                ex: choice_to_err(exc.value(), &exv.value()).map_err(|_| t.g_bad_const)?,
                ey: choice_to_err(eyc.value(), &eyv.value()).map_err(|_| t.g_bad_const)?,
                style: Style::ALL[(style.value().max(0) as usize).min(2)],
                fit: fit.clone(),
                row_from: f - 1,
                row_to: l - 1,
                mark,
            })
        }
    };
    let read = Rc::new(read);
    // points of the data set as it stands in the dialog
    let count = {
        let (st, read) = (st.clone(), read.clone());
        let ctx = PlotSpec { series: Vec::new(), ..spec.clone() };
        move || -> Result<(Series, plot::Extracted), &'static str> {
            let s = read()?;
            let e = plot::extract(&st.borrow().sheet, &ctx, &s);
            Ok((s, e))
        }
    };
    let count = Rc::new(count);

    let update = {
        let count = count.clone();
        let (summary, exc, exv, eyc, eyv, ok) = (summary.clone(), exc.clone(), exv.clone(), eyc.clone(), eyv.clone(), ok.clone());
        move || {
            let (mut summary, mut exv, mut eyv, mut ok) = (summary.clone(), exv.clone(), eyv.clone(), ok.clone());
            if exc.value() == 1 { exv.activate() } else { exv.deactivate() }
            if eyc.value() == 1 { eyv.activate() } else { eyv.deactivate() }
            let (msg, warn, can) = match count() {
                Err(e) => (e.to_string(), true, false),
                Ok((_, e)) if e.points.is_empty() => (t.g_no_points.to_string(), true, false),
                Ok((_, e)) => {
                    let mut msg = t.g_points.replace("{}", &e.points.len().to_string());
                    let mut warn = false;
                    if !e.skipped.is_empty() {
                        warn = true;
                        msg += &format!("\n{}", t.g_skipped.replace("{}", &rows_list(&e.skipped)));
                    }
                    if !e.nonpositive.is_empty() {
                        warn = true;
                        msg += &format!("\n{}", t.g_nonpos.replace("{}", &rows_list(&e.nonpositive)));
                    }
                    (msg, warn, true)
                }
            };
            summary.set_label(&msg);
            summary.set_color(if warn { Color::from_hex(0xfdf3d0) } else { Color::from_hex(0xe8f3e8) });
            summary.redraw();
            if can { ok.activate() } else { ok.deactivate() }
        }
    };
    let update = Rc::new(update);

    // the name follows the Y column's header until the user types one, and
    // the rows follow the numbers in the X and Y columns until edited
    let default_name = initial.name.clone();
    let headers = Rc::new(headers);
    let auto_rows = Rc::new(RefCell::new((from.value(), to.value())));
    let follow = {
        let (st, headers) = (st.clone(), headers.clone());
        let (xc, yc, name, from, to) = (xc.clone(), yc.clone(), name.clone(), from.clone(), to.clone());
        let auto_rows = auto_rows.clone();
        move || {
            let (mut name, mut from, mut to) = (name.clone(), from.clone(), to.clone());
            let cur = name.value();
            if cur.trim().is_empty() || cur == default_name || headers.iter().flatten().any(|h| *h == cur) {
                if let Some(Some(h)) = headers.get(yc.value().max(0) as usize) {
                    name.set_value(h);
                }
            }
            let mut ar = auto_rows.borrow_mut();
            if from.value() == ar.0 && to.value() == ar.1 {
                let cols = [xc.value().max(0) as usize, yc.value().max(0) as usize];
                if let Some((f, l)) = plot::numeric_rows(&st.borrow().sheet, &cols) {
                    *ar = ((f + 1).to_string(), (l + 1).to_string());
                    from.set_value(&ar.0);
                    to.set_value(&ar.1);
                }
            }
        }
    };
    let follow = Rc::new(follow);
    for c in [&mut xc, &mut yc] {
        let (u, f) = (update.clone(), follow.clone());
        c.set_callback(move |_| {
            f();
            u()
        });
    }
    for c in [&mut exc, &mut eyc, &mut style] {
        let u = update.clone();
        c.set_callback(move |_| u());
    }
    for i in [&mut name, &mut exv, &mut eyv, &mut from, &mut to] {
        let u = update.clone();
        i.set_trigger(CallbackTrigger::Changed);
        i.set_callback(move |_| u());
    }
    update();

    let result: Rc<RefCell<Option<Series>>> = Rc::new(RefCell::new(None));
    {
        let mut w = win.clone();
        cancel.set_callback(move |_| w.hide());
    }
    {
        let (mut w, result, count) = (win.clone(), result.clone(), count.clone());
        ok.set_callback(move |_| {
            if let Ok((s, e)) = count() {
                if !e.points.is_empty() {
                    *result.borrow_mut() = Some(s);
                    w.hide();
                }
            }
        });
    }
    run_modal(&mut win);
    let r = result.borrow_mut().take();
    r
}

/// Dialog for the whole graph: title, axis labels, axis limits and log
/// scales. Returns the spec with those changed (data sets untouched).
pub fn props_dialog(lang: Lang, initial: &PlotSpec) -> Option<PlotSpec> {
    let t = lang.t();
    const W: i32 = 560;
    const FX: i32 = 124;
    let h = 304;
    let mut win = Window::default().with_size(W, h).with_label(t.g_props);
    let row = |i: i32| 12 + 34 * i;
    let mut texts = Vec::new();
    for (i, (l, v)) in [(t.g_title, &initial.title), (t.g_xlabel, &initial.x_label), (t.g_ylabel, &initial.y_label)].into_iter().enumerate() {
        label(10, row(i as i32), 110, l);
        let mut inp = Input::new(FX, row(i as i32), W - FX - 10, 26, None);
        inp.set_value(v);
        texts.push(inp);
    }
    let lim = |v: Option<f64>| v.map(crate::formula::format_number).unwrap_or_default();
    let axis_row = |i: i32, name: &str, min: Option<f64>, max: Option<f64>, log: bool| {
        let y = row(i) + 10;
        label(10, y, 110, name);
        let mut f = Frame::new(FX, y, 36, 26, None);
        f.set_label(t.g_min);
        let mut a = Input::new(FX + 38, y, 90, 26, None);
        a.set_value(&lim(min));
        let mut f = Frame::new(FX + 134, y, 36, 26, None);
        f.set_label(t.g_max);
        let mut b = Input::new(FX + 172, y, 90, 26, None);
        b.set_value(&lim(max));
        let mut c = CheckButton::new(FX + 280, y, 150, 26, None);
        c.set_label(t.g_log);
        c.set_checked(log);
        (a, b, c)
    };
    let (mut xa, mut xb, mut xl) = axis_row(3, t.g_x, initial.x_min, initial.x_max, initial.x_log);
    let (mut ya, mut yb, mut yl) = axis_row(4, t.g_y, initial.y_min, initial.y_max, initial.y_log);
    let mut hint = Frame::new(FX, row(5) + 10, W - FX - 10, 22, None);
    hint.set_label(t.g_auto_hint);
    hint.set_align(Align::Left | Align::Inside);
    hint.set_label_color(Color::from_hex(0x555555));
    hint.set_label_size(12);
    let mut msg = Frame::new(10, row(6) + 6, W - 20, 28, None);
    msg.set_align(Align::Left | Align::Inside);
    msg.set_frame(FrameType::FlatBox);
    let mut cancel = Button::new(W - 330, h - 40, 110, 30, None);
    cancel.set_label(t.cancel);
    let mut ok = Button::new(W - 210, h - 40, 200, 30, None);
    ok.set_label(t.g_ok_btn);
    win.end();

    let read = {
        let (texts, xa, xb, xl, ya, yb, yl) = (texts.clone(), xa.clone(), xb.clone(), xl.clone(), ya.clone(), yb.clone(), yl.clone());
        let base = initial.clone();
        move || -> Result<PlotSpec, String> {
            let num = |i: &Input| -> Result<Option<f64>, String> {
                let v = i.value();
                if v.trim().is_empty() {
                    return Ok(None);
                }
                crate::formula::parse_number(v.trim()).map(Some).ok_or_else(|| t.g_bad_limit.to_string())
            };
            let check = |axis: &str, min: Option<f64>, max: Option<f64>, log: bool| -> Result<(), String> {
                if let (Some(a), Some(b)) = (min, max) {
                    if a >= b {
                        return Err(t.g_bad_range.replace("{}", axis));
                    }
                }
                if log && (min.is_some_and(|v| v <= 0.0) || max.is_some_and(|v| v <= 0.0)) {
                    return Err(t.g_bad_loglim.replace("{}", axis));
                }
                Ok(())
            };
            let mut s = base.clone();
            s.title = texts[0].value();
            s.x_label = texts[1].value();
            s.y_label = texts[2].value();
            (s.x_min, s.x_max, s.x_log) = (num(&xa)?, num(&xb)?, xl.is_checked());
            (s.y_min, s.y_max, s.y_log) = (num(&ya)?, num(&yb)?, yl.is_checked());
            check(t.g_x, s.x_min, s.x_max, s.x_log)?;
            check(t.g_y, s.y_min, s.y_max, s.y_log)?;
            Ok(s)
        }
    };
    let read = Rc::new(read);
    let update = {
        let (read, msg, ok) = (read.clone(), msg.clone(), ok.clone());
        move || {
            let (mut msg, mut ok) = (msg.clone(), ok.clone());
            match read() {
                Ok(_) => {
                    msg.set_label("");
                    msg.set_color(win_bg());
                    ok.activate();
                }
                Err(e) => {
                    msg.set_label(&e);
                    msg.set_color(Color::from_hex(0xfdf3d0));
                    ok.deactivate();
                }
            }
            msg.redraw();
        }
    };
    let update = Rc::new(update);
    for i in [&mut xa, &mut xb, &mut ya, &mut yb] {
        let u = update.clone();
        i.set_trigger(CallbackTrigger::Changed);
        i.set_callback(move |_| u());
    }
    for c in [&mut xl, &mut yl] {
        let u = update.clone();
        c.set_callback(move |_| u());
    }
    update();

    let result: Rc<RefCell<Option<PlotSpec>>> = Rc::new(RefCell::new(None));
    {
        let mut w = win.clone();
        cancel.set_callback(move |_| w.hide());
    }
    {
        let (mut w, result) = (win.clone(), result.clone());
        ok.set_callback(move |_| {
            if let Ok(s) = read() {
                *result.borrow_mut() = Some(s);
                w.hide();
            }
        });
    }
    run_modal(&mut win);
    let r = result.borrow_mut().take();
    r
}

/// What the fit dialog holds for one data set while it is open.
#[derive(Clone)]
struct FitState {
    /// 0 = no fit, 1 = straight line, 2 = function
    kind: i32,
    expr: String,
    /// Initial values as typed, by parameter name. Names dropped from the
    /// function are kept, so their values come back if the name does.
    init: Vec<(String, String)>,
}

impl FitState {
    fn from(fit: &Option<FitModel>) -> FitState {
        match fit {
            None => FitState { kind: 0, expr: String::new(), init: Vec::new() },
            Some(FitModel::Linear) => FitState { kind: 1, expr: String::new(), init: Vec::new() },
            Some(FitModel::Function { expr, init }) => FitState {
                kind: 2,
                expr: expr.clone(),
                init: init.iter().map(|(n, v)| (n.clone(), crate::formula::format_number(*v))).collect(),
            },
        }
    }

    fn init_text(&self, name: &str) -> String {
        self.init.iter().find(|(n, _)| n == name).map_or_else(|| "1".to_string(), |(_, v)| v.clone())
    }

    /// The fit this state describes, or a message saying what is wrong.
    fn model(&self, lang: Lang) -> Result<Option<FitModel>, String> {
        let t = lang.t();
        match self.kind {
            0 => Ok(None),
            1 => Ok(Some(FitModel::Linear)),
            _ => {
                if self.expr.trim().is_empty() {
                    return Err(t.g_fit_no_expr.to_string());
                }
                let m = nlfit::Model::parse(&self.expr).map_err(|e| fit_problem_text(&FitProblem::Model(e), lang))?;
                let mut init = Vec::new();
                for p in &m.params {
                    let v = crate::formula::parse_number(self.init_text(p).trim()).ok_or_else(|| t.g_fit_bad_init.replace("{}", p))?;
                    init.push((p.clone(), v));
                }
                Ok(Some(FitModel::Function { expr: self.expr.trim().to_string(), init }))
            }
        }
    }
}

/// The "Ajuste" dialog: choose a data set, then no fit, a straight line,
/// or a function typed by the user with initial values for its parameters.
/// The fit is made live as things are typed. Returns the fit of every data
/// set (in order), or None if cancelled. `sel` is the data set shown first.
pub fn fit_dialog(st: &St, spec: &PlotSpec, sel: usize) -> Option<Vec<Option<FitModel>>> {
    let lang = st.borrow().lang;
    let t = lang.t();
    const W: i32 = 600;
    const FX: i32 = 124;
    let h = 420;
    let row = |i: i32| 12 + 34 * i;
    let mut win = Window::default().with_size(W, h).with_label(t.g_fit_title);

    label(10, row(0), 110, t.g_series);
    let mut series = Choice::new(FX, row(0), 320, 26, None);
    for s in &spec.series {
        series.add_choice(&menu_label(&s.name));
    }
    label(10, row(1), 110, t.g_fit_kind);
    let mut kinds = [
        RadioRoundButton::new(FX, row(1), 120, 26, None),
        RadioRoundButton::new(FX + 124, row(1), 190, 26, None),
        RadioRoundButton::new(FX + 318, row(1), 150, 26, None),
    ];
    for (b, l) in kinds.iter_mut().zip([t.g_fit_none, t.g_fit_linear, t.g_fit_func]) {
        b.set_label(l);
    }
    let mut ylab = Frame::new(FX - 40, row(2), 34, 26, None);
    ylab.set_label("y =");
    ylab.set_align(Align::Right | Align::Inside);
    let mut expr = Input::new(FX, row(2), W - FX - 10, 26, None);
    let mut hint = Frame::new(FX, row(3) - 4, W - FX - 10, 34, None);
    hint.set_label(t.g_fit_hint);
    hint.set_align(Align::Left | Align::Inside | Align::Wrap | Align::Top);
    hint.set_label_color(Color::from_hex(0x555555));
    hint.set_label_size(12);
    let init_label = label(10, row(4) + 2, 110, t.g_fit_init);
    let mut slots: Vec<(Frame, Input)> = Vec::new();
    for k in 0..nlfit::MAX_PARAMS as i32 {
        let (x, y) = (FX + 158 * (k % 3), row(4 + k / 3) + 2);
        let mut f = Frame::new(x, y, 64, 26, None);
        f.set_align(Align::Right | Align::Inside);
        let i = Input::new(x + 68, y, 84, 26, None);
        slots.push((f, i));
    }
    let mut summary = Frame::new(10, row(6) + 12, W - 20, 124, None);
    summary.set_align(Align::Left | Align::Inside | Align::Wrap | Align::Top);
    summary.set_frame(FrameType::FlatBox);
    let mut cancel = Button::new(W - 330, h - 40, 110, 30, None);
    cancel.set_label(t.cancel);
    let mut ok = Button::new(W - 210, h - 40, 200, 30, None);
    ok.set_label(t.g_ok_btn);
    win.end();

    let states: Rc<RefCell<Vec<FitState>>> = Rc::new(RefCell::new(spec.series.iter().map(|s| FitState::from(&s.fit)).collect()));
    let cur = Rc::new(std::cell::Cell::new(sel.min(spec.series.len().saturating_sub(1))));
    // parameter names now in the slots
    let shown: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let slots = Rc::new(RefCell::new(slots));

    // widgets → state of the current data set
    let store = {
        let (states, cur, shown, slots, kinds, expr) = (states.clone(), cur.clone(), shown.clone(), slots.clone(), kinds.clone(), expr.clone());
        move || {
            let mut sts = states.borrow_mut();
            let s = &mut sts[cur.get()];
            s.kind = kinds.iter().position(|b| b.is_toggled()).unwrap_or(0) as i32;
            s.expr = expr.value();
            for (name, (_, inp)) in shown.borrow().iter().zip(slots.borrow().iter()) {
                match s.init.iter_mut().find(|(n, _)| n == name) {
                    Some(e) => e.1 = inp.value(),
                    None => s.init.push((name.clone(), inp.value())),
                }
            }
        }
    };
    let store = Rc::new(store);

    // one field per parameter of the function as it stands; while the
    // function can't be read the fields stay as they were
    let refresh_params = {
        let (states, cur, shown, slots, expr) = (states.clone(), cur.clone(), shown.clone(), slots.clone(), expr.clone());
        move || {
            let Ok(m) = nlfit::Model::parse(&expr.value()) else { return };
            let s = states.borrow()[cur.get()].clone();
            for (k, (f, i)) in slots.borrow_mut().iter_mut().enumerate() {
                match m.params.get(k) {
                    Some(name) => {
                        f.set_label(&format!("{} =", name));
                        i.set_value(&s.init_text(name));
                        f.show();
                        i.show();
                    }
                    None => {
                        f.hide();
                        i.hide();
                    }
                }
            }
            *shown.borrow_mut() = m.params;
        }
    };
    let refresh_params = Rc::new(refresh_params);

    let update = {
        let (states, cur, slots, kinds, ok) = (states.clone(), cur.clone(), slots.clone(), kinds.clone(), ok.clone());
        let (expr, summary, ylab, hint) = (expr.clone(), summary.clone(), ylab.clone(), hint.clone());
        let store = store.clone();
        let (st, spec) = (st.clone(), spec.clone());
        move || {
            let (mut expr, mut summary, mut ylab, mut hint, mut init_label) = (expr.clone(), summary.clone(), ylab.clone(), hint.clone(), init_label.clone());
            store();
            let func = kinds[2].is_toggled();
            for w in [&mut expr as &mut dyn WidgetExt, &mut ylab, &mut hint, &mut init_label] {
                if func { w.activate() } else { w.deactivate() }
            }
            for (f, i) in slots.borrow_mut().iter_mut() {
                if func { f.activate(); i.activate() } else { f.deactivate(); i.deactivate() }
            }
            let sts = states.borrow();
            let i = cur.get();
            let se = &spec.series[i];
            let pts = st.try_borrow().map(|s| plot::extract(&s.sheet, &spec, se).points).unwrap_or_default();
            let (msg, warn) = match sts[i].model(lang) {
                Err(e) => (e, true),
                Ok(None) => (t.g_points.replace("{}", &pts.len().to_string()), false),
                Ok(Some(m)) => {
                    let mut msg = t.g_points.replace("{}", &pts.len().to_string());
                    msg += " · ";
                    msg += match (se.ey != ErrSpec::None, se.ex != ErrSpec::None) {
                        (true, true) => t.g_fit_weighted_xy,
                        (false, true) => t.g_fit_weighted_x,
                        (true, false) => t.g_fit_weighted,
                        (false, false) => t.g_fit_unweighted,
                    };
                    match plot::fit_series(&pts, se.ex, se.ey, &m) {
                        Ok(f) => {
                            let pm: Vec<String> =
                                (0..f.names.len()).map(|k| format!("{} = {}", f.names[k], plot::value_pm(f.values[k], f.sigmas[k]))).collect();
                            for pair in pm.chunks(2) {
                                msg += &format!("\n{}", pair.join("      "));
                            }
                            let sig3 = |v: f64| crate::formula::format_number_sig(v, 3);
                            if f.dof > 0 {
                                msg += "\n";
                                if f.weighted {
                                    msg += &format!("χ²/ν = {}/{} = {}", sig3(f.chi2), f.dof, sig3(f.chi2 / f.dof as f64));
                                    if let Some(q) = f.q {
                                        msg += &format!("      Q = {}", sig3(q));
                                    }
                                } else {
                                    msg += &t.g_fit_sres.replace("{}", &sig3((f.chi2 / f.dof as f64).sqrt()));
                                }
                            }
                            (msg, false)
                        }
                        Err(p) => (format!("{}\n{}", msg, t.g_fit_fail.replace("{}", &fit_problem_text(&p, lang))), true),
                    }
                }
            };
            summary.set_label(&msg);
            summary.set_color(if warn { Color::from_hex(0xfdf3d0) } else { Color::from_hex(0xe8f3e8) });
            summary.redraw();
            // OK needs every data set's fit to make sense (a fit that fails
            // on the data is fine: the graph says why)
            let bad = sts.iter().enumerate().find_map(|(k, s)| s.model(lang).err().map(|e| (k, e)));
            let mut ok = ok.clone();
            match bad {
                None => ok.activate(),
                Some((k, e)) => {
                    ok.deactivate();
                    if k != i {
                        summary.set_label(&format!("{}\n\n{}: {}", msg, spec.series[k].name, e));
                        summary.set_color(Color::from_hex(0xfdf3d0));
                    }
                }
            }
        }
    };
    let update = Rc::new(update);

    // state of data set i → widgets
    let load = {
        let (states, cur, shown, refresh_params, update) = (states.clone(), cur.clone(), shown.clone(), refresh_params.clone(), update.clone());
        let (kinds, expr, slots) = (kinds.clone(), expr.clone(), slots.clone());
        move |i: usize| {
            let (mut kinds, mut expr) = (kinds.clone(), expr.clone());
            cur.set(i);
            shown.borrow_mut().clear();
            let s = states.borrow()[i].clone();
            for (k, b) in kinds.iter_mut().enumerate() {
                b.set_value(k as i32 == s.kind);
            }
            expr.set_value(&s.expr);
            if nlfit::Model::parse(&s.expr).is_err() {
                for (f, i) in slots.borrow_mut().iter_mut() {
                    f.hide();
                    i.hide();
                }
            }
            refresh_params();
            update();
        }
    };
    let load = Rc::new(load);

    {
        let load = load.clone();
        series.set_callback(move |c| load(c.value().max(0) as usize));
    }
    for (k, b) in kinds.iter_mut().enumerate() {
        let (u, e) = (update.clone(), expr.clone());
        b.set_callback(move |_| {
            u();
            if k == 2 {
                let _ = e.clone().take_focus();
            }
        });
    }
    {
        let (store, refresh_params, update) = (store.clone(), refresh_params.clone(), update.clone());
        expr.set_trigger(CallbackTrigger::Changed);
        expr.set_callback(move |_| {
            store(); // keep values typed under the names as they were
            refresh_params();
            update();
        });
    }
    for (_, i) in slots.borrow_mut().iter_mut() {
        let u = update.clone();
        i.set_trigger(CallbackTrigger::Changed);
        i.set_callback(move |_| u());
    }
    series.set_value(cur.get() as i32);
    load(cur.get());

    let result: Rc<RefCell<Option<Vec<Option<FitModel>>>>> = Rc::new(RefCell::new(None));
    {
        let mut w = win.clone();
        cancel.set_callback(move |_| w.hide());
    }
    {
        let (mut w, result, states, store) = (win.clone(), result.clone(), states.clone(), store.clone());
        ok.set_callback(move |_| {
            store();
            let models: Result<Vec<_>, _> = states.borrow().iter().map(|s| s.model(lang)).collect();
            if let Ok(m) = models {
                *result.borrow_mut() = Some(m);
                w.hide();
            }
        });
    }
    run_modal(&mut win);
    let r = result.borrow_mut().take();
    r
}

fn win_bg() -> Color {
    Color::BackGround
}

// ================================================================ drawing

/// Line pattern for a data set (by its mark). With markers the shapes already tell data
/// sets apart, so lines are solid; with lines only, each data set gets its
/// own dash pattern so it stays distinguishable in black and white.
fn line_dash(i: usize, style: Style) -> LineStyle {
    if style == Style::LinesPoints {
        return LineStyle::Solid;
    }
    match i % MAX_SERIES {
        0 => LineStyle::Solid,
        1 => LineStyle::Dash,
        2 => LineStyle::Dot,
        3 => LineStyle::DashDot,
        _ => LineStyle::DashDotDot,
    }
}

fn marker(shape: usize, x: i32, y: i32, color: Color) {
    let r = 4;
    draw::set_draw_color(color);
    match shape % MAX_SERIES {
        0 => {
            draw::draw_pie(x - r, y - r, 2 * r + 1, 2 * r + 1, 0.0, 360.0);
        }
        1 => draw::draw_rectf(x - r, y - r, 2 * r, 2 * r),
        2 => draw::draw_polygon(x, y - r - 1, x - r - 1, y + r, x + r + 1, y + r),
        3 => {
            draw::begin_polygon();
            draw::vertex((x) as f64, (y - r - 1) as f64);
            draw::vertex((x + r + 1) as f64, y as f64);
            draw::vertex(x as f64, (y + r + 1) as f64);
            draw::vertex((x - r - 1) as f64, y as f64);
            draw::end_polygon();
        }
        _ => draw::draw_polygon(x, y + r + 1, x - r - 1, y - r, x + r + 1, y - r),
    }
}

/// Draw a whole graph into the rectangle (x, y, w, h). Used for the screen,
/// printing and image export alike.
pub fn draw_graph(sheet: &Sheet, spec: &PlotSpec, lang: Lang, x: i32, y: i32, w: i32, h: i32) {
    draw::push_clip(x, y, w, h);
    draw::set_draw_color(Color::White);
    draw::draw_rectf(x, y, w, h);

    let data: Vec<Vec<Point>> = spec.series.iter().map(|s| plot::extract(sheet, spec, s).points).collect();
    let all: Vec<Point> = data.iter().flatten().copied().collect();
    // fits of the data sets that have one, from the plotted points
    let fits: Vec<Option<Result<FitResult, FitProblem>>> =
        spec.series.iter().zip(&data).map(|(s, pts)| s.fit.as_ref().map(|m| plot::fit_series(pts, s.ex, s.ey, m))).collect();

    // title
    let mut top = y + 12;
    if !spec.title.trim().is_empty() {
        draw::set_font(Font::HelveticaBold, 16);
        draw::set_draw_color(Color::Black);
        draw::draw_text2(&spec.title, x, y + 6, w, 24, Align::Center);
        top = y + 38;
    }

    let Some(((x0, x1), (y0, y1))) = plot::data_range(&all, spec.x_log, spec.y_log) else {
        draw::set_font(Font::Helvetica, 14);
        draw::set_draw_color(Color::from_hex(0x777777));
        let msg = if spec.series.is_empty() { lang.t().g_hint_add } else { lang.t().g_empty };
        draw::draw_text2(msg, x, y, w, h, Align::Center);
        draw::pop_clip();
        return;
    };

    // provisional plot area to choose tick counts, then measure labels
    let tick_font = 12;
    let ax = plot::axis_for(x0, x1, spec.x_min, spec.x_max, spec.x_log, ((w - 120) / 90).clamp(2, 10) as usize);
    let ay = plot::axis_for(y0, y1, spec.y_min, spec.y_max, spec.y_log, ((h - 120) / 55).clamp(2, 10) as usize);
    let color = |i: usize| Color::from_hex(COLORS[spec.series[i].mark % MAX_SERIES]);
    draw::set_font(Font::Helvetica, tick_font);
    let ylab_w = ay.ticks.iter().map(|v| draw::width(&ay.label(*v)) as i32).max().unwrap_or(20);
    let has_ylabel = !spec.y_label.trim().is_empty();
    let has_xlabel = !spec.x_label.trim().is_empty();
    let left = x + 10 + if has_ylabel { 24 } else { 0 } + ylab_w + 8;
    let right = x + w - 20;
    let bottom = y + h - 10 - if has_xlabel { 24 } else { 0 } - 20;
    let (pw, ph) = (right - left, bottom - top);
    if pw < 40 || ph < 40 {
        draw::pop_clip();
        return;
    }
    let fx = |v: f64| left + (ax.frac(v) * pw as f64).round() as i32;
    let fy = |v: f64| bottom - (ay.frac(v) * ph as f64).round() as i32;

    // fitted curves in pixels, over each data set's x range (clamped so a
    // curve heading off to infinity stays within what FLTK can draw)
    let to_px = |(vx, vy): (f64, f64)| (fx(vx).clamp(-30000, 30000), fy(vy).clamp(-30000, 30000));
    let curves: Vec<(usize, Vec<Vec<(i32, i32)>>)> = fits
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let Some(Ok(f)) = f else { return None };
            let lo = data[i].iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
            let hi = data[i].iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
            let segs = plot::fit_curve(f, lo, hi, spec.x_log, spec.y_log);
            Some((i, segs.into_iter().map(|c| c.into_iter().map(to_px).collect()).collect()))
        })
        .collect();
    // what the legend and the fit box should avoid covering, with weights:
    // hiding a data point is worse than hiding a stretch of fitted line
    let mut occupied: Vec<(i32, i32, usize)> = all.iter().map(|p| (fx(p.x), fy(p.y), 10)).collect();
    for (_, segs) in &curves {
        for w in segs.iter().flat_map(|c| c.windows(2)) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let n = ((x1 - x0).abs().max((y1 - y0).abs()) / 8).clamp(1, 200);
            occupied.extend((0..=n).map(|k| (x0 + (x1 - x0) * k / n, y0 + (y1 - y0) * k / n, 1)));
        }
    }
    // corner (top right, top left, bottom right, bottom left) where a w×h box
    // covers the least of those, staying clear of `avoid` when possible
    let corner = |bw: i32, bh: i32, avoid: Option<(i32, i32, i32, i32)>| {
        let corners = [
            (right - bw - 8, top + 8),
            (left + 8, top + 8),
            (right - bw - 8, bottom - bh - 8),
            (left + 8, bottom - bh - 8),
        ];
        let overlaps = |(cx, cy): (i32, i32)| {
            avoid.is_some_and(|(ax, ay, aw, ah)| cx < ax + aw + 4 && ax < cx + bw + 4 && cy < ay + ah + 4 && ay < cy + bh + 4)
        };
        let hidden = |(cx, cy): (i32, i32)| {
            let inside = |px: i32, py: i32| px >= cx - 6 && px <= cx + bw + 6 && py >= cy - 6 && py <= cy + bh + 6;
            occupied.iter().filter(|&&(px, py, _)| inside(px, py)).map(|o| o.2).sum::<usize>()
        };
        corners.into_iter().min_by_key(|c| (overlaps(*c), hidden(*c))).unwrap()
    };

    // grid, ticks and tick labels
    draw::set_line_style(LineStyle::Solid, 1);
    // minor ticks (log axes): faint grid and short marks
    for &v in &ax.minor {
        let px = fx(v);
        draw::set_draw_color(Color::from_hex(0xf2f2f2));
        draw::draw_line(px, top, px, bottom);
        draw::set_draw_color(Color::Black);
        draw::draw_line(px, bottom, px, bottom - 3);
    }
    for &v in &ay.minor {
        let py = fy(v);
        draw::set_draw_color(Color::from_hex(0xf2f2f2));
        draw::draw_line(left, py, right, py);
        draw::set_draw_color(Color::Black);
        draw::draw_line(left, py, left + 3, py);
    }
    for &v in &ax.ticks {
        let px = fx(v);
        draw::set_draw_color(Color::from_hex(0xe6e6e6));
        draw::draw_line(px, top, px, bottom);
        draw::set_draw_color(Color::Black);
        draw::draw_line(px, bottom, px, bottom - 5);
        draw::draw_text2(&ax.label(v), px - 50, bottom + 3, 100, 16, Align::Center | Align::Top);
    }
    for &v in &ay.ticks {
        let py = fy(v);
        draw::set_draw_color(Color::from_hex(0xe6e6e6));
        draw::draw_line(left, py, right, py);
        draw::set_draw_color(Color::Black);
        draw::draw_line(left, py, left + 5, py);
        draw::draw_text2(&ay.label(v), left - 6 - ylab_w, py - 8, ylab_w, 16, Align::Right);
    }
    draw::set_draw_color(Color::Black);
    draw::draw_rect(left, top, pw + 1, ph + 1);

    // axis labels
    draw::set_font(Font::Helvetica, 14);
    if has_xlabel {
        draw::draw_text2(&spec.x_label, left, bottom + 22, pw, 22, Align::Center);
    }
    if has_ylabel {
        let tw = draw::width(&spec.y_label) as i32;
        draw::draw_text_angled(90, &spec.y_label, x + 10 + 16, top + ph / 2 + tw / 2);
    }

    // data: error bars first, then markers on top
    draw::push_clip(left, top, pw + 1, ph + 1);
    for (i, pts) in data.iter().enumerate() {
        let style = spec.series[i].style;
        if style.has_lines() && pts.len() > 1 {
            draw::set_draw_color(color(i));
            draw::set_line_style(line_dash(spec.series[i].mark, style), 2);
            for w in pts.windows(2) {
                draw::draw_line(fx(w[0].x), fy(w[0].y), fx(w[1].x), fy(w[1].y));
            }
            draw::set_line_style(LineStyle::Solid, 0);
        }
    }
    for (i, segs) in &curves {
        draw::set_draw_color(color(*i));
        draw::set_line_style(LineStyle::Solid, 2);
        for w in segs.iter().flat_map(|c| c.windows(2)) {
            draw::draw_line(w[0].0, w[0].1, w[1].0, w[1].1);
        }
        draw::set_line_style(LineStyle::Solid, 0);
    }
    for (i, pts) in data.iter().enumerate() {
        let col = color(i);
        draw::set_draw_color(col);
        draw::set_line_style(LineStyle::Solid, 1);
        for p in pts {
            let (px, py) = (fx(p.x), fy(p.y));
            // on a log axis a bar reaching zero or below runs off the edge, with no cap
            if p.ey > 0.0 {
                let off = spec.y_log && p.y - p.ey <= 0.0;
                let (a, b) = (if off { bottom + 2 } else { fy(p.y - p.ey) }, fy(p.y + p.ey));
                draw::draw_line(px, a, px, b);
                if !off {
                    draw::draw_line(px - 3, a, px + 3, a);
                }
                draw::draw_line(px - 3, b, px + 3, b);
            }
            if p.ex > 0.0 {
                let off = spec.x_log && p.x - p.ex <= 0.0;
                let (a, b) = (if off { left - 2 } else { fx(p.x - p.ex) }, fx(p.x + p.ex));
                draw::draw_line(a, py, b, py);
                if !off {
                    draw::draw_line(a, py - 3, a, py + 3);
                }
                draw::draw_line(b, py - 3, b, py + 3);
            }
        }
        if spec.series[i].style.has_markers() {
            for p in pts {
                marker(spec.series[i].mark, fx(p.x), fy(p.y), col);
            }
        }
    }
    draw::pop_clip();

    // legend when there is more than one data set
    let mut legend_rect = None;
    if spec.series.len() > 1 {
        draw::set_font(Font::Helvetica, 13);
        let lw = spec.series.iter().map(|s| draw::width(&s.name) as i32).max().unwrap_or(0) + 46;
        let lh = 20 * spec.series.len() as i32 + 8;
        // corner where the legend hides the fewest points and lines (ties: top right)
        let (lx, ly) = corner(lw, lh, None);
        legend_rect = Some((lx, ly, lw, lh));
        draw::set_draw_color(Color::White);
        draw::draw_rectf(lx, ly, lw, lh);
        draw::set_draw_color(Color::from_hex(0xaaaaaa));
        draw::draw_rect(lx, ly, lw, lh);
        for (i, s) in spec.series.iter().enumerate() {
            let cy = ly + 14 + 20 * i as i32;
            draw_sample(s, lx + 6, cy);
            draw::set_draw_color(Color::Black);
            draw::draw_text2(&s.name, lx + 38, cy - 9, lw - 40, 18, Align::Left);
        }
    }

    // box with the fitted function and parameters: "y = a + b·x",
    // "a = 1.03 ± 0.05" etc. With several data sets each fit is headed by
    // its name and a sample of its line.
    if fits.iter().any(Option::is_some) {
        let t = lang.t();
        let multi = spec.series.len() > 1;
        // (sample of data set i, x offset, text)
        let mut lines: Vec<(Option<usize>, i32, String)> = Vec::new();
        let ind = if multi { 38 } else { 8 };
        for (i, f) in fits.iter().enumerate() {
            let (Some(f), Some(model)) = (f, &spec.series[i].fit) else { continue };
            if multi {
                lines.push((Some(i), 38, spec.series[i].name.clone()));
            }
            match f {
                Ok(f) => {
                    lines.push((None, ind, model.equation()));
                    for k in 0..f.names.len() {
                        lines.push((None, ind, format!("{} = {}", f.names[k], plot::value_pm(f.values[k], f.sigmas[k]))));
                    }
                }
                Err(p) => lines.push((None, ind, t.g_fit_fail.replace("{}", &fit_problem_text(p, lang)))),
            }
        }
        draw::set_font(Font::Helvetica, 13);
        let bw = lines.iter().map(|(_, off, s)| off + draw::width(s) as i32).max().unwrap_or(0) + 10;
        let bh = 18 * lines.len() as i32 + 8;
        let (bx, by) = corner(bw, bh, legend_rect);
        draw::set_draw_color(Color::White);
        draw::draw_rectf(bx, by, bw, bh);
        draw::set_draw_color(Color::from_hex(0xaaaaaa));
        draw::draw_rect(bx, by, bw, bh);
        for (k, (sample, off, text)) in lines.iter().enumerate() {
            let cy = by + 13 + 18 * k as i32;
            if let Some(i) = sample {
                draw::set_draw_color(color(*i));
                draw::set_line_style(LineStyle::Solid, 2);
                draw::draw_line(bx + 6, cy, bx + 30, cy);
                draw::set_line_style(LineStyle::Solid, 0);
            }
            draw::set_draw_color(Color::Black);
            draw::draw_text2(text, bx + off, cy - 9, bw - off - 2, 18, Align::Left);
        }
    }
    draw::set_line_style(LineStyle::Solid, 0);
    draw::pop_clip();
}

// ================================================================ windows

/// A graph and its window. Kept in `Ui::graphs` while the file is open, also
/// when the window is closed (hidden): the Graph menu shows it again, and it
/// is saved with the file. Edits to the sheet redraw it and a language change
/// relabels it.
#[derive(Clone)]
pub struct GraphWin {
    pub win: Window,
    pub view: Frame,
    pub spec: Rc<RefCell<PlotSpec>>,
    /// axes and titles, fit, save image, print, delete graph | add, edit,
    /// remove, up, down
    buttons: [Button; 10],
    list: HoldBrowser,
    list_label: Frame,
    pub number: usize,
    /// Called after the graph changes: redraws the main window's title (the
    /// file now has unsaved changes) and the Graph menu (titles).
    on_change: Rc<dyn Fn()>,
}

impl GraphWin {
    pub fn relabel(&mut self, lang: Lang) {
        let t = lang.t();
        let props = format!("{}...", t.g_props);
        let labels = [props.as_str(), t.g_fit_btn, t.g_save_img, t.g_print, t.g_add_btn, t.g_edit_btn, t.g_remove];
        for (b, l) in self.buttons.iter_mut().zip(labels) {
            b.set_label(l);
        }
        self.buttons[7].set_label("@8->");
        self.buttons[7].set_tooltip(t.g_up);
        self.buttons[8].set_label("@2->");
        self.buttons[8].set_tooltip(t.g_down);
        self.buttons[9].set_label(t.g_delete_graph);
        self.buttons[1].set_tooltip(t.g_fit_title);
        self.buttons[4].set_tooltip(&t.g_max_series.replace("{}", &MAX_SERIES.to_string()));
        self.list_label.set_label(t.g_series_list);
        let title = self.title(lang);
        self.win.set_label(&format!("{} — carcará", title));
    }

    /// The graph's title, or "Gráfico n" if it has none.
    pub fn title(&self, lang: Lang) -> String {
        let spec = self.spec.borrow();
        if spec.title.trim().is_empty() {
            lang.t().g_window.replace("{}", &self.number.to_string())
        } else {
            spec.title.clone()
        }
    }

    /// Redraw after a change to the graph, and tell the main window.
    fn changed(&mut self) {
        self.view.redraw();
        (self.on_change)();
    }

    fn selected(&self) -> Option<usize> {
        let v = self.list.value();
        if v >= 1 { Some(v as usize - 1) } else { None }
    }

    /// Rebuild the list of data sets (name with a sample of its line and
    /// marker), selecting line `select` (0-based) if given.
    fn refresh_list(&mut self, select: Option<usize>) {
        let names: Vec<(String, Option<RgbImage>)> = self.spec.borrow().series.iter().map(|s| (s.name.clone(), sample_icon(s))).collect();
        self.list.clear();
        for (i, (name, icon)) in names.into_iter().enumerate() {
            self.list.add(&format!("@.{}", name)); // "@." = no formatting codes in the name
            self.list.set_icon(i as i32 + 1, icon);
        }
        if let Some(i) = select.filter(|&i| i < self.list.size() as usize) {
            self.list.select(i as i32 + 1);
        }
        self.update_buttons();
    }

    fn update_buttons(&mut self) {
        let n = self.spec.borrow().series.len();
        let sel = self.selected();
        let states = [n > 0, n < MAX_SERIES, sel.is_some(), sel.is_some(), sel.is_some_and(|i| i > 0), sel.is_some_and(|i| i + 1 < n)];
        let fit_add_edit = [1, 4, 5, 6, 7, 8].map(|k| self.buttons[k].clone());
        for (mut b, on) in fit_add_edit.into_iter().zip(states) {
            if on { b.activate() } else { b.deactivate() }
        }
    }
}

/// Sample of a data set's line and marker, as in the legend.
fn draw_sample(s: &Series, x: i32, cy: i32) {
    let col = Color::from_hex(COLORS[s.mark % MAX_SERIES]);
    if s.style.has_lines() {
        draw::set_draw_color(col);
        draw::set_line_style(line_dash(s.mark, s.style), 2);
        draw::draw_line(x, cy, x + 24, cy);
        draw::set_line_style(LineStyle::Solid, 0);
    }
    if s.style.has_markers() {
        marker(s.mark, x + 12, cy, col);
    }
}

fn sample_icon(s: &Series) -> Option<RgbImage> {
    let (w, h) = (30, 16);
    let surf = ImageSurface::new(w, h, false);
    ImageSurface::push_current(&surf);
    draw::set_draw_color(Color::White);
    draw::draw_rectf(0, 0, w, h);
    draw_sample(s, 3, h / 2);
    let img = surf.image();
    ImageSurface::pop_current();
    img
}

/// Menu "Novo gráfico". With two or more columns selected that hold numbers,
/// the graph opens straight away with the data sets guessed from them;
/// otherwise the dialog for the first data set comes first.
pub fn new_graph(st: &St, ui: &Ui, a: CellRef, b: CellRef) {
    let (spec, direct) = {
        let s = st.borrow();
        let spec = guess_spec(&s.sheet, a, b, s.lang);
        let any = spec.series.iter().any(|se| !plot::extract(&s.sheet, &spec, se).points.is_empty());
        (spec, b.col > a.col && any)
    };
    if direct {
        open_window(st, ui, spec, true);
        return;
    }
    match series_dialog(st, &PlotSpec::default(), &spec.series[0], SeriesMode::New) {
        Some(se) => {
            let mut sp = PlotSpec { series: vec![se], ..Default::default() };
            labels_from_headers(&st.borrow().sheet, &mut sp);
            open_window(st, ui, sp, true);
        }
        None => {
            let _ = ui.table.clone().take_focus(); // the modal dialog took the keyboard
        }
    }
}

fn edit_selected(st: &St, g: &GraphWin) {
    let mut g = g.clone();
    let Some(i) = g.selected() else { return };
    let spec = g.spec.borrow().clone();
    let Some(cur) = spec.series.get(i) else { return };
    if let Some(se) = series_dialog(st, &spec, cur, SeriesMode::Edit) {
        g.spec.borrow_mut().series[i] = se;
        g.refresh_list(Some(i));
        g.changed();
    }
}

/// Make a graph window for `spec` and add it to `Ui::graphs` (and so to the
/// Graph menu); `show`: open the window now (graphs read from a file that
/// were closed when it was saved stay closed).
pub fn open_window(st: &St, ui: &Ui, spec: PlotSpec, show: bool) {
    let lang = st.borrow().lang;
    let number = {
        let mut n = ui.graph_count.borrow_mut();
        *n += 1;
        *n
    };
    let mut win = Window::default().with_size(960, 560);
    win.make_resizable(true);
    let mut col = Flex::default_fill().column();
    col.set_margin(0);
    col.set_pad(0);
    let mut bar = Flex::default().row();
    bar.set_margin(4);
    bar.set_pad(6);
    let props = Button::default();
    let fit = Button::default();
    let save = Button::default();
    let print = Button::default();
    Frame::default();
    let delete = Button::default();
    bar.fixed(&props, 170);
    bar.fixed(&fit, 110);
    bar.fixed(&save, 150);
    bar.fixed(&print, 110);
    bar.fixed(&delete, 140);
    bar.end();
    col.fixed(&bar, 36);
    let mut body = Flex::default().row();
    body.set_margin(0);
    body.set_pad(0);
    let mut view = Frame::default();
    view.set_frame(FrameType::FlatBox);
    view.set_color(Color::White);
    let mut panel = Flex::default().column();
    panel.set_margin(6);
    panel.set_pad(6);
    let mut list_label = Frame::default();
    list_label.set_align(Align::Left | Align::Inside);
    let mut list = HoldBrowser::default();
    list.set_trigger(CallbackTrigger::ReleaseAlways);
    let add = Button::default();
    let edit = Button::default();
    let remove = Button::default();
    let mut arrows = Flex::default().row();
    arrows.set_pad(6);
    let up = Button::default();
    let down = Button::default();
    arrows.end();
    panel.fixed(&list_label, 20);
    panel.fixed(&add, 30);
    panel.fixed(&edit, 30);
    panel.fixed(&remove, 30);
    panel.fixed(&arrows, 30);
    panel.end();
    body.fixed(&panel, 200);
    body.end();
    col.end();
    win.end();

    let spec = Rc::new(RefCell::new(spec));
    {
        let st = st.clone();
        let spec = spec.clone();
        view.draw(move |f| {
            let Ok(s) = st.try_borrow() else { return };
            draw_graph(&s.sheet, &spec.borrow(), s.lang, f.x(), f.y(), f.w(), f.h());
        });
    }
    let mut g = GraphWin {
        win: win.clone(),
        view: view.clone(),
        spec: spec.clone(),
        buttons: [props, fit, save, print, add, edit, remove, up, down, delete],
        list,
        list_label,
        number,
        on_change: {
            let (st, ui) = (st.clone(), ui.clone());
            Rc::new(move || crate::graphs_changed(&st, &ui))
        },
    };
    g.relabel(lang);
    g.refresh_list(None);

    // axes and titles
    {
        let (st, g2) = (st.clone(), g.clone());
        g.buttons[0].set_callback(move |_| {
            let Ok(lang) = st.try_borrow().map(|s| s.lang) else { return };
            let cur = g2.spec.borrow().clone();
            if let Some(new) = props_dialog(lang, &cur) {
                *g2.spec.borrow_mut() = new;
                let mut g3 = g2.clone();
                g3.relabel(lang);
                g3.changed();
            }
        });
    }
    // fits
    {
        let (st, g2) = (st.clone(), g.clone());
        g.buttons[1].set_callback(move |_| {
            let mut g3 = g2.clone();
            let cur = g3.spec.borrow().clone();
            if cur.series.is_empty() {
                return;
            }
            let sel = g3.selected().unwrap_or(0);
            if let Some(models) = fit_dialog(&st, &cur, sel) {
                for (s, m) in g3.spec.borrow_mut().series.iter_mut().zip(models) {
                    s.fit = m;
                }
                g3.changed();
            }
        });
    }
    {
        let (st, g2) = (st.clone(), g.clone());
        g.buttons[2].set_callback(move |_| save_image(&st, &g2));
    }
    {
        let (st, g2) = (st.clone(), g.clone());
        g.buttons[3].set_callback(move |_| print_graph(&st, &g2));
    }
    // delete the graph (asks first: it can't be undone)
    {
        let (st, ui, g2) = (st.clone(), ui.clone(), g.clone());
        g.buttons[9].set_callback(move |_| {
            let Ok(lang) = st.try_borrow().map(|s| s.lang) else { return };
            let t = lang.t();
            let q = t.g_delete_q.replace("{}", &g2.title(lang));
            // FLTK's second button is the Enter default: make that "Cancel"
            if dialog::choice2_default(&q, t.g_delete_graph, t.cancel, "") != Some(0) {
                return;
            }
            ui.graphs.borrow_mut().retain(|g| g.number != g2.number);
            let mut w = g2.win.clone();
            w.hide();
            app::add_timeout3(0.0, move |_| Window::delete(w.clone()));
            crate::graphs_changed(&st, &ui);
        });
    }
    // add a data set
    {
        let (st, g2) = (st.clone(), g.clone());
        g.buttons[4].set_callback(move |_| {
            let mut g3 = g2.clone();
            let cur = g3.spec.borrow().clone();
            if cur.series.len() >= MAX_SERIES {
                return;
            }
            let Some(new) = st.try_borrow().ok().map(|s| suggest_series(&s.sheet, &cur, s.lang)) else { return };
            if let Some(se) = series_dialog(&st, &cur, &new, SeriesMode::Add) {
                let n = {
                    let mut sp = g3.spec.borrow_mut();
                    sp.series.push(se);
                    if sp.series.len() == 1 {
                        if let Ok(s) = st.try_borrow() {
                            labels_from_headers(&s.sheet, &mut sp);
                        }
                    }
                    sp.series.len()
                };
                g3.refresh_list(Some(n - 1));
                g3.changed();
            }
        });
    }
    {
        let (st, g2) = (st.clone(), g.clone());
        g.buttons[5].set_callback(move |_| edit_selected(&st, &g2));
    }
    // remove, move up, move down
    for (k, delta) in [(6, 0i32), (7, -1), (8, 1)] {
        let g2 = g.clone();
        g.buttons[k].set_callback(move |_| {
            let mut g3 = g2.clone();
            let Some(i) = g3.selected() else { return };
            let sel = {
                let mut sp = g3.spec.borrow_mut();
                let n = sp.series.len();
                if i >= n {
                    return;
                }
                if delta == 0 {
                    sp.series.remove(i);
                    if n > 1 { Some(i.min(n - 2)) } else { None }
                } else {
                    let j = i as i32 + delta;
                    if j < 0 || j >= n as i32 {
                        return;
                    }
                    sp.series.swap(i, j as usize);
                    Some(j as usize)
                }
            };
            g3.refresh_list(sel);
            g3.changed();
        });
    }
    // list: click selects, double click edits
    {
        let (st, g2) = (st.clone(), g.clone());
        g.list.set_callback(move |_| {
            let mut g3 = g2.clone();
            g3.update_buttons();
            if app::event_clicks() && g3.selected().is_some() {
                edit_selected(&st, &g3);
            }
        });
    }
    ui.graphs.borrow_mut().push(g);
    if show {
        win.show();
    }
    crate::graphs_changed(st, ui);
}

fn save_image(st: &St, g: &GraphWin) {
    let lang = st.borrow().lang;
    let t = lang.t();
    let mut d = dialog::NativeFileChooser::new(dialog::NativeFileChooserType::BrowseSaveFile);
    d.set_filter(&format!("{}\t*.png\n{}\t*.svg", t.png_files, t.svg_files));
    d.set_option(dialog::NativeFileChooserOptions::SaveAsConfirm);
    d.show();
    let mut path: PathBuf = d.filename();
    if path.as_os_str().is_empty() {
        return;
    }
    let is_svg = match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) {
        Some(e) if e == "svg" => true,
        Some(e) if e == "png" => false,
        _ => {
            // no extension typed: follow the chosen filter
            let svg = d.filter_value() == 1;
            path.set_extension(if svg { "svg" } else { "png" });
            svg
        }
    };
    let result = if is_svg { write_svg(st, g, &path) } else { write_png(st, g, &path) };
    if let Err(e) = result {
        dialog::message_default(&format!("{}\n{}", t.cant_save, e));
    }
}

fn write_svg(st: &St, g: &GraphWin, path: &std::path::Path) -> Result<(), String> {
    // SvgFileSurface panics if it can't create the file, so check first
    std::fs::File::create(path).map_err(|e| e.to_string())?;
    let (w, h) = (g.view.w(), g.view.h());
    let svg = SvgFileSurface::new(w, h, path);
    SvgFileSurface::push_current(&svg);
    if let Ok(s) = st.try_borrow() {
        draw_graph(&s.sheet, &g.spec.borrow(), s.lang, 0, 0, w, h);
    }
    SvgFileSurface::pop_current();
    drop(svg); // closes the file
    Ok(())
}

fn write_png(st: &St, g: &GraphWin, path: &std::path::Path) -> Result<(), String> {
    let (w, h) = (g.view.w(), g.view.h());
    let surf = ImageSurface::new(w, h, false);
    ImageSurface::push_current(&surf);
    if let Ok(s) = st.try_borrow() {
        draw_graph(&s.sheet, &g.spec.borrow(), s.lang, 0, 0, w, h);
    }
    let img = surf.image();
    ImageSurface::pop_current();
    let img = img.ok_or("image")?;
    let data = img.to_rgb_data();
    let (iw, ih) = (img.data_w() as u32, img.data_h() as u32);
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), iw, ih);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&data).map_err(|e| e.to_string())?;
    Ok(())
}

fn print_graph(st: &St, g: &GraphWin) {
    let lang = st.borrow().lang;
    let mut p = Printer::default();
    if p.begin_job(1).is_err() {
        return; // cancelled in the print dialog
    }
    let ok = (|| -> Result<(), fltk::prelude::FltkError> {
        p.begin_page()?;
        let (pw, ph) = p.printable_rect();
        // draw at a fixed logical size with landscape proportions, scaled to the page
        let (w, h) = (900, 600);
        let sc = (pw as f32 / w as f32).min(ph as f32 / h as f32);
        p.scale(sc, sc);
        if let Ok(s) = st.try_borrow() {
            draw_graph(&s.sheet, &g.spec.borrow(), s.lang, 0, 0, w, h);
        }
        p.end_page()?;
        Ok(())
    })();
    p.end_job();
    if ok.is_err() {
        dialog::message_default(lang.t().g_cant_print);
    }
}
