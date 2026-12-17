//! Linear regression dialog. It asks for the data (x, y, σy and σx) like the
//! graph dialog and writes a results table into the sheet. The table's values are LINFIT
//! formulas, so they follow later edits of the data, like graphs do.

use crate::formula::{col_name, format_number, format_number_sig, CellRef, CellSource};
use crate::graph::{choice_to_err, err_to_choice, menu_label};
use crate::i18n::Lang;
use crate::plot::{self, ErrSpec};
use crate::regress::{self, CollectError, SigmaArg};
use crate::sheet::Sheet;
use crate::St;
use fltk::{
    app,
    button::Button,
    enums::{Align, CallbackTrigger, Color, FrameType},
    frame::Frame,
    input::Input,
    menu::Choice,
    prelude::*,
    window::Window,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Debug, Clone, PartialEq)]
pub struct RegSpec {
    pub x_col: usize,
    pub y_col: usize,
    /// Uncertainty in y: none, constant, or a column.
    pub sig: ErrSpec,
    /// Uncertainty in x: none, constant, or a column.
    pub sx: ErrSpec,
    /// First and last row (0-based, inclusive).
    pub row_from: usize,
    pub row_to: usize,
    /// Top-left cell of the results table.
    pub out: CellRef,
}

/// Rows × columns of the results table.
pub const BLOCK_ROWS: usize = 13;
pub const BLOCK_COLS: usize = 3;

fn range_text(col: usize, from: usize, to: usize) -> String {
    format!("${c}${}:${c}${}", from + 1, to + 1, c = col_name(col))
}

/// The cells of the results table: (cell, input). Labels are text in the
/// current language; values are LINFIT formulas with absolute references.
pub fn results_block(spec: &RegSpec, lang: Lang) -> Vec<(CellRef, String)> {
    let t = lang.t();
    let xr = range_text(spec.x_col, spec.row_from, spec.row_to);
    let yr = range_text(spec.y_col, spec.row_from, spec.row_to);
    // (argument for LINFIT, description for the table)
    let sigma = |e: ErrSpec| match e {
        ErrSpec::None => (None, t.rt_none.to_string()),
        ErrSpec::Const(v) => (Some(format_number(v)), t.rt_const.replace("{}", &format_number(v))),
        ErrSpec::Column(c) => {
            let r = range_text(c, spec.row_from, spec.row_to);
            (Some(r.clone()), r.replace('$', ""))
        }
    };
    let (sy_arg, sy_desc) = sigma(spec.sig);
    let (sx_arg, sx_desc) = sigma(spec.sx);
    let weighted = sy_arg.is_some() || sx_arg.is_some();
    // LINFIT(x; y; "q"), LINFIT(x; y; σy; "q") or LINFIT(x; y; σy; σx; "q"),
    // with σy = 0 (y exact) when only σx is given
    let sig_arg = match (&sy_arg, &sx_arg) {
        (None, None) => String::new(),
        (Some(s), None) => format!("{}; ", s),
        (s, Some(x)) => format!("{}; {}; ", s.as_deref().unwrap_or("0"), x),
    };
    let f = |q: &str| format!("=LINFIT({}; {}; {}\"{}\")", xr, yr, sig_arg, q);
    let mut desc = t
        .rt_data
        .replace("{x}", &xr.replace('$', ""))
        .replace("{y}", &yr.replace('$', ""))
        .replace("{s}", &sy_desc);
    if sx_arg.is_some() {
        desc += &format!(" · σx: {}", sx_desc);
    }
    let last = if weighted { (t.rt_q, "q") } else { (t.rt_sy, "sy") };
    let rows: Vec<[String; 3]> = vec![
        [t.rt_title.into(), String::new(), String::new()],
        [desc, String::new(), String::new()],
        [String::new(), t.rt_value.into(), t.rt_unc.into()],
        [t.rt_a.into(), f("a"), f("sa")],
        [t.rt_b.into(), f("b"), f("sb")],
        ["cov(a, b)".into(), f("cov"), String::new()],
        ["r(a, b)".into(), f("rab"), String::new()],
        [t.rt_n.into(), f("n"), String::new()],
        ["ν = N − 2".into(), f("dof"), String::new()],
        ["χ²".into(), f("chi2"), String::new()],
        ["χ²/ν".into(), f("chi2r"), String::new()],
        [last.0.into(), f(last.1), String::new()],
        [t.rt_r.into(), f("r"), String::new()],
    ];
    debug_assert_eq!(rows.len(), BLOCK_ROWS);
    let mut out = Vec::new();
    for (i, row) in rows.into_iter().enumerate() {
        for (j, v) in row.into_iter().enumerate() {
            out.push((CellRef::new(spec.out.row + i, spec.out.col + j), v));
        }
    }
    out
}

/// What the dialog shows under the fields: a preview of the result or the
/// reason it can't be computed, and whether "Insert" may proceed.
pub fn check(sheet: &Sheet, spec: &RegSpec, lang: Lang) -> (String, bool) {
    let t = lang.t();
    // the results table must not cover the data
    let (r0, r1) = (spec.out.row, spec.out.row + BLOCK_ROWS - 1);
    let (c0, c1) = (spec.out.col, spec.out.col + BLOCK_COLS - 1);
    let mut data_cols = vec![spec.x_col, spec.y_col];
    for e in [spec.sig, spec.sx] {
        if let ErrSpec::Column(c) = e {
            data_cols.push(c);
        }
    }
    let rows_meet = r0 <= spec.row_to && spec.row_from <= r1;
    if rows_meet && data_cols.iter().any(|c| (c0..=c1).contains(c)) {
        return (t.r_on_data.into(), false);
    }
    let col = |c: usize| sheet.range_grid(CellRef::new(spec.row_from, c), CellRef::new(spec.row_to, c));
    let (xs, ys) = (col(spec.x_col), col(spec.y_col));
    let vals = |e: ErrSpec| match e {
        ErrSpec::Column(c) => col(c),
        _ => Vec::new(),
    };
    let (sy_vals, sx_vals) = (vals(spec.sig), vals(spec.sx));
    fn arg(e: ErrSpec, v: &[crate::formula::Value]) -> SigmaArg<'_> {
        match e {
            ErrSpec::None => SigmaArg::None,
            ErrSpec::Const(c) => SigmaArg::Const(c),
            ErrSpec::Column(_) => SigmaArg::Values(v),
        }
    }
    let data = match regress::collect(&xs, &ys, arg(spec.sig, &sy_vals), arg(spec.sx, &sx_vals)) {
        Ok(d) => d,
        Err(CollectError::BadSigma(i)) => return (t.r_bad_sigma.replace("{}", &(spec.row_from + i + 1).to_string()), false),
        Err(_) => return (t.g_bad_const.into(), false),
    };
    let min_n = if spec.sig == ErrSpec::None && spec.sx == ErrSpec::None { 3 } else { 2 };
    if data.x.len() < min_n {
        return (t.r_few.replace("{}", &min_n.to_string()), false);
    }
    let fit = match regress::fit(&data) {
        Ok(f) => f,
        Err(crate::formula::ErrKind::Num) => return (t.r_noconv.into(), false),
        Err(_) => return (t.r_vertical.into(), false),
    };
    let g = |v: f64| format_number_sig(v, 4);
    let mut msg = format!(
        "N = {}    a = {} ± {}    b = {} ± {}    χ²/ν = {}",
        fit.n,
        g(fit.a),
        g(fit.sa),
        g(fit.b),
        g(fit.sb),
        if fit.dof > 0 { g(fit.chi2 / fit.dof as f64) } else { "—".into() }
    );
    if let Some(q) = fit.q {
        msg += &format!("    Q = {}", g(q));
    }
    if !data.skipped.is_empty() {
        let rows: Vec<String> = data.skipped.iter().take(8).map(|i| (spec.row_from + i + 1).to_string()).collect();
        msg += &format!("\n{}", t.g_skipped.replace("{}", &rows.join(", ")));
    }
    let busy = (r0..=r1)
        .flat_map(|r| (c0..=c1).map(move |c| CellRef::new(r, c)))
        .filter(|k| !sheet.input(*k).is_empty())
        .count();
    if busy > 0 {
        msg += &format!("\n{}", t.r_overwrite.replace("{}", &busy.to_string()));
    }
    (msg, true)
}

/// Initial choices from the selection: 2 columns = x, y; 3 = x, y, σy;
/// 4 = x, σx, y, σy (as for graphs); otherwise the first two numeric columns. Results go one empty column to
/// the right of the used area, level with the column headers.
pub fn guess(sheet: &Sheet, a: CellRef, b: CellRef) -> RegSpec {
    let (_, ncols) = sheet.extent();
    let width = b.col - a.col + 1;
    let (x, y, sig, sx) = match width {
        2 => (a.col, a.col + 1, ErrSpec::None, ErrSpec::None),
        3 => (a.col, a.col + 1, ErrSpec::Column(a.col + 2), ErrSpec::None),
        4 => (a.col, a.col + 2, ErrSpec::Column(a.col + 3), ErrSpec::Column(a.col + 1)),
        _ => {
            let numeric: Vec<usize> = (0..ncols).filter(|&c| plot::numeric_rows(sheet, &[c]).is_some()).collect();
            let x = numeric.first().copied().unwrap_or(0);
            (x, numeric.get(1).copied().unwrap_or(x + 1), ErrSpec::None, ErrSpec::None)
        }
    };
    let (from, to) = plot::numeric_rows(sheet, &[x, y]).unwrap_or((1, 1));
    let out = CellRef::new(from.saturating_sub(1), ncols.max(y + 1) + 1);
    RegSpec { x_col: x, y_col: y, sig, sx, row_from: from, row_to: to, out }
}

/// Show the dialog; returns the edits to apply (the results table) and its
/// top-left cell, or None if cancelled.
pub fn dialog(st: &St, initial: &RegSpec) -> Option<(Vec<(CellRef, String)>, CellRef)> {
    let (lang, col_names) = {
        let s = st.borrow();
        let (_, ncols) = s.sheet.extent();
        let ncols = ncols.max(initial.x_col.max(initial.y_col) + 1).max(2);
        let names: Vec<String> = (0..ncols)
            .map(|c| match plot::header(&s.sheet, c, initial.row_from) {
                Some(h) => menu_label(&format!("{} — {}", col_name(c), h)),
                None => col_name(c),
            })
            .collect();
        (s.lang, names)
    };
    let t = lang.t();
    const W: i32 = 660;
    const H: i32 = 365;
    let mut win = Window::default().with_size(W, H).with_label(t.r_title);
    let label = |y: i32, text: &str| {
        let mut f = Frame::new(10, y, 230, 26, None);
        f.set_label(text);
        f.set_align(Align::Left | Align::Inside);
    };
    label(15, t.r_xcol);
    let mut xc = Choice::new(240, 15, 260, 26, None);
    label(50, t.r_ycol);
    let mut yc = Choice::new(240, 50, 260, 26, None);
    label(85, t.r_sigma);
    let mut sc = Choice::new(240, 85, 260, 26, None);
    let mut sv = Input::new(510, 85, 90, 26, None);
    label(120, t.r_sigma_x);
    let mut xsc = Choice::new(240, 120, 260, 26, None);
    let mut xsv = Input::new(510, 120, 90, 26, None);
    for c in &col_names {
        xc.add_choice(c);
        yc.add_choice(c);
    }
    for s in [&mut sc, &mut xsc] {
        s.add_choice(&menu_label(t.g_none));
        s.add_choice(&menu_label(t.g_const));
        for c in &col_names {
            s.add_choice(c);
        }
    }
    label(155, t.g_rows_from);
    let mut from = Input::new(240, 155, 60, 26, None);
    let mut lt = Frame::new(305, 155, 40, 26, None);
    lt.set_label(t.g_rows_to);
    let mut to = Input::new(350, 155, 60, 26, None);
    label(190, t.r_output);
    let mut outc = Input::new(240, 190, 80, 26, None);

    xc.set_value(initial.x_col as i32);
    yc.set_value(initial.y_col as i32);
    let (si, svv) = err_to_choice(initial.sig);
    sc.set_value(si);
    sv.set_value(&svv);
    let (xi, xvv) = err_to_choice(initial.sx);
    xsc.set_value(xi);
    xsv.set_value(&xvv);
    from.set_value(&(initial.row_from + 1).to_string());
    to.set_value(&(initial.row_to + 1).to_string());
    outc.set_value(&initial.out.name());

    let mut preview = Frame::new(10, 230, W - 20, 82, None);
    preview.set_frame(FrameType::FlatBox);
    preview.set_align(Align::Left | Align::Top | Align::Inside | Align::Wrap);
    let mut cancel = Button::new(W - 360, H - 42, 110, 30, None);
    cancel.set_label(t.cancel);
    let mut ok = Button::new(W - 240, H - 42, 230, 30, None);
    ok.set_label(t.r_ok);
    win.end();
    win.make_modal(true);

    let read = {
        let (xc, yc, sc, sv, from, to, outc) = (xc.clone(), yc.clone(), sc.clone(), sv.clone(), from.clone(), to.clone(), outc.clone());
        let (xsc, xsv) = (xsc.clone(), xsv.clone());
        move || -> Result<RegSpec, &'static str> {
            let f: usize = from.value().trim().parse().map_err(|_| t.g_bad_rows)?;
            let l: usize = to.value().trim().parse().map_err(|_| t.g_bad_rows)?;
            if f == 0 || l < f {
                return Err(t.g_bad_rows);
            }
            let sig = choice_to_err(sc.value(), &sv.value()).map_err(|_| t.g_bad_const)?;
            let sx = choice_to_err(xsc.value(), &xsv.value()).map_err(|_| t.g_bad_const)?;
            let out = CellRef::parse(outc.value().trim()).ok_or(t.r_bad_cell)?;
            if out.col + BLOCK_COLS > crate::COLS {
                return Err(t.r_bad_cell);
            }
            Ok(RegSpec { x_col: xc.value().max(0) as usize, y_col: yc.value().max(0) as usize, sig, sx, row_from: f - 1, row_to: l - 1, out })
        }
    };
    let read = Rc::new(read);
    let update = {
        let (read, st, preview, sc, sv) = (read.clone(), st.clone(), preview.clone(), sc.clone(), sv.clone());
        let (xsc, xsv) = (xsc.clone(), xsv.clone());
        move || {
            let mut preview = preview.clone();
            for (c, i) in [(&sc, &sv), (&xsc, &xsv)] {
                let mut i = i.clone();
                if c.value() == 1 { i.activate() } else { i.deactivate() }
            }
            let (msg, good) = match read() {
                Err(e) => (e.to_string(), false),
                Ok(spec) => check(&st.borrow().sheet, &spec, lang),
            };
            let warn = !good || msg.contains('\n');
            preview.set_label(&msg);
            preview.set_color(if !good { Color::from_hex(0xf8dcdc) } else if warn { Color::from_hex(0xfdf3d0) } else { Color::from_hex(0xe8f3e8) });
            preview.redraw();
        }
    };
    let update = Rc::new(update);
    update();
    for mut c in [xc.clone(), yc.clone(), sc.clone(), xsc.clone()] {
        let u = update.clone();
        c.set_callback(move |_| u());
    }
    for mut i in [sv.clone(), xsv.clone(), from.clone(), to.clone(), outc.clone()] {
        let u = update.clone();
        i.set_trigger(CallbackTrigger::Changed);
        i.set_callback(move |_| u());
    }

    let result = Rc::new(RefCell::new(None));
    {
        let mut w = win.clone();
        cancel.set_callback(move |_| w.hide());
    }
    {
        let (mut w, result, st) = (win.clone(), result.clone(), st.clone());
        ok.set_callback(move |_| {
            if let Ok(spec) = read() {
                let s = st.borrow();
                if check(&s.sheet, &spec, lang).1 {
                    *result.borrow_mut() = Some((results_block(&spec, lang), spec.out));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::Value;

    fn sheet_with_data() -> Sheet {
        let mut sh = Sheet::new();
        let mut items = vec![
            (CellRef::new(0, 0), "x".to_string()),
            (CellRef::new(0, 1), "y".into()),
            (CellRef::new(0, 2), "σy".into()),
        ];
        let x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let y = [2.9, 5.2, 6.8, 9.3, 10.9, 13.4];
        let s = [0.2, 0.3, 0.2, 0.4, 0.3, 0.5];
        for i in 0..6 {
            items.push((CellRef::new(i + 1, 0), x[i].to_string()));
            items.push((CellRef::new(i + 1, 1), y[i].to_string()));
            items.push((CellRef::new(i + 1, 2), s[i].to_string()));
        }
        sh.set_many(items);
        sh
    }

    #[test]
    fn guess_and_block() {
        let mut sh = sheet_with_data();
        let spec = guess(&sh, CellRef::new(0, 0), CellRef::new(6, 2));
        assert_eq!(spec.sig, ErrSpec::Column(2));
        assert_eq!((spec.row_from, spec.row_to), (1, 6));
        assert_eq!(spec.out, CellRef::parse("E1").unwrap());
        let (msg, ok) = check(&sh, &spec, Lang::PtBr);
        assert!(ok, "{}", msg);
        assert!(msg.contains("N = 6"));
        let block = results_block(&spec, Lang::PtBr);
        assert_eq!(block.len(), BLOCK_ROWS * BLOCK_COLS);
        sh.set_many(block);
        let v = |c: &str| sh.get(CellRef::parse(c).unwrap());
        assert_eq!(v("E1"), Value::Text("Regressão linear: y = a + b·x".into()));
        assert_eq!(sh.input(CellRef::parse("F5").unwrap()), "=LINFIT($A$2:$A$7; $B$2:$B$7; $C$2:$C$7; \"b\")");
        match v("F5") {
            Value::Number(b) => assert!((b - 2.033748579).abs() < 1e-8),
            other => panic!("{:?}", other),
        }
        match v("F12") {
            Value::Number(q) => assert!((q - 0.6117207293).abs() < 1e-8),
            other => panic!("{:?}", other),
        }
        // second time: the cells are now in use
        let (msg, ok) = check(&sh, &spec, Lang::En);
        assert!(ok && msg.contains("will be overwritten"));
    }

    #[test]
    fn unweighted_and_problems() {
        let sh = sheet_with_data();
        let mut spec = guess(&sh, CellRef::new(0, 0), CellRef::new(6, 1));
        assert_eq!(spec.sig, ErrSpec::None);
        let block = results_block(&spec, Lang::En);
        // without σ the last-but-one row is the estimated σ of y, not Q
        let row11: Vec<&String> = block.iter().filter(|(k, _)| k.row == spec.out.row + 11).map(|(_, v)| v).collect();
        assert_eq!(row11[0], "estimated σ of y");
        assert!(row11[1].ends_with("\"sy\")"));
        // a constant σ is written into the formula with a decimal point
        spec.sig = ErrSpec::Const(0.25);
        assert!(results_block(&spec, Lang::En).iter().any(|(_, v)| v == "=LINFIT($A$2:$A$7; $B$2:$B$7; 0.25; \"a\")"));
        // results on top of the data are refused
        spec.out = CellRef::parse("B3").unwrap();
        assert!(!check(&sh, &spec, Lang::En).1);
        // too few points
        spec.out = CellRef::parse("H1").unwrap();
        spec.sig = ErrSpec::None;
        spec.row_to = 2;
        let (msg, ok) = check(&sh, &spec, Lang::En);
        assert!(!ok && msg.contains("3 points"));
    }

    #[test]
    fn sigma_x_in_the_table() {
        let mut sh = sheet_with_data();
        let mut items = vec![(CellRef::new(0, 3), "σx".to_string())];
        for i in 0..6 {
            items.push((CellRef::new(i + 1, 3), "0.1".to_string()));
        }
        sh.set_many(items);
        let mut spec = guess(&sh, CellRef::new(0, 0), CellRef::new(6, 2));
        spec.sx = ErrSpec::Column(3);
        spec.out = CellRef::parse("F1").unwrap();
        let (msg, ok) = check(&sh, &spec, Lang::En);
        assert!(ok && msg.contains("N = 6") && msg.contains("Q = "), "{}", msg);
        let block = results_block(&spec, Lang::En);
        let cell = |c: &str| block.iter().find(|(k, _)| *k == CellRef::parse(c).unwrap()).map(|(_, v)| v.clone()).unwrap();
        assert_eq!(cell("G5"), "=LINFIT($A$2:$A$7; $B$2:$B$7; $C$2:$C$7; $D$2:$D$7; \"b\")");
        assert!(cell("F2").ends_with(" · σx: D2:D7"), "{}", cell("F2"));
        assert!(cell("G12").ends_with("\"q\")")); // weighted: Q, not the scatter
        sh.set_many(block);
        match sh.get(CellRef::parse("G5").unwrap()) {
            Value::Number(b) => assert!((b - 2.043162289166355).abs() < 1e-9),
            other => panic!("{:?}", other),
        }
        // σx only: σy is written as 0 (y exact), and 2 points are enough
        spec.sig = ErrSpec::None;
        spec.sx = ErrSpec::Const(0.1);
        assert!(results_block(&spec, Lang::En).iter().any(|(_, v)| v == "=LINFIT($A$2:$A$7; $B$2:$B$7; 0; 0.1; \"a\")"));
        spec.row_to = 2;
        assert!(check(&sh, &spec, Lang::En).1);
        // the σx column may not be covered by the results
        spec.row_to = 6;
        spec.sx = ErrSpec::Column(6);
        assert!(!check(&sh, &spec, Lang::En).1);
        // a point with neither σ
        spec.sx = ErrSpec::Column(3);
        spec.sig = ErrSpec::Const(0.0);
        spec.out = CellRef::parse("J1").unwrap();
        sh.set(CellRef::parse("D4").unwrap(), "0");
        let (msg, ok) = check(&sh, &spec, Lang::En);
        assert!(!ok && msg.contains("row 4"), "{}", msg);
        // 4 selected columns: x, σx, y, σy, as for graphs
        let g = guess(&sh, CellRef::new(0, 0), CellRef::new(6, 3));
        assert_eq!((g.x_col, g.sx, g.y_col, g.sig), (0, ErrSpec::Column(1), 2, ErrSpec::Column(3)));
    }
}
