//! Plot model: what to plot (a `PlotSpec`), extracting points from the sheet,
//! and axis/tick computation. No GUI code, so it is unit-tested and will be
//! reused by the regression module.

use crate::formula::{CellRef, Value};
use crate::sheet::Sheet;

pub const MAX_SERIES: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ErrSpec {
    None,
    /// The same uncertainty for every point (e.g. instrument resolution).
    Const(f64),
    /// One uncertainty per point, read from this column.
    Column(usize),
}

/// How a data set is drawn. Lines join the points in row order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Points,
    Lines,
    LinesPoints,
}

impl Style {
    pub const ALL: [Style; 3] = [Style::Points, Style::Lines, Style::LinesPoints];
    pub fn has_markers(self) -> bool {
        self != Style::Lines
    }
    pub fn has_lines(self) -> bool {
        self != Style::Points
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub name: String,
    pub x_col: usize,
    pub y_col: usize,
    pub ex: ErrSpec,
    pub ey: ErrSpec,
    pub style: Style,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlotSpec {
    pub series: Vec<Series>,
    /// First and last sheet row (0-based, inclusive) to read.
    pub row_from: usize,
    pub row_to: usize,
    pub title: String,
    pub x_label: String,
    pub y_label: String,
    pub x_log: bool,
    pub y_log: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub ex: f64,
    pub ey: f64,
}

/// Points of one series plus the rows that had data but couldn't be used.
#[derive(Debug, Default, PartialEq)]
pub struct Extracted {
    pub points: Vec<Point>,
    /// 0-based rows with something in them that isn't a valid number.
    pub skipped: Vec<usize>,
    /// 0-based rows left out because x or y is ≤ 0 on a log axis.
    pub nonpositive: Vec<usize>,
}

fn number(sheet: &Sheet, row: usize, col: usize) -> Result<Option<f64>, ()> {
    match sheet.get(CellRef::new(row, col)) {
        Value::Number(x) => Ok(Some(x)),
        Value::Empty => Ok(None),
        _ => Err(()), // text, error, boolean
    }
}

/// Read one series from the sheet. A row is
/// * used when x and y (and any error column) are numbers;
/// * silently ignored when x, y and errors are all empty (blank rows, or a
///   shorter data set than the others);
/// * reported in `skipped` otherwise (text, an error value, a missing x or y).
///
/// An empty cell in an error column counts as zero uncertainty, and a
/// negative uncertainty is taken as its absolute value.
pub fn extract(sheet: &Sheet, spec: &PlotSpec, s: &Series) -> Extracted {
    let mut out = Extracted::default();
    if spec.row_to < spec.row_from {
        return out;
    }
    let err_of = |e: ErrSpec, row: usize| -> Result<Option<f64>, ()> {
        match e {
            ErrSpec::None => Ok(Some(0.0)),
            ErrSpec::Const(v) => Ok(Some(v.abs())),
            ErrSpec::Column(c) => number(sheet, row, c).map(|v| v.map(f64::abs)),
        }
    };
    for row in spec.row_from..=spec.row_to {
        let x = number(sheet, row, s.x_col);
        let y = number(sheet, row, s.y_col);
        let ex = err_of(s.ex, row);
        let ey = err_of(s.ey, row);
        match (x, y, ex, ey) {
            (Ok(Some(x)), Ok(Some(y)), _, _) if (spec.x_log && x <= 0.0) || (spec.y_log && y <= 0.0) => {
                out.nonpositive.push(row)
            }
            (Ok(Some(x)), Ok(Some(y)), Ok(ex), Ok(ey)) => out.points.push(Point {
                x,
                y,
                ex: ex.unwrap_or(0.0),
                ey: ey.unwrap_or(0.0),
            }),
            (Ok(None), Ok(None), ex, ey) => {
                // blank row; but text in an error column alone still deserves a mention
                let col_has_text = |e: ErrSpec, r: Result<Option<f64>, ()>| matches!(e, ErrSpec::Column(_)) && r.is_err();
                if col_has_text(s.ex, ex) || col_has_text(s.ey, ey) {
                    out.skipped.push(row);
                }
            }
            _ => out.skipped.push(row),
        }
    }
    out
}

/// Rows (first, last) holding numbers in any of the given columns, searching
/// the whole used area of the sheet. Used to pre-fill the row range.
pub fn numeric_rows(sheet: &Sheet, cols: &[usize]) -> Option<(usize, usize)> {
    let (rows, _) = sheet.extent();
    let is_num = |r: usize| cols.iter().any(|&c| matches!(sheet.get(CellRef::new(r, c)), Value::Number(_)));
    let first = (0..rows).find(|&r| is_num(r))?;
    let last = (0..rows).rev().find(|&r| is_num(r))?;
    Some((first, last))
}

/// Text heading a column: the non-numeric cell just above the data, if any.
pub fn header(sheet: &Sheet, col: usize, data_first_row: usize) -> Option<String> {
    if data_first_row == 0 {
        return None;
    }
    match sheet.get(CellRef::new(data_first_row - 1, col)) {
        Value::Text(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
        _ => None,
    }
}

// ------------------------------------------------------------ axes

#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    pub min: f64,
    pub max: f64,
    /// Labelled ticks.
    pub ticks: Vec<f64>,
    /// Unlabelled small ticks (log axes: 2..9 × 10^k).
    pub minor: Vec<f64>,
    /// Linear axes: tick spacing. Log axes: spacing in decades.
    pub step: f64,
    pub log: bool,
}

impl Axis {
    /// Position of `v` along the axis, 0 at `min` and 1 at `max`. On a log
    /// axis, values ≤ 0 map far below 0 so they end up clipped.
    pub fn frac(&self, v: f64) -> f64 {
        if self.log {
            if v <= 0.0 {
                return -10.0;
            }
            (v.log10() - self.min.log10()) / (self.max.log10() - self.min.log10())
        } else {
            (v - self.min) / (self.max - self.min)
        }
    }

    pub fn label(&self, v: f64) -> String {
        if self.log {
            log_tick_label(v)
        } else {
            tick_label(v, self.step)
        }
    }
}

/// Logarithmic axis covering [lo, hi] (both > 0) with a small margin.
/// Labelled ticks at powers of ten (every n-th decade if there are many);
/// when the range is under about a decade and a half, 2× and 5× are
/// labelled too. Minor ticks at 2..9 × 10^k.
pub fn make_log_axis(lo: f64, hi: f64, target_ticks: usize) -> Axis {
    let (mut l0, mut l1) = if lo > 0.0 && hi > 0.0 && lo.is_finite() && hi.is_finite() {
        (lo.log10(), hi.log10())
    } else {
        (0.0, 1.0)
    };
    if l1 - l0 < 0.2 {
        let mid = (l0 + l1) / 2.0;
        l0 = mid - 0.1;
        l1 = mid + 0.1;
    }
    let pad = (l1 - l0) * 0.05;
    let (l0, l1) = (l0 - pad, l1 + pad);
    let (min, max) = (10f64.powf(l0), 10f64.powf(l1));
    let span = l1 - l0;
    let decade_step = ((span / target_ticks.max(1) as f64).ceil() as i64).max(1);
    let (k0, k1) = (l0.floor() as i64, l1.ceil() as i64);
    let inside = |v: f64| v >= min * (1.0 - 1e-12) && v <= max * (1.0 + 1e-12);
    let mut ticks = Vec::new();
    let mut minor = Vec::new();
    for k in k0..=k1 {
        let p: f64 = format!("1e{}", k).parse().unwrap(); // nearest double to 10^k
        if inside(p) {
            if k.rem_euclid(decade_step) == 0 {
                ticks.push(p);
            } else {
                minor.push(p); // unlabelled decade
            }
        }
        if decade_step == 1 {
            for m in 2..=9 {
                let v = m as f64 * p;
                if !inside(v) {
                    continue;
                }
                if span < 1.5 && (m == 2 || m == 5) {
                    ticks.push(v);
                } else {
                    minor.push(v);
                }
            }
        }
    }
    ticks.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // a narrow range might hold no "nice" value at all: label its ends
    if ticks.len() < 2 {
        for m in [1.5, 3.0, 4.0, 6.0, 7.0, 8.0, 9.0] {
            for k in k0..=k1 {
                let v = m * 10f64.powi(k as i32);
                if inside(v) && !ticks.contains(&v) {
                    ticks.push(v);
                }
            }
        }
        ticks.sort_by(|a, b| a.partial_cmp(b).unwrap());
        minor.retain(|v| !ticks.contains(v));
    }
    Axis { min, max, ticks, minor, step: decade_step as f64, log: true }
}

/// Label for a log-axis tick: plain decimals from 0.001 to 100000, else E notation.
pub fn log_tick_label(v: f64) -> String {
    if (1e-3..=1e5).contains(&v) {
        crate::formula::format_number(v)
    } else {
        let s = crate::formula::format_number_sig(v, 2);
        s.replace("E+", "E")
    }
}

/// Data range of all points including their error bars. On a log axis an
/// error bar reaching zero or below is not used for the lower limit (it is
/// drawn running off the bottom/left edge instead).
pub fn data_range(points: &[Point], x_log: bool, y_log: bool) -> Option<((f64, f64), (f64, f64))> {
    if points.is_empty() {
        return None;
    }
    let low = |v: f64, e: f64, log: bool| if log && v - e <= 0.0 { v } else { v - e };
    let mut xr = (f64::INFINITY, f64::NEG_INFINITY);
    let mut yr = xr;
    for p in points {
        xr = (xr.0.min(low(p.x, p.ex, x_log)), xr.1.max(p.x + p.ex));
        yr = (yr.0.min(low(p.y, p.ey, y_log)), yr.1.max(p.y + p.ey));
    }
    Some((xr, yr))
}

/// Round step of 1, 2 or 5 × 10^n giving roughly `target` intervals.
pub fn nice_step(span: f64, target: usize) -> f64 {
    let raw = span / target.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let f = raw / mag;
    let nice = if f < 1.5 {
        1.0
    } else if f < 3.0 {
        2.0
    } else if f < 7.0 {
        5.0
    } else {
        10.0
    };
    nice * mag
}

/// Axis spanning [lo, hi] plus a small margin, with round ticks inside it.
pub fn make_axis(lo: f64, hi: f64, target_ticks: usize) -> Axis {
    let (mut lo, mut hi) = (lo, hi);
    if !(lo.is_finite() && hi.is_finite()) {
        lo = 0.0;
        hi = 1.0;
    }
    if hi - lo <= f64::EPSILON * hi.abs().max(1.0) * 16.0 {
        // a single value (or all equal): open a window around it
        let d = if lo == 0.0 { 1.0 } else { lo.abs() * 0.1 };
        lo -= d;
        hi += d;
    }
    let pad = (hi - lo) * 0.05;
    let (min, max) = (lo - pad, hi + pad);
    let step = nice_step(max - min, target_ticks);
    let first = (min / step - 1e-9).ceil() as i64;
    let last = (max / step + 1e-9).floor() as i64;
    let ticks = (first..=last)
        .map(|i| {
            let t = i as f64 * step;
            // clean -0 and float noise such as 0.30000000000000004
            if t.abs() < step * 1e-9 { 0.0 } else { (t / step).round() * step }
        })
        .collect();
    Axis { min, max, ticks, minor: Vec::new(), step, log: false }
}

/// Tick label: just enough decimals for the step; scientific for extremes.
pub fn tick_label(v: f64, step: f64) -> String {
    let big = v.abs().max(step.abs());
    if v == 0.0 {
        return "0".into();
    }
    if big >= 1e6 || step < 1e-4 {
        let exp = v.abs().log10().floor() as i32;
        let digits = ((exp as f64) - step.log10().floor()).max(0.0) as usize;
        let s = format!("{:.*e}", digits.min(10), v);
        let (m, e) = s.split_once('e').unwrap();
        return format!("{}E{}", m, e);
    }
    let decimals = (-step.log10().floor()).max(0.0) as usize;
    format!("{:.*}", decimals, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(rows: &[&[&str]]) -> Sheet {
        let mut sh = Sheet::new();
        let mut items = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                items.push((CellRef::new(r, c), v.to_string()));
            }
        }
        sh.set_many(items);
        sh
    }

    fn spec(from: usize, to: usize, s: Series) -> PlotSpec {
        PlotSpec {
            series: vec![s],
            row_from: from,
            row_to: to,
            title: String::new(),
            x_label: String::new(),
            y_label: String::new(),
            x_log: false,
            y_log: false,
        }
    }

    #[test]
    fn extraction() {
        let sh = sheet(&[
            &["t (s)", "x (cm)", "σx"],
            &["0", "0", "0.1"],
            &["0.5", "1.2", "-0.2"],
            &["1", "oops", "0.1"],
            &["", "", ""],
            &["1.5", "=2*5", ""],
            &["2", "=1/0", "0.1"],
        ]);
        let s = Series { name: "a".into(), x_col: 0, y_col: 1, ex: ErrSpec::Const(-0.05), ey: ErrSpec::Column(2), style: Style::Points };
        let e = extract(&sh, &spec(1, 6, s.clone()), &s);
        assert_eq!(e.points.len(), 3);
        assert_eq!(e.points[1], Point { x: 0.5, y: 1.2, ex: 0.05, ey: 0.2 });
        assert_eq!(e.points[2], Point { x: 1.5, y: 10.0, ex: 0.05, ey: 0.0 });
        assert_eq!(e.skipped, vec![3, 6]);
        assert_eq!(numeric_rows(&sh, &[0, 1]), Some((1, 6)));
        assert_eq!(header(&sh, 1, 1).as_deref(), Some("x (cm)"));
        assert_eq!(header(&sh, 1, 0), None);
    }

    #[test]
    fn live_values_follow_the_sheet() {
        let mut sh = sheet(&[&["1", "2"], &["2", "=A2*10"]]);
        let s = Series { name: String::new(), x_col: 0, y_col: 1, ex: ErrSpec::None, ey: ErrSpec::None, style: Style::Lines };
        let sp = spec(0, 1, s.clone());
        assert_eq!(extract(&sh, &sp, &s).points[1].y, 20.0);
        sh.set(CellRef::new(1, 0), "3");
        assert_eq!(extract(&sh, &sp, &s).points[1].y, 30.0);
    }

    #[test]
    fn axes() {
        let a = make_axis(0.0, 19.6, 6);
        assert_eq!(a.step, 5.0);
        assert!((a.min + 0.98).abs() < 1e-9 && (a.max - 20.58).abs() < 1e-9);
        assert_eq!(a.ticks, vec![0.0, 5.0, 10.0, 15.0, 20.0]);
        let a = make_axis(0.61, 1.23, 6);
        assert_eq!(a.step, 0.1);
        assert!(a.ticks.iter().all(|t| (t * 10.0 - (t * 10.0).round()).abs() < 1e-9));
        assert_eq!(tick_label(a.ticks[0], a.step), "0.6");
        let a = make_axis(5.0, 5.0, 6); // single value
        assert!(a.min < 5.0 && a.max > 5.0);
        assert_eq!(tick_label(2.5e-6, 5e-7), "2.5E-6");
        assert_eq!(tick_label(3e-6, 1e-6), "3E-6");
        assert_eq!(tick_label(-0.25, 0.05), "-0.25");
        assert_eq!(tick_label(1500.0, 500.0), "1500");
        assert_eq!(nice_step(100.0, 5), 20.0);
    }

    #[test]
    fn log_axes() {
        // several decades: labels at powers of ten, minor ticks between
        let a = make_log_axis(0.5, 2000.0, 6);
        assert_eq!(a.ticks, vec![1.0, 10.0, 100.0, 1000.0]);
        assert!(a.minor.contains(&2.0) && a.minor.contains(&900.0));
        assert!((a.frac(a.min)).abs() < 1e-12 && (a.frac(a.max) - 1.0).abs() < 1e-12);
        assert!((a.frac(10.0) - a.frac(1.0) - (a.frac(100.0) - a.frac(10.0))).abs() < 1e-12);
        assert!(a.frac(0.0) < 0.0 && a.frac(-1.0) < 0.0);
        // many decades: every n-th decade labelled
        let a = make_log_axis(1e-9, 1e9, 6);
        assert!(a.step >= 3.0 && a.ticks.len() <= 7);
        assert!(a.ticks.contains(&1e-8) && a.minor.contains(&1e-7)); // skipped decades still get a tick
        assert_eq!(log_tick_label(1e-9), "1E-9");
        assert_eq!(log_tick_label(1e6), "1E6");
        assert_eq!(log_tick_label(0.001), "0.001");
        assert_eq!(log_tick_label(20000.0), "20000");
        // under a decade: 2 and 5 labelled as well
        let a = make_log_axis(1.5, 12.0, 6);
        assert_eq!(a.ticks, vec![2.0, 5.0, 10.0]);
        // narrower than any nice value
        let a = make_log_axis(3.1, 3.9, 6);
        assert!(a.ticks.len() >= 2);
    }

    #[test]
    fn log_extraction() {
        let sh = sheet(&[&["0", "1"], &["1", "-2"], &["2", "4"], &["3", "8"], &["x", "1"]]);
        let s = Series { name: String::new(), x_col: 0, y_col: 1, ex: ErrSpec::None, ey: ErrSpec::Const(5.0), style: Style::LinesPoints };
        let mut sp = spec(0, 4, s.clone());
        sp.x_log = true;
        sp.y_log = true;
        let e = extract(&sh, &sp, &s);
        assert_eq!(e.points.len(), 2);
        assert_eq!(e.nonpositive, vec![0, 1]);
        assert_eq!(e.skipped, vec![4]);
        // 4 ± 5 crosses zero, so that bar is ignored for the lower limit;
        // 8 ± 5 reaches down to 3, which sets it
        let ((_, _), (ylo, yhi)) = data_range(&e.points, true, true).unwrap();
        assert_eq!((ylo, yhi), (3.0, 13.0));
    }
}
