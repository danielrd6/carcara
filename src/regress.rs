//! Straight-line fit y = a + b·x, following Numerical Recipes §15.2
//! ("Fitting Data to a Straight Line", routine `fit`).
//!
//! * With σy: weights 1/σᵢ², uncertainties of a and b from the σᵢ, χ² and the
//!   goodness-of-fit probability Q = Q((N−2)/2, χ²/2).
//! * Without σy: all points weighted equally; as in NR the uncertainties of
//!   a and b are scaled by σ_est = sqrt(χ²/(N−2)), the scatter of the
//!   residuals, and Q is not meaningful.
//!
//! No GUI code: used by the LINFIT spreadsheet function and the dialog.

use crate::formula::{ErrKind, Value};

/// Uncertainty of y as given by the user.
pub enum SigmaArg<'a> {
    None,
    Const(f64),
    /// One value per point, aligned with x and y.
    Values(&'a [Value]),
}

/// The points that take part in a fit.
#[derive(Debug, Default)]
pub struct Data {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// None = no uncertainties (equal weights).
    pub sig: Option<Vec<f64>>,
    /// Positions (0-based, within the ranges) that were used.
    pub used: Vec<usize>,
    /// Positions with something in them that isn't a number (text, errors).
    pub skipped: Vec<usize>,
}

#[derive(Debug, PartialEq)]
pub enum CollectError {
    /// x, y (and σ) ranges hold different numbers of cells.
    Shape,
    /// σ missing, not a number, or ≤ 0 at this position (0-based).
    BadSigma(usize),
    /// A constant σ ≤ 0.
    BadConstSigma,
}

/// Pair up x and y (and σ) position by position. A position is used when x
/// and y are both numbers; blank positions are ignored; anything else is
/// listed in `skipped`. Every used point needs a σ > 0 when σ is given.
pub fn collect(xs: &[Value], ys: &[Value], sig: SigmaArg) -> Result<Data, CollectError> {
    if xs.len() != ys.len() {
        return Err(CollectError::Shape);
    }
    if let SigmaArg::Values(s) = &sig {
        if s.len() != xs.len() {
            return Err(CollectError::Shape);
        }
    }
    if let SigmaArg::Const(c) = sig {
        if !(c > 0.0 && c.is_finite()) {
            return Err(CollectError::BadConstSigma);
        }
    }
    let mut d = Data { sig: match sig { SigmaArg::None => None, _ => Some(Vec::new()) }, ..Default::default() };
    for i in 0..xs.len() {
        match (&xs[i], &ys[i]) {
            (Value::Number(x), Value::Number(y)) => {
                let s = match &sig {
                    SigmaArg::None => None,
                    SigmaArg::Const(c) => Some(*c),
                    SigmaArg::Values(v) => match &v[i] {
                        Value::Number(s) if *s > 0.0 && s.is_finite() => Some(*s),
                        _ => return Err(CollectError::BadSigma(i)),
                    },
                };
                d.x.push(*x);
                d.y.push(*y);
                if let (Some(v), Some(s)) = (d.sig.as_mut(), s) {
                    v.push(s);
                }
                d.used.push(i);
            }
            (Value::Empty, Value::Empty) => {}
            _ => d.skipped.push(i),
        }
    }
    Ok(d)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    pub n: usize,
    pub a: f64,
    pub b: f64,
    pub sa: f64,
    pub sb: f64,
    /// Covariance of a and b.
    pub cov: f64,
    /// Correlation coefficient of a and b, cov/(σa σb).
    pub rab: f64,
    pub chi2: f64,
    /// Degrees of freedom N − 2.
    pub dof: usize,
    /// Goodness of fit Q; only with σy and N > 2.
    pub q: Option<f64>,
    /// Estimated σ of the y values, sqrt(χ²/(N−2)); only without σy.
    pub sy_est: Option<f64>,
    /// Pearson correlation coefficient of x and y (unweighted).
    pub r: Option<f64>,
    pub weighted: bool,
}

/// The fit itself (NR `fit`, two-pass t-formulation for round-off).
pub fn fit(d: &Data) -> Result<Fit, ErrKind> {
    let n = d.x.len();
    let weighted = d.sig.is_some();
    // with σ two points already give a, b and their errors; without σ the
    // errors come from the scatter, which needs a third point
    if n < 2 || (!weighted && n < 3) {
        return Err(ErrKind::Div0);
    }
    let sig = |i: usize| d.sig.as_ref().map_or(1.0, |s| s[i]);

    let (mut ss, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let wt = 1.0 / (sig(i) * sig(i));
        ss += wt;
        sx += d.x[i] * wt;
        sy += d.y[i] * wt;
    }
    let sxoss = sx / ss;
    let (mut st2, mut b) = (0.0, 0.0);
    for i in 0..n {
        let t = (d.x[i] - sxoss) / sig(i);
        st2 += t * t;
        b += t * d.y[i] / sig(i);
    }
    if !(st2 > 0.0) {
        return Err(ErrKind::Div0); // all x equal: vertical line
    }
    b /= st2;
    let a = (sy - sx * b) / ss;
    let mut sa = ((1.0 + sx * sx / (ss * st2)) / ss).sqrt();
    let mut sb = (1.0 / st2).sqrt();
    let mut cov = -sxoss / st2;

    let chi2: f64 = (0..n).map(|i| ((d.y[i] - a - b * d.x[i]) / sig(i)).powi(2)).sum();
    let dof = n - 2;
    let (q, sy_est) = if weighted {
        (if dof > 0 { Some(gammq(0.5 * dof as f64, 0.5 * chi2)) } else { None }, None)
    } else {
        let sdat = (chi2 / dof as f64).sqrt();
        sa *= sdat;
        sb *= sdat;
        cov *= sdat * sdat;
        (None, Some(sdat))
    };
    let rab = if sa > 0.0 && sb > 0.0 { cov / (sa * sb) } else { 0.0 };
    Ok(Fit { n, a, b, sa, sb, cov, rab, chi2, dof, q, sy_est, r: pearson(&d.x, &d.y), weighted })
}

fn pearson(x: &[f64], y: &[f64]) -> Option<f64> {
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for i in 0..x.len() {
        let (dx, dy) = (x[i] - mx, y[i] - my);
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    if sxx > 0.0 && syy > 0.0 { Some(sxy / (sxx * syy).sqrt()) } else { None }
}

/// Quantity names accepted by LINFIT's last argument.
pub const QUANTITIES: &[&str] = &["a", "b", "sa", "sb", "cov", "rab", "chi2", "chi2r", "dof", "n", "q", "sy", "r"];

/// One quantity of a fit, by name. #N/A when it doesn't apply (Q without σy,
/// σ_est with σy), #NAME? for an unknown name.
pub fn quantity(f: &Fit, name: &str) -> Result<f64, ErrKind> {
    let na = |o: Option<f64>| o.ok_or(ErrKind::Na);
    match name.trim().to_ascii_lowercase().as_str() {
        "a" => Ok(f.a),
        "b" => Ok(f.b),
        "sa" => Ok(f.sa),
        "sb" => Ok(f.sb),
        "cov" => Ok(f.cov),
        "rab" => Ok(f.rab),
        "chi2" => Ok(f.chi2),
        "chi2r" => {
            if f.dof == 0 { Err(ErrKind::Div0) } else { Ok(f.chi2 / f.dof as f64) }
        }
        "dof" => Ok(f.dof as f64),
        "n" => Ok(f.n as f64),
        "q" => na(f.q),
        "sy" => na(f.sy_est),
        "r" => na(f.r),
        _ => Err(ErrKind::Name),
    }
}

// ------------------------------------------------------------ incomplete gamma (NR §6.1–6.2)

/// ln Γ(x) for x > 0 (Lanczos approximation, as in NR `gammln`).
pub fn gammln(xx: f64) -> f64 {
    const COF: [f64; 6] = [
        76.18009172947146,
        -86.50532032941677,
        24.01409824083091,
        -1.231739572450155,
        0.1208650973866179e-2,
        -0.5395239384953e-5,
    ];
    let x = xx;
    let mut y = xx;
    let tmp = x + 5.5;
    let tmp = tmp - (x + 0.5) * tmp.ln();
    let mut ser = 1.000000000190015;
    for c in COF {
        y += 1.0;
        ser += c / y;
    }
    -tmp + (2.5066282746310005 * ser / x).ln()
}

/// Q(a, x) = 1 − P(a, x), the regularized upper incomplete gamma function.
/// For a fit, Q(ν/2, χ²/2) is the probability that χ² would be at least
/// this large by chance if the model and the σ are right.
pub fn gammq(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    if x < a + 1.0 { 1.0 - gser(a, x) } else { gcf(a, x) }
}

/// P(a, x) by its series (good for x < a + 1).
fn gser(a: f64, x: f64) -> f64 {
    let gln = gammln(a);
    let mut ap = a;
    let mut del = 1.0 / a;
    let mut sum = del;
    for _ in 0..1000 {
        ap += 1.0;
        del *= x / ap;
        sum += del;
        if del.abs() < sum.abs() * 1e-15 {
            break;
        }
    }
    sum * (-x + a * x.ln() - gln).exp()
}

/// Q(a, x) by its continued fraction, modified Lentz (good for x ≥ a + 1).
fn gcf(a: f64, x: f64) -> f64 {
    const FPMIN: f64 = 1e-300;
    let gln = gammln(a);
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / FPMIN;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..1000 {
        let an = -(i as f64) * (i as f64 - a);
        b += 2.0;
        d = an * d + b;
        if d.abs() < FPMIN {
            d = FPMIN;
        }
        c = b + an / c;
        if c.abs() < FPMIN {
            c = FPMIN;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-15 {
            break;
        }
    }
    (-x + a * x.ln() - gln).exp() * h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nums(v: &[f64]) -> Vec<Value> {
        v.iter().map(|x| Value::Number(*x)).collect()
    }
    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1e-300)
    }

    #[test]
    fn gamma_functions() {
        // Γ(5) = 24, Γ(1/2) = √π
        assert!(close(gammln(5.0), 24f64.ln(), 1e-12));
        assert!(close(gammln(0.5), std::f64::consts::PI.sqrt().ln(), 1e-10));
        // χ² survival function: Q(ν/2, χ²/2). Reference values:
        // ν=5, χ²=5 → 0.4158801869; ν=4, χ²=10 → 0.0404276819 (= e^-5 (1+5));
        // ν=2, χ²=3 → e^-1.5
        assert!(close(gammq(2.5, 2.5), 0.4158801869, 1e-8));
        assert!(close(gammq(2.0, 5.0), 6.0 * (-5f64).exp(), 1e-12));
        assert!(close(gammq(1.0, 1.5), (-1.5f64).exp(), 1e-12));
        assert_eq!(gammq(3.0, 0.0), 1.0);
    }

    #[test]
    fn exact_line() {
        let x = [0.0, 1.0, 2.0, 3.0, 4.0];
        let y: Vec<f64> = x.iter().map(|v| 2.0 + 3.0 * v).collect();
        let d = collect(&nums(&x), &nums(&y), SigmaArg::None).unwrap();
        let f = fit(&d).unwrap();
        assert!(close(f.a, 2.0, 1e-12) && close(f.b, 3.0, 1e-12));
        assert!(f.chi2 < 1e-20 && f.sa < 1e-9 && f.sb < 1e-9);
        assert!(close(f.r.unwrap(), 1.0, 1e-12));
        assert_eq!(f.q, None);
    }

    /// Compare against the textbook closed-form solution (NR eqs. 15.2.6,
    /// 15.2.9) computed separately: Δ = S·Sxx − Sx², a = (Sxx·Sy − Sx·Sxy)/Δ,
    /// b = (S·Sxy − Sx·Sy)/Δ, σa² = Sxx/Δ, σb² = S/Δ, cov = −Sx/Δ.
    #[test]
    fn weighted_against_closed_form() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let y = [2.9, 5.2, 6.8, 9.3, 10.9, 13.4];
        let s = [0.2, 0.3, 0.2, 0.4, 0.3, 0.5];
        let d = collect(&nums(&x), &nums(&y), SigmaArg::Values(&nums(&s))).unwrap();
        let f = fit(&d).unwrap();
        let (mut ss, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in 0..6 {
            let w = 1.0 / (s[i] * s[i]);
            ss += w;
            sx += w * x[i];
            sy += w * y[i];
            sxx += w * x[i] * x[i];
            sxy += w * x[i] * y[i];
        }
        let del = ss * sxx - sx * sx;
        let a = (sxx * sy - sx * sxy) / del;
        let b = (ss * sxy - sx * sy) / del;
        assert!(close(f.a, a, 1e-10) && close(f.b, b, 1e-10));
        assert!(close(f.sa, (sxx / del).sqrt(), 1e-10));
        assert!(close(f.sb, (ss / del).sqrt(), 1e-10));
        assert!(close(f.cov, -sx / del, 1e-10));
        assert!(close(f.rab, -sx / (ss * sxx).sqrt(), 1e-10));
        let chi2: f64 = (0..6).map(|i| ((y[i] - a - b * x[i]) / s[i]).powi(2)).sum();
        assert!(close(f.chi2, chi2, 1e-10));
        assert_eq!(f.dof, 4);
        assert!(close(f.q.unwrap(), gammq(2.0, chi2 / 2.0), 1e-12));
        assert_eq!(f.sy_est, None);
        // independent reference: numpy.polyfit(w=1/σ, cov="unscaled") and
        // scipy.stats.chi2.sf on the same data
        assert!(close(f.a, 0.8718681703, 1e-9) && close(f.b, 2.033748579, 1e-9));
        assert!(close(f.sa, 0.2266608043, 1e-9) && close(f.sb, 0.07204868632, 1e-9));
        assert!(close(f.cov, -0.014273975, 1e-8));
        assert!(close(f.chi2, 2.685691494, 1e-9) && close(f.q.unwrap(), 0.6117207293, 1e-8));
    }

    /// Unweighted: ordinary least squares, with σa, σb from the residual scatter.
    #[test]
    fn unweighted_against_closed_form() {
        let x = [0.0, 0.5, 1.0, 1.5, 2.0, 2.5];
        let y = [1.1, 1.9, 3.2, 3.9, 5.1, 5.8];
        let d = collect(&nums(&x), &nums(&y), SigmaArg::None).unwrap();
        let f = fit(&d).unwrap();
        let n = 6.0;
        let (sx, sy): (f64, f64) = (x.iter().sum(), y.iter().sum());
        let sxx: f64 = x.iter().map(|v| v * v).sum();
        let sxy: f64 = x.iter().zip(&y).map(|(a, b)| a * b).sum();
        let del = n * sxx - sx * sx;
        let b = (n * sxy - sx * sy) / del;
        let a = (sxx * sy - sx * sxy) / del;
        let res2: f64 = x.iter().zip(&y).map(|(xi, yi)| (yi - a - b * xi).powi(2)).sum();
        let s2 = res2 / (n - 2.0);
        assert!(close(f.a, a, 1e-12) && close(f.b, b, 1e-12));
        assert!(close(f.sb, (n * s2 / del).sqrt(), 1e-10));
        assert!(close(f.sa, (sxx * s2 / del).sqrt(), 1e-10));
        assert!(close(f.sy_est.unwrap(), s2.sqrt(), 1e-12));
        assert!(close(f.cov, -sx * s2 / del, 1e-10));
        assert_eq!(f.q, None);
        assert_eq!(quantity(&f, "q"), Err(ErrKind::Na));
        assert!(close(quantity(&f, "chi2r").unwrap(), s2, 1e-10));
    }

    /// A constant σ gives the unweighted a and b, with errors from σ.
    #[test]
    fn constant_sigma() {
        let x = [1.0, 2.0, 3.0, 4.0];
        let y = [1.0, 2.1, 2.9, 4.2];
        let u = fit(&collect(&nums(&x), &nums(&y), SigmaArg::None).unwrap()).unwrap();
        let c = fit(&collect(&nums(&x), &nums(&y), SigmaArg::Const(0.1)).unwrap()).unwrap();
        assert!(close(u.a, c.a, 1e-12) && close(u.b, c.b, 1e-12));
        // σb = σ / sqrt(Σ(x - x̄)²) = 0.1 / sqrt(5)
        assert!(close(c.sb, 0.1 / 5f64.sqrt(), 1e-12));
        assert!(c.q.is_some());
    }

    #[test]
    fn collecting() {
        let xs = vec![Value::Number(1.0), Value::Number(2.0), Value::Empty, Value::Text("x".into()), Value::Number(5.0)];
        let ys = vec![Value::Number(1.0), Value::Number(2.0), Value::Empty, Value::Number(4.0), Value::Error(ErrKind::Div0)];
        let d = collect(&xs, &ys, SigmaArg::None).unwrap();
        assert_eq!(d.used, vec![0, 1]);
        assert_eq!(d.skipped, vec![3, 4]);
        // σ must be > 0 for every used point
        let s = vec![Value::Number(0.1), Value::Number(0.0), Value::Empty, Value::Empty, Value::Empty];
        assert_eq!(collect(&xs, &ys, SigmaArg::Values(&s)).unwrap_err(), CollectError::BadSigma(1));
        assert_eq!(collect(&xs, &ys[..3], SigmaArg::None).unwrap_err(), CollectError::Shape);
        assert_eq!(collect(&xs, &ys, SigmaArg::Const(0.0)).unwrap_err(), CollectError::BadConstSigma);
        // too few points
        let d = collect(&xs[..2], &ys[..2], SigmaArg::None).unwrap();
        assert_eq!(fit(&d), Err(ErrKind::Div0));
        // all x equal
        let xs = nums(&[1.0, 1.0, 1.0]);
        let d = collect(&xs, &nums(&[1.0, 2.0, 3.0]), SigmaArg::None).unwrap();
        assert_eq!(fit(&d), Err(ErrKind::Div0));
    }
}
