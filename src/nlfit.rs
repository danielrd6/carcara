//! Least-squares fit of a function the user writes, y = f(x; p₁, p₂, ...),
//! by the Levenberg–Marquardt method of Numerical Recipes §15.5 (`mrqmin`,
//! `mrqcof`), with the derivatives ∂f/∂pⱼ taken numerically.
//!
//! * With σy: χ² = Σ ((yᵢ − f(xᵢ))/σᵢ)², parameter uncertainties from the
//!   inverse of the curvature matrix, and Q = Q(ν/2, χ²/2), ν = N − M.
//! * Without σy: equal weights, and as in the straight-line fit the
//!   covariance is scaled by χ²/ν (the scatter of the residuals); no Q.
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
    /// Goodness of fit; only with σy and ν > 0.
    pub q: Option<f64>,
    pub weighted: bool,
    pub iterations: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NlError {
    /// Fewer points than needed: M with σy, M + 1 without.
    TooFew,
    /// σy missing or ≤ 0 for some point.
    BadSigma,
    /// f can't be calculated at this x with the initial values.
    Eval(f64),
    /// The parameters can't be told apart: some don't change f at all, or
    /// two of them only appear as a combination (as a and b in a·b·x).
    Singular,
    /// No minimum found within the iteration limit.
    NoConvergence,
}

const MAX_ITER: usize = 1000;

/// Fit `model` to the points (x, y), weighted by `sig` if given, starting
/// from the parameter values `p0`.
pub fn fit(model: &Model, x: &[f64], y: &[f64], sig: Option<&[f64]>, p0: &[f64]) -> Result<NlFit, NlError> {
    let (n, m) = (x.len(), model.params.len());
    assert_eq!(p0.len(), m);
    let weighted = sig.is_some();
    if n < m + usize::from(!weighted) || n == 0 {
        return Err(NlError::TooFew);
    }
    if let Some(s) = sig {
        if s.iter().any(|v| !(*v > 0.0 && v.is_finite())) {
            return Err(NlError::BadSigma);
        }
    }
    let w = |i: usize| sig.map_or(1.0, |s| 1.0 / (s[i] * s[i]));
    for &xi in x {
        if model.eval(xi, p0).is_none() {
            return Err(NlError::Eval(xi));
        }
    }
    let chi2_of = |p: &[f64]| -> f64 {
        let mut c = 0.0;
        for i in 0..n {
            match model.eval(x[i], p) {
                Some(f) => c += (y[i] - f).powi(2) * w(i),
                None => return f64::INFINITY,
            }
        }
        c
    };

    // curvature matrix α = JᵀWJ and β = JᵀW(y − f) (NR mrqcof). The step
    // for ∂f/∂pⱼ follows the largest size pⱼ has had (`scale`), not its
    // current value: a parameter heading to zero would otherwise get a step
    // too small to change f at all, as `a` in a + b·x.
    let coefs = |p: &[f64], scale: &[f64]| -> Option<(Vec<Vec<f64>>, Vec<f64>)> {
        let mut alpha = vec![vec![0.0; m]; m];
        let mut beta = vec![0.0; m];
        let mut dyda = vec![0.0; m];
        let mut q = p.to_vec();
        for i in 0..n {
            let f = model.eval(x[i], p)?;
            for j in 0..m {
                // central difference, falling back to one side near a
                // place where f can't be calculated
                let h = if scale[j] > 0.0 { 1e-6 * scale[j] } else { 1e-6 };
                q[j] = p[j] + h;
                let up = model.eval(x[i], &q);
                q[j] = p[j] - h;
                let down = model.eval(x[i], &q);
                q[j] = p[j];
                dyda[j] = match (up, down) {
                    (Some(u), Some(d)) => (u - d) / (2.0 * h),
                    (Some(u), None) => (u - f) / h,
                    (None, Some(d)) => (f - d) / h,
                    (None, None) => return None,
                };
            }
            let (wi, dy) = (w(i), y[i] - f);
            for j in 0..m {
                let wt = dyda[j] * wi;
                for k in 0..=j {
                    alpha[j][k] += wt * dyda[k];
                }
                beta[j] += dy * wt;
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
    Ok(NlFit { p, sp, cov, chi2, dof, q, weighted, iterations })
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
            let f = fit(&m, &x, &y, sig, &[0.0, 0.0]).unwrap();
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
        let f = fit(&m, &x, &y, Some(&s), &[1.0, 1.0]).unwrap();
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
        assert_eq!(fit(&m, &x, &y, None, &[1.0, 1.0]).unwrap_err(), NlError::TooFew);
        assert!(fit(&m, &x, &y, Some(&[0.1, 0.1]), &[1.0, 1.0]).is_ok());
        assert_eq!(fit(&m, &x, &y, Some(&[0.1, 0.0]), &[1.0, 1.0]).unwrap_err(), NlError::BadSigma);
        // a and b only appear as their product
        let m = Model::parse("a*b*x").unwrap();
        let (x, y) = ([1.0, 2.0, 3.0, 4.0], [2.0, 4.1, 5.9, 8.0]);
        assert_eq!(fit(&m, &x, &y, None, &[1.0, 1.0]).unwrap_err(), NlError::Singular);
        // can't be calculated at the start
        let m = Model::parse("ln(x - c)").unwrap();
        assert_eq!(fit(&m, &x, &y, None, &[2.0]).unwrap_err(), NlError::Eval(1.0));
        // a perfect fit stops at once and gives zero uncertainties
        let m = Model::parse("c*x").unwrap();
        let f = fit(&m, &x, &[2.0, 4.0, 6.0, 8.0], None, &[2.0]).unwrap();
        assert_eq!((f.p[0], f.sp[0], f.chi2), (2.0, 0.0, 0.0));
    }

    #[test]
    fn tiny_and_huge_scales() {
        // parameters many orders of magnitude from 1 (units the user chose)
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        let m = Model::parse("G*x + c").unwrap();
        let y: Vec<f64> = x.iter().map(|v| 6.674e-11 * v + 2.0e-11).collect();
        let f = fit(&m, &x, &y, Some(&[1e-14; 5]), &[1e-10, 0.0]).unwrap();
        assert!(close(f.p[0], 6.674e-11, 1e-6) && close(f.p[1], 2.0e-11, 1e-5), "{:?}", f.p);
        let y: Vec<f64> = x.iter().map(|v| 3.0e8 * v + 1.0e9).collect();
        let f = fit(&m, &x, &y, Some(&[1e3; 5]), &[1.0, 1.0]).unwrap();
        assert!(close(f.p[0], 3.0e8, 1e-9) && close(f.p[1], 1.0e9, 1e-9), "{:?}", f.p);
    }

    #[test]
    fn sine_needs_a_good_start() {
        // y = 2 sin(1.5 x + 0.3): from a nearby start the fit finds it
        let x: Vec<f64> = (0..30).map(|i| i as f64 * 0.2).collect();
        let y: Vec<f64> = x.iter().map(|v| 2.0 * (1.5 * v + 0.3).sin()).collect();
        let m = Model::parse("A*sin(w*x + phi)").unwrap();
        let f = fit(&m, &x, &y, None, &[1.5, 1.4, 0.0]).unwrap();
        assert!(close(f.p[0], 2.0, 1e-8) && close(f.p[1], 1.5, 1e-8) && close(f.p[2], 0.3, 1e-7), "{:?}", f.p);
    }
}
