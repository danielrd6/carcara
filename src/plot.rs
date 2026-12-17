//! Plot model: what to plot (a `PlotSpec`), extracting points from the sheet,
//! axis/tick computation and the fits drawn on graphs. No GUI code, so it is
//! unit-tested.

use crate::formula::{CellRef, Value};
use crate::nlfit::{self, Model, ModelError, NlError};
use crate::regress;
use crate::sheet::Sheet;
use std::{cell::RefCell, rc::Rc};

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

/// What to fit to a data set.
#[derive(Debug, Clone, PartialEq)]
pub enum FitModel {
    /// Straight line y = a + b·x (as LINFIT: NR §15.2, or York with σx).
    Linear,
    /// A function of x written by the user, e.g. "A*exp(-x/tau) + c", with
    /// initial values for its parameters, by name. Names not listed start at 1.
    Function { expr: String, init: Vec<(String, f64)> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub name: String,
    pub x_col: usize,
    pub y_col: usize,
    pub ex: ErrSpec,
    pub ey: ErrSpec,
    pub style: Style,
    /// Fit drawn over this data set, set in the "Ajuste" dialog.
    pub fit: Option<FitModel>,
    /// First and last sheet row (0-based, inclusive) to read.
    pub row_from: usize,
    pub row_to: usize,
    /// Colour and marker shape (0..MAX_SERIES). Kept with the data set, so
    /// removing or reordering others doesn't change how it looks.
    pub mark: usize,
}

/// Whole-graph properties plus the data sets.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlotSpec {
    pub series: Vec<Series>,
    pub title: String,
    pub x_label: String,
    pub y_label: String,
    pub x_log: bool,
    pub y_log: bool,
    /// Fixed axis limits; None = automatic (data range + margin).
    pub x_min: Option<f64>,
    pub x_max: Option<f64>,
    pub y_min: Option<f64>,
    pub y_max: Option<f64>,
}

impl PlotSpec {
    /// Colour/marker for a new data set: the first one no data set uses.
    pub fn free_mark(&self) -> usize {
        (0..MAX_SERIES).find(|m| self.series.iter().all(|s| s.mark != *m)).unwrap_or(self.series.len() % MAX_SERIES)
    }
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
    if s.row_to < s.row_from {
        return out;
    }
    let err_of = |e: ErrSpec, row: usize| -> Result<Option<f64>, ()> {
        match e {
            ErrSpec::None => Ok(Some(0.0)),
            ErrSpec::Const(v) => Ok(Some(v.abs())),
            ErrSpec::Column(c) => number(sheet, row, c).map(|v| v.map(f64::abs)),
        }
    };
    for row in s.row_from..=s.row_to {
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

// ------------------------------------------------------------ fits

/// Why a data set couldn't be fitted.
#[derive(Debug, Clone, PartialEq)]
pub enum FitProblem {
    /// Fewer points than needed: (minimum with σ, minimum without).
    TooFew(usize, usize),
    /// All x equal (straight line only: it would be vertical).
    SameX,
    /// A point with no uncertainty: σy ≤ 0 without σx, σy = σx = 0 with it.
    BadSigma,
    /// The function can't be read, or has no/too many parameters.
    Model(ModelError),
    /// The function can't be calculated at this x with the initial values.
    Eval(f64),
    /// With σx but σy = 0 at this x, the function is flat there (with the
    /// initial values, or the straight line is horizontal), so the point
    /// would have no uncertainty.
    Flat(f64),
    /// The parameters can't be determined separately.
    Singular,
    /// The iterations didn't settle on a minimum.
    NoConvergence,
}

#[derive(Debug, Clone, PartialEq)]
enum Curve {
    Line { a: f64, b: f64 },
    Function(Rc<Model>),
}

/// A fit of either kind: parameter names, values and uncertainties, and
/// the goodness of fit.
#[derive(Debug, Clone, PartialEq)]
pub struct FitResult {
    pub names: Vec<String>,
    pub values: Vec<f64>,
    pub sigmas: Vec<f64>,
    pub chi2: f64,
    pub dof: usize,
    /// Only with σ (y or x).
    pub q: Option<f64>,
    /// Fitted with σy and/or σx.
    pub weighted: bool,
    /// Fitted with σx (effective variance).
    pub with_x: bool,
    curve: Curve,
}

impl FitResult {
    /// The fitted function at x, or None where it can't be calculated.
    pub fn eval(&self, x: f64) -> Option<f64> {
        match &self.curve {
            Curve::Line { a, b } => Some(a + b * x),
            Curve::Function(m) => m.eval(x, &self.values),
        }
    }
    pub fn is_line(&self) -> bool {
        matches!(self.curve, Curve::Line { .. })
    }
}

impl FitModel {
    /// "y = a + b·x" or "y = <the function>", for the graph's box.
    pub fn equation(&self) -> String {
        match self {
            FitModel::Linear => "y = a + b·x".to_string(),
            FitModel::Function { expr, .. } => format!("y = {}", expr.trim()),
        }
    }
}

/// Initial values for `params`, taken by name from `init` (1 if not given).
pub fn initial_values(params: &[String], init: &[(String, f64)]) -> Vec<f64> {
    params.iter().map(|p| init.iter().find(|(n, _)| n == p).map_or(1.0, |(_, v)| *v)).collect()
}

/// Which uncertainties a fit uses: σy, σx (each given or not).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Weights {
    y: bool,
    x: bool,
}

impl Weights {
    fn any(self) -> bool {
        self.x || self.y
    }
}

/// Fit a data set's plotted points: weighted by σy and/or σx when the data
/// set has them (constant or column), otherwise unweighted with the
/// uncertainties from the scatter. With σx each point's σ is the effective
/// σ² = σy² + (f′(x)·σx)² (York's method for the straight line). Function
/// fits are remembered, so redrawing a graph doesn't repeat the iterations.
pub fn fit_series(points: &[Point], ex: ErrSpec, ey: ErrSpec, model: &FitModel) -> Result<FitResult, FitProblem> {
    let wts = Weights { y: ey != ErrSpec::None, x: ex != ErrSpec::None };
    let m = match model {
        FitModel::Linear => 2,
        FitModel::Function { expr, .. } => Model::parse(expr).map_err(FitProblem::Model)?.params.len(),
    };
    if points.len() < if wts.any() { m } else { m + 1 } {
        return Err(FitProblem::TooFew(m, m + 1));
    }
    // every point needs some uncertainty > 0: σy without σx; σy or σx with it
    let ok = |v: f64| v > 0.0 && v.is_finite();
    let fine = |p: &Point| {
        let valid = p.ey >= 0.0 && p.ey.is_finite() && p.ex >= 0.0 && p.ex.is_finite();
        valid && if wts.x { (wts.y && ok(p.ey)) || ok(p.ex) } else { !wts.y || ok(p.ey) }
    };
    if wts.any() && !points.iter().all(fine) {
        return Err(FitProblem::BadSigma);
    }
    match model {
        FitModel::Linear => fit_line(points, wts),
        FitModel::Function { expr, init } => cached_fit(points, wts, expr, init),
    }
}

fn fit_line(points: &[Point], wts: Weights) -> Result<FitResult, FitProblem> {
    let d = regress::Data {
        x: points.iter().map(|p| p.x).collect(),
        y: points.iter().map(|p| p.y).collect(),
        sig: wts.y.then(|| points.iter().map(|p| p.ey).collect()),
        sx: wts.x.then(|| points.iter().map(|p| p.ex).collect()),
        ..Default::default()
    };
    let f = regress::fit(&d).map_err(|e| match e {
        // with σx and σy = 0 somewhere, a horizontal line has no σ there
        crate::formula::ErrKind::Num => match points.iter().find(|p| !(wts.y && p.ey > 0.0)) {
            Some(p) => FitProblem::Flat(p.x),
            None => FitProblem::NoConvergence,
        },
        _ => FitProblem::SameX,
    })?;
    Ok(FitResult {
        names: vec!["a".into(), "b".into()],
        values: vec![f.a, f.b],
        sigmas: vec![f.sa, f.sb],
        chi2: f.chi2,
        dof: f.dof,
        q: f.q,
        weighted: wts.any(),
        with_x: wts.x,
        curve: Curve::Line { a: f.a, b: f.b },
    })
}

type CacheKey = (String, Vec<(String, u64)>, Vec<[u64; 4]>, Weights);
type CacheEntry = (CacheKey, Result<FitResult, FitProblem>);

thread_local! {
    static FIT_CACHE: RefCell<Vec<CacheEntry>> = const { RefCell::new(Vec::new()) };
}

fn cached_fit(points: &[Point], wts: Weights, expr: &str, init: &[(String, f64)]) -> Result<FitResult, FitProblem> {
    let bits = |use_it: bool, v: f64| if use_it { v.to_bits() } else { 0 };
    let key: CacheKey = (
        expr.to_string(),
        init.iter().map(|(n, v)| (n.clone(), v.to_bits())).collect(),
        points.iter().map(|p| [p.x.to_bits(), p.y.to_bits(), bits(wts.y, p.ey), bits(wts.x, p.ex)]).collect(),
        wts,
    );
    if let Some(r) = FIT_CACHE.with(|c| c.borrow().iter().find(|(k, _)| *k == key).map(|(_, r)| r.clone())) {
        return r;
    }
    let r = fit_function(points, wts, expr, init);
    FIT_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= 32 {
            drop(c.remove(0));
        }
        c.push((key, r.clone()));
    });
    r
}

fn fit_function(points: &[Point], wts: Weights, expr: &str, init: &[(String, f64)]) -> Result<FitResult, FitProblem> {
    let model = Model::parse(expr).map_err(FitProblem::Model)?;
    let x: Vec<f64> = points.iter().map(|p| p.x).collect();
    let y: Vec<f64> = points.iter().map(|p| p.y).collect();
    let sy: Option<Vec<f64>> = wts.y.then(|| points.iter().map(|p| p.ey).collect());
    let sx: Option<Vec<f64>> = wts.x.then(|| points.iter().map(|p| p.ex).collect());
    let p0 = initial_values(&model.params, init);
    let f = nlfit::fit(&model, &x, &y, sy.as_deref(), sx.as_deref(), &p0).map_err(|e| match e {
        NlError::TooFew => FitProblem::TooFew(model.params.len(), model.params.len() + 1),
        NlError::BadSigma => FitProblem::BadSigma,
        NlError::Eval(x) => FitProblem::Eval(x),
        NlError::Flat(x) => FitProblem::Flat(x),
        NlError::Singular => FitProblem::Singular,
        NlError::NoConvergence => FitProblem::NoConvergence,
    })?;
    Ok(FitResult {
        names: model.params.clone(),
        values: f.p,
        sigmas: f.sp,
        chi2: f.chi2,
        dof: f.dof,
        q: f.q,
        weighted: wts.any(),
        with_x: wts.x,
        curve: Curve::Function(Rc::new(model)),
    })
}

/// The fitted curve over [x_lo, x_hi] as polylines in data coordinates. A
/// straight line on linear axes is just its two end points; anything else
/// is sampled (log-spaced along a log x axis) and broken wherever the
/// function can't be calculated or y ≤ 0 on a log y axis.
pub fn fit_curve(f: &FitResult, x_lo: f64, x_hi: f64, x_log: bool, y_log: bool) -> Vec<Vec<(f64, f64)>> {
    if f.is_line() && !x_log && !y_log {
        let p = |x: f64| (x, f.eval(x).unwrap());
        return vec![vec![p(x_lo), p(x_hi)]];
    }
    let n = if f.is_line() { 200 } else { 400 };
    let mut out = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let x = if x_log && x_lo > 0.0 { x_lo * (x_hi / x_lo).powf(t) } else { x_lo + (x_hi - x_lo) * t };
        match f.eval(x) {
            Some(y) if !(y_log && y <= 0.0) => cur.push((x, y)),
            _ => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
            }
        }
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

/// "value ± σ" with σ rounded to two significant figures and the value to
/// the same decimal place, as usual in lab reports. Very large or small
/// numbers share a power of ten: "(6.674 ± 0.015)E-11".
pub fn value_pm(v: f64, s: f64) -> String {
    use crate::formula::format_number;
    if !(s > 0.0 && s.is_finite() && v.is_finite()) {
        return format!("{} ± {}", format_number(v), format_number(s));
    }
    // decimal position (power of ten) of σ's second significant figure
    let mut e = s.log10().floor() as i32 - 1;
    if (s / 10f64.powi(e)).round() >= 100.0 {
        e += 1; // 9.96 rounds up to 10
    }
    let round_to = |x: f64, p: i32| (x / 10f64.powi(p)).round() * 10f64.powi(p) + 0.0; // + 0.0 turns -0 into 0
    let k = v.abs().max(s).log10().floor() as i32;
    if !(-3..6).contains(&k) {
        let dec = (k - e).max(0) as usize;
        let sc = 10f64.powi(k);
        let (m, ms) = (round_to(v, e) / sc + 0.0, round_to(s, e) / sc);
        format!("({:.*} ± {:.*})E{}", dec, m, dec, ms, k)
    } else {
        let dec = (-e).max(0) as usize;
        format!("{:.*} ± {:.*}", dec, round_to(v, e), dec, round_to(s, e))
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
    log_axis_between(10f64.powf(l0 - pad), 10f64.powf(l1 + pad), target_ticks)
}

/// Logarithmic axis from exactly `min` to `max` (both > 0), ticks as in
/// `make_log_axis`.
pub fn log_axis_between(min: f64, max: f64, target_ticks: usize) -> Axis {
    let (l0, l1) = (min.log10(), max.log10());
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
    axis_between(lo - pad, hi + pad, target_ticks)
}

/// Linear axis from exactly `min` to `max`, with round ticks inside.
pub fn axis_between(min: f64, max: f64, target_ticks: usize) -> Axis {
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

/// Axis for the data range [lo, hi], with the user's fixed limits where
/// given. A fixed limit replaces that end of the automatic axis (margin
/// included); limits that don't make sense (min ≥ max, ≤ 0 on a log axis)
/// fall back to automatic.
pub fn axis_for(lo: f64, hi: f64, fix_min: Option<f64>, fix_max: Option<f64>, log: bool, target_ticks: usize) -> Axis {
    let auto = if log { make_log_axis(lo, hi, target_ticks) } else { make_axis(lo, hi, target_ticks) };
    if fix_min.is_none() && fix_max.is_none() {
        return auto;
    }
    let (min, max) = (fix_min.unwrap_or(auto.min), fix_max.unwrap_or(auto.max));
    if !(min < max && min.is_finite() && max.is_finite()) || (log && min <= 0.0) {
        return auto;
    }
    if log { log_axis_between(min, max, target_ticks) } else { axis_between(min, max, target_ticks) }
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

    fn ser(x_col: usize, y_col: usize, ex: ErrSpec, ey: ErrSpec, style: Style, row_from: usize, row_to: usize) -> Series {
        Series { name: String::new(), x_col, y_col, ex, ey, style, fit: None, row_from, row_to, mark: 0 }
    }

    fn spec(s: Series) -> PlotSpec {
        PlotSpec { series: vec![s], ..Default::default() }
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
        let s = ser(0, 1, ErrSpec::Const(-0.05), ErrSpec::Column(2), Style::Points, 1, 6);
        let e = extract(&sh, &spec(s.clone()), &s);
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
        let s = ser(0, 1, ErrSpec::None, ErrSpec::None, Style::Lines, 0, 1);
        let sp = spec(s.clone());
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
    fn fixed_limits() {
        let auto = make_axis(0.0, 19.6, 6);
        assert_eq!(axis_for(0.0, 19.6, None, None, false, 6), auto);
        // both fixed: exactly those limits, no margin
        let a = axis_for(0.0, 19.6, Some(0.0), Some(25.0), false, 6);
        assert_eq!((a.min, a.max), (0.0, 25.0));
        assert_eq!(a.ticks, vec![0.0, 5.0, 10.0, 15.0, 20.0, 25.0]);
        // one fixed: the other end stays automatic
        let a = axis_for(0.0, 19.6, Some(0.0), None, false, 6);
        assert_eq!((a.min, a.max), (0.0, auto.max));
        // nonsense falls back to automatic
        assert_eq!(axis_for(0.0, 19.6, Some(30.0), Some(10.0), false, 6), auto);
        assert_eq!(axis_for(1.0, 100.0, Some(0.0), None, true, 6), make_log_axis(1.0, 100.0, 6));
        let a = axis_for(1.0, 100.0, Some(1.0), Some(1000.0), true, 6);
        assert_eq!(a.ticks, vec![1.0, 10.0, 100.0, 1000.0]);
        // free marks fill gaps left by removed data sets
        let mut sp = spec(ser(0, 1, ErrSpec::None, ErrSpec::None, Style::Points, 0, 1));
        assert_eq!(sp.free_mark(), 1);
        sp.series[0].mark = 2;
        assert_eq!(sp.free_mark(), 0);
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

    fn pts(xy: &[(f64, f64)], ey: f64) -> Vec<Point> {
        xy.iter().map(|&(x, y)| Point { x, y, ex: 0.0, ey }).collect()
    }

    #[test]
    fn fits() {
        let p = pts(&[(0.0, 1.0), (1.0, 3.1), (2.0, 4.9), (3.0, 7.0)], 0.1);
        // weighted with a constant σ gives the same a, b as unweighted, but
        // σa, σb come from σ instead of the scatter
        let lin = FitModel::Linear;
        let w = fit_series(&p, ErrSpec::None, ErrSpec::Const(0.1), &lin).unwrap();
        let u = fit_series(&p, ErrSpec::None, ErrSpec::None, &lin).unwrap();
        assert!(w.weighted && !u.weighted);
        assert_eq!(w.names, vec!["a", "b"]);
        let (wa, wb, ua, ub) = (w.values[0], w.values[1], u.values[0], u.values[1]);
        assert!((wa - ua).abs() < 1e-12 && (wb - ub).abs() < 1e-12);
        assert!((wb - 1.98).abs() < 1e-12 && (wa - 1.03).abs() < 1e-12);
        assert!((w.sigmas[1] - 0.1 / 5f64.sqrt()).abs() < 1e-12); // σ/sqrt(Σ(x-x̄)²)
        assert!(w.sigmas[0] != u.sigmas[0]);
        assert_eq!(fit_series(&p[..2], ErrSpec::None, ErrSpec::None, &lin).unwrap_err(), FitProblem::TooFew(2, 3));
        assert!(fit_series(&p[..2], ErrSpec::None, ErrSpec::Column(2), &lin).is_ok());
        let mut bad = p.clone();
        bad[2].ey = 0.0; // empty σ cell
        assert_eq!(fit_series(&bad, ErrSpec::None, ErrSpec::Column(2), &lin).unwrap_err(), FitProblem::BadSigma);
        assert!(fit_series(&bad, ErrSpec::None, ErrSpec::None, &lin).is_ok());
        let same = pts(&[(1.0, 1.0), (1.0, 2.0), (1.0, 3.0)], 0.0);
        assert_eq!(fit_series(&same, ErrSpec::None, ErrSpec::None, &lin).unwrap_err(), FitProblem::SameX);

        // a function fit of a straight line gives the same as the linear fit
        let func = |e: &str| FitModel::Function { expr: e.into(), init: vec![] };
        for ey in [ErrSpec::Const(0.1), ErrSpec::None] {
            let l = fit_series(&p, ErrSpec::None, ey, &lin).unwrap();
            let f = fit_series(&p, ErrSpec::None, ey, &func("a + b*x")).unwrap();
            for j in 0..2 {
                assert!((f.values[j] - l.values[j]).abs() < 1e-8 && (f.sigmas[j] - l.sigmas[j]).abs() < 1e-8);
            }
            assert_eq!((f.dof, f.q.is_some()), (l.dof, l.q.is_some()));
        }
        // a constant: the (weighted) mean
        let c = fit_series(&p, ErrSpec::None, ErrSpec::None, &func("c")).unwrap();
        assert!((c.values[0] - 4.0).abs() < 1e-9 && c.dof == 3);
        // problems are reported, with the minimum number of points for this function
        assert_eq!(fit_series(&p[..3], ErrSpec::None, ErrSpec::None, &func("a+b*x+c*x^2")).unwrap_err(), FitProblem::TooFew(3, 4));
        assert!(matches!(fit_series(&p, ErrSpec::None, ErrSpec::None, &func("a*")).unwrap_err(), FitProblem::Model(_)));
        assert_eq!(fit_series(&p, ErrSpec::None, ErrSpec::None, &func("ln(x - c)")).unwrap_err(), FitProblem::Eval(0.0));
        // initial values by name; a parameter not listed starts at 1
        assert_eq!(initial_values(&["A".into(), "k".into()], &[("k".into(), 0.5), ("z".into(), 9.0)]), vec![1.0, 0.5]);
        // remembered: the same fit twice gives the same result
        let e = FitModel::Function { expr: "A*exp(k*x)".into(), init: vec![("A".into(), 1.0), ("k".into(), 0.5)] };
        assert_eq!(fit_series(&p, ErrSpec::None, ErrSpec::None, &e), fit_series(&p, ErrSpec::None, ErrSpec::None, &e));
    }

    #[test]
    fn fits_with_sigma_x() {
        let mut p = pts(&[(0.0, 1.0), (1.0, 3.1), (2.0, 4.9), (3.0, 7.0), (4.0, 8.8)], 0.1);
        for (i, q) in p.iter_mut().enumerate() {
            q.ex = 0.05 * (i + 1) as f64;
        }
        let lin = FitModel::Linear;
        let col = ErrSpec::Column(9); // which column doesn't matter here: the points hold the σ
        let l = fit_series(&p, col, col, &lin).unwrap();
        let y_only = fit_series(&p, ErrSpec::None, col, &lin).unwrap();
        assert!(l.weighted && l.with_x && !y_only.with_x && l.q.is_some());
        // the x errors add to each point's σ: larger σa, σb, smaller χ²
        assert!(l.sigmas[1] > y_only.sigmas[1] && l.chi2 < y_only.chi2);
        // line and function fits agree with σx too (York = effective variance)
        let f = fit_series(&p, col, col, &FitModel::Function { expr: "a + b*x".into(), init: vec![] }).unwrap();
        assert!(f.with_x);
        for j in 0..2 {
            assert!((f.values[j] - l.values[j]).abs() < 1e-7 && (f.sigmas[j] - l.sigmas[j]).abs() < 1e-6 * l.sigmas[j], "{:?} {:?}", f, l);
        }
        // σx alone is enough (y exact); two points then suffice for a line
        assert!(fit_series(&p, col, ErrSpec::None, &lin).unwrap().with_x);
        assert!(fit_series(&p[..2], col, ErrSpec::None, &lin).is_ok());
        // with both, a point may lack one of them but not both
        let mut q = p.clone();
        q[1].ey = 0.0; // empty σy cell, σx > 0: fine
        assert!(fit_series(&q, col, col, &lin).is_ok());
        q[1].ex = 0.0; // neither
        assert_eq!(fit_series(&q, col, col, &lin).unwrap_err(), FitProblem::BadSigma);
        assert_eq!(fit_series(&q, col, ErrSpec::None, &lin).unwrap_err(), FitProblem::BadSigma);
        // y exact and flat data: a horizontal line gives the points no σ
        let flat = pts(&[(0.0, 2.0), (1.0, 2.0), (2.0, 2.0)], 0.0).into_iter().map(|q| Point { ex: 0.1, ..q }).collect::<Vec<_>>();
        assert_eq!(fit_series(&flat, col, ErrSpec::None, &lin).unwrap_err(), FitProblem::Flat(0.0));
        assert_eq!(fit_series(&flat, col, ErrSpec::None, &FitModel::Function { expr: "c".into(), init: vec![] }).unwrap_err(), FitProblem::Flat(0.0));
        // remembered separately from the fit without σx
        let e = FitModel::Function { expr: "A*exp(k*x)".into(), init: vec![("k".into(), 0.5)] };
        assert_ne!(fit_series(&p, col, col, &e), fit_series(&p, ErrSpec::None, col, &e));
    }

    #[test]
    fn fit_curves() {
        let f = fit_series(&pts(&[(1.0, -1.0), (2.0, 1.0), (3.0, 3.0)], 0.0), ErrSpec::None, ErrSpec::None, &FitModel::Linear).unwrap(); // y = 2x - 3
        assert_eq!(fit_curve(&f, 1.0, 3.0, false, false), vec![vec![(1.0, -1.0), (3.0, 3.0)]]);
        // log y: the part with y ≤ 0 (x ≤ 1.5) is left out
        let c = fit_curve(&f, 1.0, 3.0, false, true);
        assert_eq!(c.len(), 1);
        assert!(c[0].iter().all(|p| p.1 > 0.0) && c[0][0].0 > 1.499 && c[0][0].0 < 1.52);
        assert_eq!(c[0].last().unwrap().0, 3.0);
        // log x: samples evenly spaced in log x, ends exact
        let c = fit_curve(&f, 1.0, 100.0, true, false);
        assert_eq!(c[0].len(), 201);
        assert!((c[0][100].0 - 10.0).abs() < 1e-9 && (c[0][200].0 - 100.0).abs() < 1e-9);
        // a function is sampled, and broken where it can't be calculated
        let p = pts(&[(-4.0, 2.0), (-1.0, 1.0), (0.0, 0.0), (1.0, 1.0), (4.0, 2.0)], 0.0);
        let g = fit_series(&p, ErrSpec::None, ErrSpec::None, &FitModel::Function { expr: "c*sqrt(x)".into(), init: vec![] });
        assert!(matches!(g, Err(FitProblem::Eval(_)))); // not at x = -4
        let p = pts(&[(1.0, 1.0), (4.0, 2.0), (9.0, 3.1)], 0.0);
        let g = fit_series(&p, ErrSpec::None, ErrSpec::None, &FitModel::Function { expr: "c*sqrt(x)".into(), init: vec![] }).unwrap();
        let c = fit_curve(&g, -1.0, 9.0, false, false);
        assert_eq!(c.len(), 1);
        assert!(c[0][0].0 >= 0.0 && c[0].len() > 300);
    }

    #[test]
    fn plus_minus() {
        assert_eq!(value_pm(1.03, 0.0447), "1.030 ± 0.045");
        assert_eq!(value_pm(9.8123, 0.0996), "9.81 ± 0.10"); // σ rounds up a decade
        assert_eq!(value_pm(12345.0, 230.0), "12350 ± 230");
        assert_eq!(value_pm(-0.0004, 0.012), "0.000 ± 0.012"); // no "-0.000"
        assert_eq!(value_pm(2.5, 1.0), "2.5 ± 1.0");
        assert_eq!(value_pm(6.674e-11, 1.5e-15), "(6.67400 ± 0.00015)E-11");
        assert_eq!(value_pm(3.0e8, 2.4e6), "(3.000 ± 0.024)E8");
        assert_eq!(value_pm(1.5e-5, 2e-6), "(1.50 ± 0.20)E-5");
        assert_eq!(value_pm(-2.0e7, 3.0e5), "(-2.000 ± 0.030)E7");
        assert_eq!(value_pm(5.0, 0.0), "5 ± 0");
    }

    #[test]
    fn log_extraction() {
        let sh = sheet(&[&["0", "1"], &["1", "-2"], &["2", "4"], &["3", "8"], &["x", "1"]]);
        let s = ser(0, 1, ErrSpec::None, ErrSpec::Const(5.0), Style::LinesPoints, 0, 4);
        let mut sp = spec(s.clone());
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
