//! Graph GUI: the "new graph" dialog and the graph windows (drawing, live
//! update, printing, image export). The data side lives in `plot.rs`.

use crate::formula::{col_name, CellRef};
use crate::i18n::{Lang, Texts};
use crate::plot::{self, ErrSpec, FitProblem, PlotSpec, Point, Series, Style, MAX_SERIES};
use crate::regress::Fit;
use crate::sheet::Sheet;
use crate::{St, Ui};
use fltk::{
    app,
    button::{Button, CheckButton},
    dialog, draw,
    draw::LineStyle,
    enums::{Align, CallbackTrigger, Color, Font, FrameType},
    frame::Frame,
    group::Flex,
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

/// An open graph window. Kept in `Ui::graphs` so edits to the sheet redraw it
/// and a language change relabels its buttons.
#[derive(Clone)]
pub struct GraphWin {
    pub win: Window,
    pub view: Frame,
    pub spec: Rc<RefCell<PlotSpec>>,
    pub buttons: [Button; 3], // edit, save image, print
    pub number: usize,
}

impl GraphWin {
    pub fn relabel(&mut self, lang: Lang) {
        let t = lang.t();
        self.buttons[0].set_label(t.g_edit_btn);
        self.buttons[1].set_label(t.g_save_img);
        self.buttons[2].set_label(t.g_print);
        let spec = self.spec.borrow();
        let title = if spec.title.trim().is_empty() {
            t.g_window.replace("{}", &self.number.to_string())
        } else {
            spec.title.clone()
        };
        self.win.set_label(&format!("{} — carcará", title));
    }
}

// ================================================================ dialog

/// Escape text for an FLTK menu/choice label ('/' makes submenus, '&' shortcuts).
/// `add_choice` also splits on '|'.
pub(crate) fn menu_label(s: &str) -> String {
    s.replace('\\', "\\\\").replace('/', "\\/").replace('&', "&&").replace('|', "¦")
}

struct SeriesRow {
    on: CheckButton,
    name: Input,
    x: Choice,
    y: Choice,
    ex: Choice,
    ex_val: Input,
    ey: Choice,
    ey_val: Input,
    style: Choice,
    fit: CheckButton,
}

pub(crate) fn fit_problem_text(p: FitProblem, t: &Texts) -> &'static str {
    match p {
        FitProblem::TooFew => t.g_fit_few,
        FitProblem::SameX => t.g_fit_samex,
        FitProblem::BadSigma => t.g_fit_sigma,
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

/// Initial spec for a new graph, guessed from the selection (columns a..=b).
///   2 columns: X, Y          3 columns: X, Y, σY
///   4 columns: X, σX, Y, σY  5 or more: X, then one data set per column
/// With a single column selected, the first two numeric columns are used.
pub fn guess_spec(sheet: &Sheet, a: CellRef, b: CellRef, lang: Lang) -> PlotSpec {
    let t = lang.t();
    let (_, ncols) = sheet.extent();
    let width = b.col - a.col + 1;
    let mut series: Vec<Series> = Vec::new();
    let s = |x, y, ex, ey| Series { name: String::new(), x_col: x, y_col: y, ex, ey, style: Style::Points, fit: false };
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
    // rows: inside the selection if several rows are selected, else all data
    let (from, to) = if b.row > a.row {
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
        plot::numeric_rows(sheet, &cols).unwrap_or((1, 1))
    };
    for (i, s) in series.iter_mut().enumerate() {
        s.name = plot::header(sheet, s.y_col, from).unwrap_or_else(|| format!("{} {}", t.g_series, i + 1));
    }
    let x_label = plot::header(sheet, series[0].x_col, from).unwrap_or_default();
    let y_label = if series.len() == 1 { plot::header(sheet, series[0].y_col, from).unwrap_or_default() } else { String::new() };
    PlotSpec { series, row_from: from, row_to: to, title: String::new(), x_label, y_label, x_log: false, y_log: false }
}

/// Show the graph dialog. Returns the chosen spec, or None if cancelled.
pub fn dialog(st: &St, initial: &PlotSpec, editing: bool) -> Option<PlotSpec> {
    let (lang, col_names, ncols, headers) = {
        let s = st.borrow();
        let (rows, ncols) = s.sheet.extent();
        let _ = rows;
        let ncols = ncols.max(initial.series.iter().map(|s| s.x_col.max(s.y_col) + 1).max().unwrap_or(1)).max(2);
        let first = initial.row_from;
        let names: Vec<String> = (0..ncols)
            .map(|c| match plot::header(&s.sheet, c, first) {
                Some(h) => menu_label(&format!("{} — {}", col_name(c), h)),
                None => col_name(c),
            })
            .collect();
        let headers: Vec<Option<String>> = (0..ncols).map(|c| plot::header(&s.sheet, c, first)).collect();
        (s.lang, names, ncols, headers)
    };
    let t = lang.t();

    const W: i32 = 960;
    const RH: i32 = 30;
    let h = 36 + RH * MAX_SERIES as i32 + 12 + 38 + 3 * 32 + 8 + 48 + 46;
    let mut win = Window::default().with_size(W, h).with_label(if editing { t.g_edit } else { t.g_new });
    win.set_border(true);

    // column layout of the series table: (x, width)
    let cx = [(10, 24), (38, 124), (166, 125), (295, 125), (424, 102), (530, 56), (592, 102), (698, 56), (760, 130), (898, 56)];
    let heads = ["", t.g_name, t.g_x, t.g_y, t.g_ex, "", t.g_ey, "", t.g_style, t.g_fit];
    for (i, hd) in heads.iter().enumerate() {
        if !hd.is_empty() {
            let mut f = Frame::new(cx[i].0, 12, cx[i].1, 20, None);
            f.set_label(hd);
            f.set_align(Align::Left | Align::Inside);
            f.set_label_color(Color::from_hex(0x555555));
            if i == 9 {
                f.set_tooltip(t.g_fit_tip);
            }
        }
    }

    let mut rows: Vec<SeriesRow> = Vec::new();
    for i in 0..MAX_SERIES {
        let y = 36 + i as i32 * RH;
        let on = CheckButton::new(cx[0].0, y, cx[0].1, 24, None);
        let name = Input::new(cx[1].0, y, cx[1].1, 26, None);
        let mut x = Choice::new(cx[2].0, y, cx[2].1, 26, None);
        let mut yc = Choice::new(cx[3].0, y, cx[3].1, 26, None);
        let mut ex = Choice::new(cx[4].0, y, cx[4].1, 26, None);
        let ex_val = Input::new(cx[5].0, y, cx[5].1, 26, None);
        let mut ey = Choice::new(cx[6].0, y, cx[6].1, 26, None);
        let ey_val = Input::new(cx[7].0, y, cx[7].1, 26, None);
        let mut style = Choice::new(cx[8].0, y, cx[8].1, 26, None);
        let mut fit = CheckButton::new(cx[9].0 + 14, y, 24, 24, None);
        fit.set_tooltip(t.g_fit_tip);
        for st_name in t.g_styles {
            style.add_choice(&menu_label(st_name));
        }
        for c in &col_names {
            x.add_choice(c);
            yc.add_choice(c);
        }
        for e in [&mut ex, &mut ey] {
            e.add_choice(&menu_label(t.g_none));
            e.add_choice(&menu_label(t.g_const));
            for c in &col_names {
                e.add_choice(c);
            }
        }
        rows.push(SeriesRow { on, name, x, y: yc, ex, ex_val, ey, ey_val, style, fit });
    }
    // fill from the initial spec; unused rows suggest columns not used yet
    let used: Vec<usize> = initial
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
        .collect();
    let mut spare = (0..ncols).filter(|c| !used.contains(c)).chain(std::iter::repeat(initial.series[0].y_col));
    for (i, r) in rows.iter_mut().enumerate() {
        match initial.series.get(i) {
            Some(s) => {
                r.on.set_checked(true);
                r.name.set_value(&s.name);
                r.x.set_value(s.x_col as i32);
                r.y.set_value(s.y_col as i32);
                let (ei, ev) = err_to_choice(s.ex);
                r.ex.set_value(ei);
                r.ex_val.set_value(&ev);
                let (ei, ev) = err_to_choice(s.ey);
                r.ey.set_value(ei);
                r.ey_val.set_value(&ev);
                r.style.set_value(Style::ALL.iter().position(|x| *x == s.style).unwrap_or(0) as i32);
                r.fit.set_checked(s.fit);
            }
            None => {
                r.on.set_checked(false);
                r.name.set_value(&format!("{} {}", t.g_series, i + 1));
                let x0 = initial.series[0].x_col;
                r.x.set_value(x0 as i32);
                r.y.set_value(spare.next().unwrap_or(0) as i32);
                r.ex.set_value(0);
                r.ey.set_value(0);
                r.style.set_value(0);
                r.fit.set_checked(false);
            }
        }
    }

    let y0 = 36 + MAX_SERIES as i32 * RH + 12;
    let mut lf = Frame::new(10, y0, 90, 26, None);
    lf.set_label(t.g_rows_from);
    lf.set_align(Align::Left | Align::Inside);
    let mut from = Input::new(104, y0, 60, 26, None);
    from.set_value(&(initial.row_from + 1).to_string());
    let mut lt = Frame::new(170, y0, 36, 26, None);
    lt.set_label(t.g_rows_to);
    let mut to = Input::new(210, y0, 60, 26, None);
    to.set_value(&(initial.row_to + 1).to_string());
    let mut xlog = CheckButton::new(340, y0, 220, 26, None);
    xlog.set_label(t.g_xlog);
    xlog.set_checked(initial.x_log);
    let mut ylog = CheckButton::new(570, y0, 220, 26, None);
    ylog.set_label(t.g_ylog);
    ylog.set_checked(initial.y_log);

    let mut labels = Vec::new();
    for (i, (lbl, val)) in [(t.g_title, &initial.title), (t.g_xlabel, &initial.x_label), (t.g_ylabel, &initial.y_label)]
        .into_iter()
        .enumerate()
    {
        let y = y0 + 38 + i as i32 * 32;
        let mut f = Frame::new(10, y, 90, 26, None);
        f.set_label(lbl);
        f.set_align(Align::Left | Align::Inside);
        let mut inp = Input::new(104, y, W - 114, 26, None);
        inp.set_value(val);
        labels.push(inp);
    }

    let mut summary = Frame::new(10, h - 90, W - 20, 44, None);
    summary.set_align(Align::Left | Align::Inside | Align::Wrap);
    summary.set_frame(FrameType::FlatBox);
    let mut cancel = Button::new(W - 330, h - 38, 110, 30, None);
    cancel.set_label(t.cancel);
    let mut ok = Button::new(W - 210, h - 38, 200, 30, None);
    ok.set_label(t.g_ok);
    win.end();
    win.make_modal(true);

    // --- read the widgets back into a spec
    let rows = Rc::new(rows);
    let read = {
        let rows = rows.clone();
        let (from, to, labels) = (from.clone(), to.clone(), labels.clone());
        let (xlog, ylog) = (xlog.clone(), ylog.clone());
        move || -> Result<PlotSpec, &'static str> {
            let f: usize = from.value().trim().parse().map_err(|_| t.g_bad_rows)?;
            let l: usize = to.value().trim().parse().map_err(|_| t.g_bad_rows)?;
            if f == 0 || l < f {
                return Err(t.g_bad_rows);
            }
            let mut series = Vec::new();
            for r in rows.iter() {
                if !r.on.is_checked() {
                    continue;
                }
                let ex = choice_to_err(r.ex.value(), &r.ex_val.value()).map_err(|_| t.g_bad_const)?;
                let ey = choice_to_err(r.ey.value(), &r.ey_val.value()).map_err(|_| t.g_bad_const)?;
                series.push(Series {
                    name: r.name.value(),
                    x_col: r.x.value().max(0) as usize,
                    y_col: r.y.value().max(0) as usize,
                    ex,
                    ey,
                    style: Style::ALL[(r.style.value().max(0) as usize).min(2)],
                    fit: r.fit.is_checked(),
                });
            }
            if series.is_empty() {
                return Err(t.g_no_series);
            }
            Ok(PlotSpec {
                series,
                row_from: f - 1,
                row_to: l - 1,
                title: labels[0].value(),
                x_label: labels[1].value(),
                y_label: labels[2].value(),
                x_log: xlog.is_checked(),
                y_log: ylog.is_checked(),
            })
        }
    };
    let read = Rc::new(read);

    // --- live summary + enabling widgets
    let update = {
        let rows = rows.clone();
        let read = read.clone();
        let st = st.clone();
        let summary = summary.clone();
        move || {
            let mut summary = summary.clone();
            for r in rows.iter() {
                let on = r.on.is_checked();
                for w in [r.name.as_base_widget(), r.x.as_base_widget(), r.y.as_base_widget(), r.ex.as_base_widget(), r.ey.as_base_widget(), r.style.as_base_widget(), r.fit.as_base_widget()] {
                    let mut w = w;
                    if on { w.activate() } else { w.deactivate() }
                }
                let mut ev = r.ex_val.clone();
                if on && r.ex.value() == 1 { ev.activate() } else { ev.deactivate() }
                let mut ev = r.ey_val.clone();
                if on && r.ey.value() == 1 { ev.activate() } else { ev.deactivate() }
            }
            let (msg, warn) = match read() {
                Err(e) => (e.to_string(), true),
                Ok(spec) => {
                    let s = st.borrow();
                    let mut parts = Vec::new();
                    let mut total = 0;
                    let mut any_skipped = false;
                    for (i, se) in spec.series.iter().enumerate() {
                        let e = plot::extract(&s.sheet, &spec, se);
                        total += e.points.len();
                        let mut p = format!("{}: {}", se.name, t.g_points.replace("{}", &e.points.len().to_string()));
                        let rows_list = |v: &[usize]| {
                            let list: Vec<String> = v.iter().take(8).map(|r| (r + 1).to_string()).collect();
                            list.join(", ") + if v.len() > 8 { ", …" } else { "" }
                        };
                        if !e.skipped.is_empty() {
                            any_skipped = true;
                            p += &format!(" — {}", t.g_skipped.replace("{}", &rows_list(&e.skipped)));
                        }
                        if !e.nonpositive.is_empty() {
                            any_skipped = true;
                            p += &format!(" — {}", t.g_nonpos.replace("{}", &rows_list(&e.nonpositive)));
                        }
                        if se.fit && !e.points.is_empty() {
                            if let Err(fp) = plot::fit_series(&e.points, se.ey) {
                                any_skipped = true;
                                p += &format!(" — {}", t.g_fit_fail.replace("{}", fit_problem_text(fp, t)));
                            }
                        }
                        let _ = i;
                        parts.push(p);
                    }
                    if total == 0 { (t.g_no_points.to_string(), true) } else { (parts.join("\n"), any_skipped) }
                }
            };
            summary.set_label(&msg);
            summary.set_color(if warn { Color::from_hex(0xfdf3d0) } else { Color::from_hex(0xe8f3e8) });
            summary.redraw();
        }
    };
    let update = Rc::new(update);
    update();
    // a data set's name follows its Y column's header until the user types one
    let headers = Rc::new(headers);
    for (i, r) in rows.iter().enumerate() {
        let default_name = format!("{} {}", t.g_series, i + 1);
        let auto = {
            let headers = headers.clone();
            let (yc, name) = (r.y.clone(), r.name.clone());
            move |force: bool| {
                let mut name = name.clone();
                let cur = name.value();
                let is_auto = cur.trim().is_empty() || cur == default_name || headers.iter().flatten().any(|h| *h == cur);
                if force || is_auto {
                    if let Some(Some(h)) = headers.get(yc.value().max(0) as usize) {
                        name.set_value(h);
                    }
                }
            }
        };
        let auto = Rc::new(auto);
        {
            let (u, a) = (update.clone(), auto.clone());
            r.fit.clone().set_callback({
                let u = update.clone();
                move |_| u()
            });
            r.on.clone().set_callback(move |_| {
                a(false);
                u()
            });
        }
        {
            let (u, a) = (update.clone(), auto.clone());
            r.y.clone().set_callback(move |_| {
                a(false);
                u()
            });
        }
    }
    for r in rows.iter() {
        for mut c in [r.x.clone(), r.ex.clone(), r.ey.clone(), r.style.clone()] {
            let u = update.clone();
            c.set_callback(move |_| u());
        }
        for mut i in [r.name.clone(), r.ex_val.clone(), r.ey_val.clone()] {
            let u = update.clone();
            i.set_trigger(CallbackTrigger::Changed);
            i.set_callback(move |_| u());
        }
    }
    for mut i in [from.clone(), to.clone()] {
        let u = update.clone();
        i.set_trigger(CallbackTrigger::Changed);
        i.set_callback(move |_| u());
    }
    for mut c in [xlog.clone(), ylog.clone()] {
        let u = update.clone();
        c.set_callback(move |_| u());
    }

    let result: Rc<RefCell<Option<PlotSpec>>> = Rc::new(RefCell::new(None));
    {
        let mut w = win.clone();
        cancel.set_callback(move |_| w.hide());
    }
    {
        let mut w = win.clone();
        let result = result.clone();
        let st = st.clone();
        ok.set_callback(move |_| {
            if let Ok(spec) = read() {
                let s = st.borrow();
                let total: usize = spec.series.iter().map(|se| plot::extract(&s.sheet, &spec, se).points.len()).sum();
                if total > 0 {
                    *result.borrow_mut() = Some(spec);
                    w.hide();
                }
            }
        });
    }
    win.show();
    while win.shown() {
        app::wait();
    }
    let r = result.borrow_mut().take();
    r
}

// ================================================================ drawing

/// Line pattern for a data set. With markers the shapes already tell data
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
    // straight-line fits of the data sets that ask for one, from the plotted points
    let fits: Vec<Option<Result<Fit, FitProblem>>> =
        spec.series.iter().zip(&data).map(|(s, pts)| s.fit.then(|| plot::fit_series(pts, s.ey))).collect();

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
        draw::draw_text2(lang.t().g_empty, x, y, w, h, Align::Center);
        draw::pop_clip();
        return;
    };

    // provisional plot area to choose tick counts, then measure labels
    let tick_font = 12;
    let axis = |lo, hi, log, n| if log { plot::make_log_axis(lo, hi, n) } else { plot::make_axis(lo, hi, n) };
    let ax = axis(x0, x1, spec.x_log, ((w - 120) / 90).clamp(2, 10) as usize);
    let ay = axis(y0, y1, spec.y_log, ((h - 120) / 55).clamp(2, 10) as usize);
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

    // fitted lines in pixels, over each data set's x range (clamped so a
    // log-axis curve heading to y = 0 stays within what FLTK can draw)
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
            draw::set_draw_color(Color::from_hex(COLORS[i % MAX_SERIES]));
            draw::set_line_style(line_dash(i, style), 2);
            for w in pts.windows(2) {
                draw::draw_line(fx(w[0].x), fy(w[0].y), fx(w[1].x), fy(w[1].y));
            }
            draw::set_line_style(LineStyle::Solid, 0);
        }
    }
    for (i, segs) in &curves {
        draw::set_draw_color(Color::from_hex(COLORS[i % MAX_SERIES]));
        draw::set_line_style(LineStyle::Solid, 2);
        for w in segs.iter().flat_map(|c| c.windows(2)) {
            draw::draw_line(w[0].0, w[0].1, w[1].0, w[1].1);
        }
        draw::set_line_style(LineStyle::Solid, 0);
    }
    for (i, pts) in data.iter().enumerate() {
        let col = Color::from_hex(COLORS[i % MAX_SERIES]);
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
                marker(i, fx(p.x), fy(p.y), col);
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
            let col = Color::from_hex(COLORS[i % MAX_SERIES]);
            if s.style.has_lines() {
                draw::set_draw_color(col);
                draw::set_line_style(line_dash(i, s.style), 2);
                draw::draw_line(lx + 6, cy, lx + 30, cy);
                draw::set_line_style(LineStyle::Solid, 0);
            }
            if s.style.has_markers() {
                marker(i, lx + 18, cy, col);
            }
            draw::set_draw_color(Color::Black);
            draw::draw_text2(&s.name, lx + 38, cy - 9, lw - 40, 18, Align::Left);
        }
    }

    // box with the fitted coefficients: "a = 1.03 ± 0.05" etc. With several
    // data sets each fit is headed by its name and a sample of its line.
    if fits.iter().any(Option::is_some) {
        let t = lang.t();
        let multi = spec.series.len() > 1;
        // (sample of data set i, x offset, text)
        let mut lines: Vec<(Option<usize>, i32, String)> = Vec::new();
        if fits.iter().any(|f| matches!(f, Some(Ok(_)))) {
            lines.push((None, 8, "y = a + b·x".to_string()));
        }
        let ind = if multi { 38 } else { 8 };
        for (i, f) in fits.iter().enumerate() {
            let Some(f) = f else { continue };
            if multi {
                lines.push((Some(i), 38, spec.series[i].name.clone()));
            }
            match f {
                Ok(f) => {
                    lines.push((None, ind, format!("a = {}", plot::value_pm(f.a, f.sa))));
                    lines.push((None, ind, format!("b = {}", plot::value_pm(f.b, f.sb))));
                }
                Err(p) => lines.push((None, ind, t.g_fit_fail.replace("{}", fit_problem_text(*p, t)))),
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
                draw::set_draw_color(Color::from_hex(COLORS[i % MAX_SERIES]));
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

pub fn open_window(st: &St, ui: &Ui, spec: PlotSpec) {
    let lang = st.borrow().lang;
    let number = {
        let mut n = ui.graph_count.borrow_mut();
        *n += 1;
        *n
    };
    let mut win = Window::default().with_size(760, 540);
    win.make_resizable(true);
    let mut col = Flex::default_fill().column();
    col.set_margin(0);
    col.set_pad(0);
    let mut bar = Flex::default().row();
    bar.set_margin(4);
    bar.set_pad(6);
    let edit = Button::default();
    let save = Button::default();
    let print = Button::default();
    Frame::default();
    bar.fixed(&edit, 100);
    bar.fixed(&save, 150);
    bar.fixed(&print, 110);
    bar.end();
    col.fixed(&bar, 36);
    let mut view = Frame::default();
    view.set_frame(FrameType::FlatBox);
    view.set_color(Color::White);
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
    let mut g = GraphWin { win: win.clone(), view: view.clone(), spec: spec.clone(), buttons: [edit, save, print], number };
    g.relabel(lang);

    {
        let (st, g2) = (st.clone(), g.clone());
        g.buttons[0].set_callback(move |_| {
            let current = g2.spec.borrow().clone();
            if let Some(new) = dialog(&st, &current, true) {
                *g2.spec.borrow_mut() = new;
                let mut g3 = g2.clone();
                if let Ok(s) = st.try_borrow() {
                    g3.relabel(s.lang);
                }
                g3.view.redraw();
            }
        });
    }
    {
        let (st, g2) = (st.clone(), g.clone());
        g.buttons[1].set_callback(move |_| save_image(&st, &g2));
    }
    {
        let (st, g2) = (st.clone(), g.clone());
        g.buttons[2].set_callback(move |_| print_graph(&st, &g2));
    }
    ui.graphs.borrow_mut().push(g);
    win.show();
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
