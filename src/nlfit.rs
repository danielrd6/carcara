//! Least-squares fit of a function the user writes, y = f(x; p₁, p₂, ...),
//! by the Levenberg–Marquardt method of Numerical Recipes §15.5 (`mrqmin`,
//! `mrqcof`), with the derivatives ∂f/∂pⱼ taken numerically.
//!
//! * With σy: χ² = Σ ((yᵢ − f(xᵢ))/σᵢ)², parameter uncertainties from the
//!   inverse of the curvature matrix, and Q = Q(ν/2, χ²/2), ν = N − M.
//! * Without σy: equal weights, and as in the straight-line fit the
//!   covariance is scaled by χ²/ν (the scatter of the residuals); no Q.
//! * With σx (effective variance, Orear 1982): each point's σ is
//!   σᵢ² = σyᵢ² + (f′(xᵢ)·σxᵢ)², the y uncertainty plus the x uncertainty
//!   carried through the slope of f at that point (σy = 0 allowed: y exact).
//!   Since σᵢ changes with the parameters, the fit works on the residuals
//!   rᵢ = (yᵢ − f(xᵢ))/σᵢ and their derivatives with the σᵢ included, so it
//!   minimises χ² = Σ rᵢ² itself. For a straight line this is the York line
//!   of `regress`, with the same σ. f′(x) is a numerical derivative.
//!
//! No GUI code. The function is parsed by the spreadsheet's formula engine
//! (`formula::parse_fit`), so it has the same functions and operators.

use crate::formula::{self, CellRef, CellSource, Expr, ParseError, Value};
use crate::regress::gammq;

/// Most parameters a function may have (the dialog has this many fields).
pub const MAX_PARAMS: usize = 6;

/// Is this name the independent variable?
pub fn is_x(name: &str) -> bool {
    name == "x" || name == "X"
}

/// A parsed function and its parameters, in order of first appearance.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub expr: Expr,
    pub params: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ModelError {
    Parse(ParseError),
    /// Nothing to fit: the function has no names other than x.
    NoParams,
    /// More than MAX_PARAMS parameters (how many there are).
    TooMany(usize),
}

/// Values for evaluating the expression: x and the parameters.
struct Env<'a> {
    names: &'a [String],
    p: &'a [f64],
    x: f64,
}

impl CellSource for Env<'_> {
    fn value(&self, _r: CellRef) -> Value {
        Value::Empty // fit expressions have no cell references
    }
    fn range_values(&self, _tl: CellRef, _br: CellRef) -> Vec<Value> {
        Vec::new()
    }
    fn var(&self, name: &str) -> Option<f64> {
        if is_x(name) {
            return Some(self.x);
        }
        self.names.iter().position(|n| n == name).map(|i| self.p[i])
    }
}

impl Model {
    pub fn parse(src: &str) -> Result<Model, ModelError> {
        let expr = formula::parse_fit(src).map_err(ModelError::Parse)?;
        let mut names = Vec::new();
        expr.vars(&mut names);
        names.retain(|n| !is_x(n));
        if names.is_empty() {
            return Err(ModelError::NoParams);
        }
        if names.len() > MAX_PARAMS {
            return Err(ModelError::TooMany(names.len()));
        }
        Ok(Model { expr, params: names })
    }

    /// f(x; p), or None where it can't be calculated (log of a negative
    /// number, division by zero, overflow...).
    pub fn eval(&self, x: f64, p: &[f64]) -> Option<f64> {
        match formula::eval(&self.expr, &Env { names: &self.params, p, x }) {
            Value::Number(v) if v.is_finite() => Some(v),
            Value::Bool(b) => Some(if b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NlFit {
    pub p: Vec<f64>,
    /// Uncertainties: square roots of the covariance diagonal.
    pub sp: Vec<f64>,
    pub cov: Vec<Vec<f64>>,
    pub chi2: f64,
    /// Degrees of freedom N − M.
    pub dof: usize,
    /// Goodness of fit; only with σ (y or x) and ν > 0.
    pub q: Option<f64>,
    /// Fitted with uncertainties (σy, σx or both).
    pub weighted: bool,
    /// Fitted with uncertainties in x (effective variance).
    pub with_x: bool,
    pub iterations: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NlError {
    /// Fewer points than needed: M with σ, M + 1 without.
    TooFew,
    /// A σ < 0 or not finite, or a point with no uncertainty: σy ≤ 0
    /// without σx, σy = σx = 0 with it.
    BadSigma,
    /// f can't be calculated at this x with the initial values.
    Eval(f64),
    /// With σx and σy = 0 at this x, f is flat there with the initial
    /// values, so the point has no uncertainty at all.
    Flat(f64),
    /// The parameters can't be told apart: some don't change f at all, or
    /// two of them only appear as a combination (as a and b in a·b·x).
    Singular,
    /// No minimum found within the iteration limit.
    NoConvergence,
}

const MAX_ITER: usize = 1000;

/// Fit `model` to the points (x, y), weighted by `sy` and/or `sx` if given,
/// starting from the parameter values `p0`.
///
/// With σx, χ² can have more than one minimum even for a straight line
/// (NR §15.3), and a start far away may end in the wrong one. So the fit
/// first ignores σx (the ordinary fit from `p0`, which for a function
/// linear in its parameters has a single minimum) and starts the fit with
/// σx from its result; from `p0` itself only if that fails.
pub fn fit(model: &Model, x: &[f64], y: &[f64], sy: Option<&[f64]>, sx: Option<&[f64]>, p0: &[f64]) -> Result<NlFit, NlError> {
    if sx.is_none() {
        return fit_from(model, x, y, sy, None, p0);
    }
    // the ordinary fit needs σy > 0 everywhere; otherwise unweighted
    let sy_pre = sy.filter(|s| s.iter().all(|v| *v > 0.0));
    if let Ok(pre) = fit_from(model, x, y, sy_pre, None, p0) {
        if let Ok(f) = fit_from(model, x, y, sy, sx, &pre.p) {
            return Ok(f);
        }
    }
    fit_from(model, x, y, sy, sx, p0)
}

fn fit_from(model: &Model, x: &[f64], y: &[f64], sy: Option<&[f64]>, sx: Option<&[f64]>, p0: &[f64]) -> Result<NlFit, NlError> {
    let (n, m) = (x.len(), model.params.len());
    assert_eq!(p0.len(), m);
    let with_x = sx.is_some();
    let weighted = sy.is_some() || with_x;
    if n < m + usize::from(!weighted) || n == 0 {
        return Err(NlError::TooFew);
    }
    for s in [sy, sx].into_iter().flatten() {
        if s.len() != n || s.iter().any(|v| !(*v >= 0.0 && v.is_finite())) {
            return Err(NlError::BadSigma);
        }
    }
    let sy_at = |i: usize| sy.map_or(if with_x { 0.0 } else { 1.0 }, |s| s[i]);
    let sx_at = |i: usize| sx.map_or(0.0, |s| s[i]);
    if (0..n).any(|i| sy_at(i) <= 0.0 && sx_at(i) <= 0.0) {
        return Err(NlError::BadSigma);
    }
    for &xi in x {
        if model.eval(xi, p0).is_none() {
            return Err(NlError::Eval(xi));
        }
    }

    // step for f′(x): a small fraction of the size of the x values
    let xscale = x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    let hx = if xscale > 0.0 { 1e-5 * xscale } else { 1e-5 };
    let slope = |xi: f64, f: f64, p: &[f64]| -> Option<f64> {
        match (model.eval(xi + hx, p), model.eval(xi - hx, p)) {
            (Some(u), Some(d)) => Some((u - d) / (2.0 * hx)),
            (Some(u), None) => Some((u - f) / hx),
            (None, Some(d)) => Some((f - d) / hx),
            (None, None) => None,
        }
    };
    // residual (yᵢ − f)/σᵢ at point i; None where it can't be calculated
    // (or σᵢ = 0: σy = 0 and f flat with σx)
    let resid = |i: usize, p: &[f64]| -> Option<f64> {
        let f = model.eval(x[i], p)?;
        let s2 = if with_x {
            let d = slope(x[i], f, p)? * sx_at(i);
            sy_at(i).powi(2) + d * d
        } else {
            sy_at(i).powi(2)
        };
        (s2 > 0.0 && s2.is_finite()).then(|| (y[i] - f) / s2.sqrt())
    };
    if with_x {
        if let Some(i) = (0..n).find(|&i| resid(i, p0).is_none()) {
            return Err(NlError::Flat(x[i]));
        }
    }
    let chi2_of = |p: &[f64]| -> f64 {
        let mut c = 0.0;
        for i in 0..n {
            match resid(i, p) {
                Some(r) => c += r * r,
                None => return f64::INFINITY,
            }
        }
        c
    };

    // curvature matrix α = JᵀJ and β = −Jᵀr, J = ∂r/∂p (NR mrqcof, written
    // for residuals so that σᵢ may depend on p). The step for ∂/∂pⱼ follows
    // the largest size pⱼ has had (`scale`), not its current value: a
    // parameter heading to zero would otherwise get a step too small to
    // change f at all, as `a` in a + b·x.
    let coefs = |p: &[f64], scale: &[f64]| -> Option<(Vec<Vec<f64>>, Vec<f64>)> {
        let mut alpha = vec![vec![0.0; m]; m];
        let mut beta = vec![0.0; m];
        let mut g = vec![0.0; m]; // −∂rᵢ/∂pⱼ
        let mut q = p.to_vec();
        for i in 0..n {
            let r = resid(i, p)?;
            for j in 0..m {
                // central difference, falling back to one side near a
                // place where r can't be calculated
                let h = if scale[j] > 0.0 { 1e-6 * scale[j] } else { 1e-6 };
                q[j] = p[j] + h;
                let up = resid(i, &q);
                q[j] = p[j] - h;
                let down = resid(i, &q);
                q[j] = p[j];
                g[j] = -match (up, down) {
                    (Some(u), Some(d)) => (u - d) / (2.0 * h),
                    (Some(u), None) => (u - r) / h,
                    (None, Some(d)) => (r - d) / h,
                    (None, None) => return None,
                };
            }
            for j in 0..m {
                for k in 0..=j {
                    alpha[j][k] += g[j] * g[k];
                }
                beta[j] += r * g[j];
            }
        }
        for j in 1..m {
            for k in 0..j {
                alpha[k][j] = alpha[j][k];
            }
        }
        Some((alpha, beta))
    };

    let mut p = p0.to_vec();
    let mut scale: Vec<f64> = p0.iter().map(|v| v.abs()).collect();
    let mut chi2 = chi2_of(&p);
    let (mut alpha, mut beta) = coefs(&p, &scale).ok_or(NlError::Eval(x[0]))?;
    let mut lambda = 1e-3;
    let mut iterations = 0;
    let mut converged = chi2 == 0.0;
    while !converged {
        iterations += 1;
        if iterations > MAX_ITER {
            return Err(NlError::NoConvergence);
        }
        let mut a = alpha.clone();
        for j in 0..m {
            a[j][j] *= 1.0 + lambda;
        }
        let Some(dp) = solve(&a, &beta) else {
            // a parameter that doesn't change f at all (zero column)
            return Err(NlError::Singular);
        };
        let trial: Vec<f64> = p.iter().zip(&dp).map(|(a, b)| a + b).collect();
        let chi2_try = chi2_of(&trial);
        if chi2_try < chi2 {
            let small_step = dp.iter().zip(&p).all(|(d, v)| d.abs() <= 1e-10 * (v.abs() + 1e-30));
            let small_gain = chi2 - chi2_try <= 1e-12 * chi2;
            p = trial;
            for (s, v) in scale.iter_mut().zip(&p) {
                *s = s.max(v.abs());
            }
            chi2 = chi2_try;
            lambda = (lambda * 0.1).max(1e-12);
            match coefs(&p, &scale) {
                Some((a, b)) => (alpha, beta) = (a, b),
                None => return Err(NlError::NoConvergence),
            }
            converged = small_step || small_gain || chi2 == 0.0;
        } else {
            lambda *= 10.0;
            // no step, however short, lowers χ² any more: at the minimum
            // to within round-off
            converged = lambda > 1e12;
        }
    }

    // covariance: α⁻¹ at the minimum (λ = 0)
    let mut cov = invert(&alpha).ok_or(NlError::Singular)?;
    let dof = n - m;
    let q = if weighted && dof > 0 { Some(gammq(0.5 * dof as f64, 0.5 * chi2)) } else { None };
    if !weighted {
        let s2 = chi2 / dof as f64;
        cov.iter_mut().flatten().for_each(|c| *c *= s2);
    }
    let sp: Vec<f64> = (0..m).map(|j| cov[j][j].max(0.0).sqrt()).collect();
    if sp.iter().any(|s| !s.is_finite()) {
        return Err(NlError::Singular);
    }
    Ok(NlFit { p, sp, cov, chi2, dof, q, weighted, with_x, iterations })
}

/// Cholesky factor of a symmetric matrix after scaling it to unit diagonal
/// (so the singularity test doesn't depend on the parameters' units).
/// Returns (L, scale) or None if the matrix is not positive definite.
fn cholesky(a: &[Vec<f64>]) -> Option<(Vec<Vec<f64>>, Vec<f64>)> {
    let m = a.len();
    let d: Vec<f64> = (0..m).map(|j| a[j][j]).collect();
    if d.iter().any(|v| !(*v > 0.0 && v.is_finite())) {
        return None;
    }
    let s: Vec<f64> = d.iter().map(|v| 1.0 / v.sqrt()).collect();
    let mut l = vec![vec![0.0; m]; m];
    for i in 0..m {
        for j in 0..=i {
            let mut sum = a[i][j] * s[i] * s[j];
            for k in 0..j {
                sum -= l[i][k] * l[j][k];
            }
            if i == j {
                if sum <= 1e-13 {
                    return None; // columns (nearly) proportional
                }
                l[i][i] = sum.sqrt();
            } else {
                l[i][j] = sum / l[j][j];
            }
        }
    }
    Some((l, s))
}

/// Solve A·x = b for a symmetric positive definite A.
fn solve(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let (l, s) = cholesky(a)?;
    let m = b.len();
    // scaled system: (S A S)(S⁻¹ x) = S b
    let mut z: Vec<f64> = (0..m).map(|i| b[i] * s[i]).collect();
    for i in 0..m {
        for k in 0..i {
            z[i] -= l[i][k] * z[k];
        }
        z[i] /= l[i][i];
    }
    for i in (0..m).rev() {
        for k in i + 1..m {
            z[i] -= l[k][i] * z[k];
        }
        z[i] /= l[i][i];
    }
    Some((0..m).map(|i| z[i] * s[i]).collect())
}

fn invert(a: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let m = a.len();
    let mut inv = vec![vec![0.0; m]; m];
    for j in 0..m {
        let mut e = vec![0.0; m];
        e[j] = 1.0;
        let col = solve(a, &e)?;
        for i in 0..m {
            inv[i][j] = col[i];
        }
    }
    Some(inv)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1e-300)
    }

    #[test]
    fn parsing() {
        let m = Model::parse("A*exp(-x/tau) + c").unwrap();
        assert_eq!(m.params, vec!["A", "tau", "c"]);
        assert!(close(m.eval(2.0, &[3.0, 2.0, 1.0]).unwrap(), 3.0 * (-1f64).exp() + 1.0, 1e-15));
        // names that look like cells are parameters here
        assert_eq!(Model::parse("a1 + B2*x").unwrap().params, vec!["a1", "B2"]);
        assert_eq!(Model::parse("2*x").unwrap_err(), ModelError::NoParams);
        assert_eq!(Model::parse("a+b+c+d+e+f+g*x").unwrap_err(), ModelError::TooMany(7));
        assert_eq!(Model::parse("a(x+1)").unwrap_err(), ModelError::Parse(ParseError::UnknownFunction("a".into())));
        assert!(matches!(Model::parse("a*x +").unwrap_err(), ModelError::Parse(_)));
        assert!(matches!(Model::parse("a*A1:A3").unwrap_err(), ModelError::Parse(_)));
        assert!(matches!(Model::parse("randnorm(a; 1)").unwrap_err(), ModelError::Parse(ParseError::UnknownFunction(_))));
        // can't be calculated: None
        let m = Model::parse("sqrt(a - x)").unwrap();
        assert_eq!(m.eval(2.0, &[1.0]), None);
        assert_eq!(m.eval(1.0, &[5.0]), Some(2.0));
    }

    #[test]
    fn straight_line_agrees_with_linear_fit() {
        // same data as regress' tests: the general fit must reproduce NR fit
        let x = [0.0, 1.0, 2.0, 3.0, 4.0];
        let y = [1.1, 2.9, 5.2, 6.8, 9.1];
        let s = [0.1, 0.2, 0.1, 0.3, 0.2];
        let m = Model::parse("a + b*x").unwrap();
        for sig in [Some(&s[..]), None] {
            let d = crate::regress::Data { x: x.to_vec(), y: y.to_vec(), sig: sig.map(|v| v.to_vec()), ..Default::default() };
            let l = crate::regress::fit(&d).unwrap();
            let f = fit(&m, &x, &y, sig, None, &[0.0, 0.0]).unwrap();
            assert!(close(f.p[0], l.a, 1e-7) && close(f.p[1], l.b, 1e-7), "{:?} vs {:?}", f.p, (l.a, l.b));
            assert!(close(f.sp[0], l.sa, 1e-6) && close(f.sp[1], l.sb, 1e-6));
            assert!(close(f.cov[0][1], l.cov, 1e-6));
            assert!(close(f.chi2, l.chi2, 1e-9));
            assert_eq!(f.dof, 3);
            match (f.q, l.q) {
                (Some(a), Some(b)) => assert!(close(a, b, 1e-9)),
                (None, None) => {}
                other => panic!("{:?}", other),
            }
        }
    }

    #[test]
    fn exponential_decay() {
        // values checked against scipy.optimize.curve_fit(absolute_sigma=True)
        let x = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
        let y = [10.2, 6.0, 3.9, 2.2, 1.6, 0.8, 0.55, 0.3];
        let s = [0.3, 0.2, 0.2, 0.1, 0.1, 0.05, 0.05, 0.05];
        let m = Model::parse("A*exp(-x/tau)").unwrap();
        let f = fit(&m, &x, &y, Some(&s), None, &[1.0, 1.0]).unwrap();
        assert!(f.weighted && f.dof == 6);
        let expect = [10.086373500781281, 2.0214382153111905, 0.2353417953561953, 0.03744030770486578, 7.761621223781706, 0.2560929390824066];
        assert!(close(f.p[0], expect[0], 1e-6) && close(f.p[1], expect[1], 1e-6), "{:?}", f.p);
        assert!(close(f.sp[0], expect[2], 1e-4) && close(f.sp[1], expect[3], 1e-4), "{:?}", f.sp);
        assert!(close(f.chi2, expect[4], 1e-6), "{}", f.chi2);
        assert!(close(f.q.unwrap(), expect[5], 1e-5), "{:?}", f.q);
    }

    #[test]
    fn problems() {
        let m = Model::parse("a + b*x").unwrap();
        let (x, y) = ([1.0, 2.0], [1.0, 2.0]);
        assert_eq!(fit(&m, &x, &y, None, None, &[1.0, 1.0]).unwrap_err(), NlError::TooFew);
        assert!(fit(&m, &x, &y, Some(&[0.1, 0.1]), None, &[1.0, 1.0]).is_ok());
        assert_eq!(fit(&m, &x, &y, Some(&[0.1, 0.0]), None, &[1.0, 1.0]).unwrap_err(), NlError::BadSigma);
        // a and b only appear as their product
        let m = Model::parse("a*b*x").unwrap();
        let (x, y) = ([1.0, 2.0, 3.0, 4.0], [2.0, 4.1, 5.9, 8.0]);
        assert_eq!(fit(&m, &x, &y, None, None, &[1.0, 1.0]).unwrap_err(), NlError::Singular);
        // can't be calculated at the start
        let m = Model::parse("ln(x - c)").unwrap();
        assert_eq!(fit(&m, &x, &y, None, None, &[2.0]).unwrap_err(), NlError::Eval(1.0));
        // a perfect fit stops at once and gives zero uncertainties
        let m = Model::parse("c*x").unwrap();
        let f = fit(&m, &x, &[2.0, 4.0, 6.0, 8.0], None, None, &[2.0]).unwrap();
        assert_eq!((f.p[0], f.sp[0], f.chi2), (2.0, 0.0, 0.0));
    }

    #[test]
    fn tiny_and_huge_scales() {
        // parameters many orders of magnitude from 1 (units the user chose)
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        let m = Model::parse("G*x + c").unwrap();
        let y: Vec<f64> = x.iter().map(|v| 6.674e-11 * v + 2.0e-11).collect();
        let f = fit(&m, &x, &y, Some(&[1e-14; 5]), None, &[1e-10, 0.0]).unwrap();
        assert!(close(f.p[0], 6.674e-11, 1e-6) && close(f.p[1], 2.0e-11, 1e-5), "{:?}", f.p);
        let y: Vec<f64> = x.iter().map(|v| 3.0e8 * v + 1.0e9).collect();
        let f = fit(&m, &x, &y, Some(&[1e3; 5]), None, &[1.0, 1.0]).unwrap();
        assert!(close(f.p[0], 3.0e8, 1e-9) && close(f.p[1], 1.0e9, 1e-9), "{:?}", f.p);
    }

    #[test]
    fn sine_needs_a_good_start() {
        // y = 2 sin(1.5 x + 0.3): from a nearby start the fit finds it
        let x: Vec<f64> = (0..30).map(|i| i as f64 * 0.2).collect();
        let y: Vec<f64> = x.iter().map(|v| 2.0 * (1.5 * v + 0.3).sin()).collect();
        let m = Model::parse("A*sin(w*x + phi)").unwrap();
        let f = fit(&m, &x, &y, None, None, &[1.5, 1.4, 0.0]).unwrap();
        assert!(close(f.p[0], 2.0, 1e-8) && close(f.p[1], 1.5, 1e-8) && close(f.p[2], 0.3, 1e-7), "{:?}", f.p);
    }

    /// Effective variance on a straight line is the York fit of `regress`
    /// (York's 1966 data for Pearson's points).
    #[test]
    fn errors_in_x_straight_line_agrees_with_york() {
        let x = [0.0, 0.9, 1.8, 2.6, 3.3, 4.4, 5.2, 6.1, 6.5, 7.4];
        let y = [5.9, 5.4, 4.4, 4.6, 3.5, 3.7, 2.8, 2.8, 2.4, 1.5];
        let sx: Vec<f64> = [1000.0, 1000.0, 500.0, 800.0, 200.0, 80.0, 60.0, 20.0, 1.8, 1.0].iter().map(|w: &f64| 1.0 / w.sqrt()).collect();
        let sy: Vec<f64> = [1.0, 1.8, 4.0, 8.0, 20.0, 20.0, 70.0, 70.0, 100.0, 500.0].iter().map(|w: &f64| 1.0 / w.sqrt()).collect();
        let d = crate::regress::Data { x: x.to_vec(), y: y.to_vec(), sig: Some(sy.clone()), sx: Some(sx.clone()), ..Default::default() };
        let l = crate::regress::fit(&d).unwrap();
        let m = Model::parse("a + b*x").unwrap();
        let f = fit(&m, &x, &y, Some(&sy), Some(&sx), &[1.0, 1.0]).unwrap();
        assert!(f.weighted && f.with_x && f.dof == 8);
        assert!(close(f.p[0], l.a, 1e-7) && close(f.p[1], l.b, 1e-7), "{:?} vs {:?}", f.p, (l.a, l.b));
        assert!(close(f.sp[0], l.sa, 1e-5) && close(f.sp[1], l.sb, 1e-5), "{:?} vs {:?}", f.sp, (l.sa, l.sb));
        assert!(close(f.cov[0][1], l.cov, 1e-5));
        assert!(close(f.chi2, l.chi2, 1e-9) && close(f.q.unwrap(), l.q.unwrap(), 1e-8));
        // σx only (y exact) works too, with σy left out
        let lx = crate::regress::fit(&crate::regress::Data { x: x.to_vec(), y: y.to_vec(), sx: Some(sx.clone()), ..Default::default() }).unwrap();
        let fx = fit(&m, &x, &y, None, Some(&sx), &[1.0, 1.0]).unwrap();
        // (LM stops within a tiny fraction of σ of the minimum)
        assert!((fx.p[0] - lx.a).abs() < 1e-4 * lx.sa && (fx.p[1] - lx.b).abs() < 1e-4 * lx.sb, "{:?} vs {:?}", fx, lx);
        assert!(close(fx.sp[1], lx.sb, 1e-5) && close(fx.chi2, lx.chi2, 1e-9));
        // from a start that alone would end in the other minimum of χ²
        // (b ≈ +0.25, χ² ≈ 231), the fit still finds the right one
        let f = fit(&m, &x, &y, Some(&sy), Some(&sx), &[1.0, 5.0]).unwrap();
        assert!(close(f.p[1], l.b, 1e-7) && close(f.chi2, l.chi2, 1e-9));
    }

    /// A curve: checked against scipy.optimize.least_squares on the residuals
    /// (y − f)/√(σy² + (f′σx)²) with the exact f′, covariance (JᵀJ)⁻¹.
    #[test]
    fn errors_in_x_exponential_decay() {
        let x = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
        let y = [10.2, 6.0, 3.9, 2.2, 1.6, 0.8, 0.55, 0.3];
        let sy = [0.3, 0.2, 0.2, 0.1, 0.1, 0.05, 0.05, 0.05];
        let sx = [0.1; 8];
        let m = Model::parse("A*exp(-x/tau)").unwrap();
        let f = fit(&m, &x, &y, Some(&sy), Some(&sx), &[1.0, 1.0]).unwrap();
        assert!(close(f.p[0], 10.126491555519433, 1e-6) && close(f.p[1], 2.026305838875374, 1e-6), "{:?}", f.p);
        assert!(close(f.sp[0], 0.42280379722205125, 1e-4) && close(f.sp[1], 0.053905131948357825, 1e-4), "{:?}", f.sp);
        assert!(close(f.cov[0][1], -0.017637567786367193, 1e-4));
        assert!(close(f.chi2, 4.631645052265822, 1e-6) && close(f.q.unwrap(), 0.5918473276499492, 1e-5));
        // the x errors make each point less certain: larger σ, smaller χ²
        let g = fit(&m, &x, &y, Some(&sy), None, &[1.0, 1.0]).unwrap();
        assert!(f.sp[0] > g.sp[0] && f.sp[1] > g.sp[1] && f.chi2 < g.chi2);
        // σx = 0 everywhere is the ordinary fit
        let z = fit(&m, &x, &y, Some(&sy), Some(&[0.0; 8]), &[1.0, 1.0]).unwrap();
        for j in 0..2 {
            assert!(close(z.p[j], g.p[j], 1e-8) && close(z.sp[j], g.sp[j], 1e-6));
        }
    }

    #[test]
    fn errors_in_x_problems() {
        let (x, y) = ([1.0, 2.0, 3.0], [2.0, 2.1, 1.9]);
        let m = Model::parse("c").unwrap();
        // y exact and f flat: no uncertainty anywhere
        assert_eq!(fit(&m, &x, &y, None, Some(&[0.1; 3]), &[1.0]).unwrap_err(), NlError::Flat(1.0));
        // a point with σy = σx = 0, or a negative σ
        let m = Model::parse("a + b*x").unwrap();
        assert_eq!(fit(&m, &x, &y, Some(&[0.1, 0.0, 0.1]), Some(&[0.0, 0.0, 0.1]), &[1.0, 1.0]).unwrap_err(), NlError::BadSigma);
        assert_eq!(fit(&m, &x, &y, Some(&[0.1; 3]), Some(&[0.1, -0.1, 0.1]), &[1.0, 1.0]).unwrap_err(), NlError::BadSigma);
        // with σx two points are enough for a line, as with σy
        assert!(fit(&m, &x[..2], &y[..2], None, Some(&[0.1; 2]), &[1.0, 1.0]).is_ok());
    }
}
