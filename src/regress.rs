//! Straight-line fit y = a + b·x.
//!
//! * With σy only: Numerical Recipes §15.2 ("Fitting Data to a Straight
//!   Line", routine `fit`): weights 1/σᵢ², uncertainties of a and b from the
//!   σᵢ, χ² and the goodness-of-fit probability Q = Q((N−2)/2, χ²/2).
//! * Without σ: all points weighted equally; as in NR the uncertainties of
//!   a and b are scaled by σ_est = sqrt(χ²/(N−2)), the scatter of the
//!   residuals, and Q is not meaningful.
//! * With σx (and σy, or σy = 0): the line minimising the effective-variance
//!   χ² = Σ (yᵢ − a − b·xᵢ)² / (σyᵢ² + b²·σxᵢ²), as NR §15.3 (`fitexy`) and
//!   York et al. (2004, Am. J. Phys. 72, 367) with uncorrelated errors. The
//!   minimum is found by a scan over the line's angle and then polished with
//!   York's iteration; σa, σb and cov(a, b) are York's formulas (the same as
//!   ODR's unscaled covariance). Q as with σy.
//!
//! No GUI code: used by the LINFIT spreadsheet function and the dialog.

use crate::formula::{ErrKind, Value};

/// Uncertainty of y (or x) as given by the user.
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
    /// σy. None = no uncertainties in y (equal weights if σx is None too).
    pub sig: Option<Vec<f64>>,
    /// σx. None = x exact (the ordinary fits).
    pub sx: Option<Vec<f64>>,
    /// Positions (0-based, within the ranges) that were used.
    pub used: Vec<usize>,
    /// Positions with something in them that isn't a number (text, errors).
    pub skipped: Vec<usize>,
}

#[derive(Debug, PartialEq)]
pub enum CollectError {
    /// x, y (and σ) ranges hold different numbers of cells.
    Shape,
    /// At this position (0-based) a σ is missing or not a number ≥ 0, or
    /// the point has no uncertainty > 0 at all (σy > 0 or σx > 0).
    BadSigma(usize),
    /// A constant σ that can't be used: ≤ 0 without σx, < 0 with it.
    BadConstSigma,
}

/// Pair up x and y (and σy, σx) position by position. A position is used
/// when x and y are both numbers; blank positions are ignored; anything else
/// is listed in `skipped`.
///
/// Without σx every used point needs σy > 0, as before. With σx, σy and σx
/// may be 0 (that variable is exact at that point), but every used point
/// needs σy > 0 or σx > 0; σx with σy = `SigmaArg::None` means y is exact.
pub fn collect(xs: &[Value], ys: &[Value], sig: SigmaArg, sx: SigmaArg) -> Result<Data, CollectError> {
    if xs.len() != ys.len() {
        return Err(CollectError::Shape);
    }
    for s in [&sig, &sx] {
        if let SigmaArg::Values(v) = s {
            if v.len() != xs.len() {
                return Err(CollectError::Shape);
            }
        }
    }
    let with_x = !matches!(sx, SigmaArg::None);
    for s in [&sig, &sx] {
        if let SigmaArg::Const(c) = s {
            let ok = if with_x { *c >= 0.0 } else { *c > 0.0 };
            if !(ok && c.is_finite()) {
                return Err(CollectError::BadConstSigma);
            }
        }
    }
    let some = |s: &SigmaArg| if matches!(s, SigmaArg::None) { None } else { Some(Vec::new()) };
    let mut d = Data { sig: some(&sig), sx: some(&sx), ..Default::default() };
    // σ at position i: Ok(None) when not given, Err for a bad value
    let value_at = |s: &SigmaArg, i: usize| -> Result<Option<f64>, ()> {
        match s {
            SigmaArg::None => Ok(None),
            SigmaArg::Const(c) => Ok(Some(*c)),
            SigmaArg::Values(v) => match &v[i] {
                Value::Number(s) if *s >= 0.0 && s.is_finite() => Ok(Some(*s)),
                _ => Err(()),
            },
        }
    };
    for i in 0..xs.len() {
        match (&xs[i], &ys[i]) {
            (Value::Number(x), Value::Number(y)) => {
                let (Ok(s), Ok(t)) = (value_at(&sig, i), value_at(&sx, i)) else {
                    return Err(CollectError::BadSigma(i));
                };
                let has_unc = if with_x {
                    s.unwrap_or(0.0) > 0.0 || t.unwrap_or(0.0) > 0.0
                } else {
                    s.is_none_or(|v| v > 0.0)
                };
                if !has_unc {
                    return Err(CollectError::BadSigma(i));
                }
                d.x.push(*x);
                d.y.push(*y);
                if let (Some(v), Some(s)) = (d.sig.as_mut(), s) {
                    v.push(s);
                }
                if let (Some(v), Some(t)) = (d.sx.as_mut(), t) {
                    v.push(t);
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
    /// Goodness of fit Q; only with σ (y or x) and N > 2.
    pub q: Option<f64>,
    /// Estimated σ of the y values, sqrt(χ²/(N−2)); only without σ.
    pub sy_est: Option<f64>,
    /// Pearson correlation coefficient of x and y (unweighted).
    pub r: Option<f64>,
    /// Fitted with uncertainties (σy, σx or both).
    pub weighted: bool,
    /// Fitted with uncertainties in x (effective variance).
    pub with_x: bool,
}

/// The fit itself. #DIV/0! for too few points (2 with σ, 3 without) or all
/// x equal; #NUM! if the fit with σx finds no usable line (e.g. σy = 0 at
/// a point and the data flat, so that point's weight is infinite).
pub fn fit(d: &Data) -> Result<Fit, ErrKind> {
    if d.sx.is_some() {
        return fit_xy(d);
    }
    // NR `fit`, two-pass t-formulation for round-off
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
    Ok(Fit { n, a, b, sa, sb, cov, rab, chi2, dof, q, sy_est, r: pearson(&d.x, &d.y), weighted, with_x: false })
}

/// Weighted means and the χ² of the best line with slope b, for the
/// effective-variance weights Wᵢ = 1/(σyᵢ² + b²σxᵢ²).
struct AtSlope {
    w: Vec<f64>,
    xm: f64,
    ym: f64,
    chi2: f64,
}

/// None if a weight is infinite (a point with σy = 0, and b = 0 or σx = 0).
fn at_slope(x: &[f64], y: &[f64], sy: &[f64], sx: &[f64], b: f64) -> Option<AtSlope> {
    let w: Vec<f64> = (0..x.len()).map(|i| 1.0 / (sy[i] * sy[i] + b * b * sx[i] * sx[i])).collect();
    if w.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let sw: f64 = w.iter().sum();
    let xm = (0..x.len()).map(|i| w[i] * x[i]).sum::<f64>() / sw;
    let ym = (0..x.len()).map(|i| w[i] * y[i]).sum::<f64>() / sw;
    let chi2: f64 = (0..x.len()).map(|i| w[i] * (y[i] - ym - b * (x[i] - xm)).powi(2)).sum();
    chi2.is_finite().then_some(AtSlope { w, xm, ym, chi2 })
}

/// Straight line with uncertainties in x (and y): see the module notes.
fn fit_xy(d: &Data) -> Result<Fit, ErrKind> {
    use std::f64::consts::{FRAC_PI_2, PI};
    let n = d.x.len();
    if n < 2 {
        return Err(ErrKind::Div0);
    }
    let (x, y) = (&d.x[..], &d.y[..]);
    let zeros = vec![0.0; n];
    let sy = d.sig.as_deref().unwrap_or(&zeros);
    let sx = d.sx.as_deref().unwrap_or(&zeros);
    let (xmin, xmax) = x.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
    if !(xmax > xmin) {
        return Err(ErrKind::Div0); // all x equal: vertical line
    }
    let chi2_at = |b: f64| at_slope(x, y, sy, sx, b).map_or(f64::INFINITY, |s| s.chi2);

    // 1. χ²(b) can have more than one minimum (NR §15.3), so scan the angle
    //    θ of the line, b = s·tan θ, with s the data's own y/x scale, so the
    //    scan isn't crowded near ±90° when the units make b large or small.
    let spread = |v: &[f64]| {
        let m = v.iter().sum::<f64>() / n as f64;
        (v.iter().map(|t| (t - m).powi(2)).sum::<f64>() / n as f64).sqrt()
    };
    let s = match spread(y) / spread(x) {
        v if v > 0.0 && v.is_finite() => v,
        _ => 1.0,
    };
    const K: usize = 720;
    let step = PI / K as f64;
    let theta = |k: usize| -FRAC_PI_2 + (k as f64 + 0.5) * step;
    let (k0, c0) = (0..K)
        .map(|k| (k, chi2_at(s * theta(k).tan())))
        .fold((0, f64::INFINITY), |best, c| if c.1 < best.1 { c } else { best });
    if !c0.is_finite() {
        return Err(ErrKind::Num);
    }
    // 2. golden-section search around the best angle
    let g = |t: f64| chi2_at(s * t.tan());
    let lim = FRAC_PI_2 * (1.0 - 1e-12);
    let (mut lo, mut hi) = ((theta(k0) - step).max(-lim), (theta(k0) + step).min(lim));
    const R: f64 = 0.618_033_988_749_894_9; // (√5 − 1)/2
    let (mut t1, mut t2) = (hi - R * (hi - lo), lo + R * (hi - lo));
    let (mut g1, mut g2) = (g(t1), g(t2));
    for _ in 0..200 {
        if hi - lo <= 1e-15 * (1.0 + lo.abs()) {
            break;
        }
        if g1 <= g2 {
            (hi, t2, g2) = (t2, t1, g1);
            t1 = hi - R * (hi - lo);
            g1 = g(t1);
        } else {
            (lo, t1, g1) = (t1, t2, g2);
            t2 = lo + R * (hi - lo);
            g2 = g(t2);
        }
    }
    let mut b = s * (if g1 <= g2 { t1 } else { t2 }).tan();
    // 3. golden section only finds b to ~1e-8 (χ² is flat at a minimum);
    //    York's iteration b = Σ Wβ(y−Ȳ) / Σ Wβ(x−X̄) settles on it to full
    //    precision. Keep its result if χ² is no worse.
    let mut bp = b;
    for _ in 0..100 {
        let Some(a) = at_slope(x, y, sy, sx, bp) else { break };
        let (mut num, mut den, mut suu) = (0.0, 0.0, 0.0);
        for i in 0..n {
            let (u, v) = (x[i] - a.xm, y[i] - a.ym);
            let beta = a.w[i] * (u * sy[i] * sy[i] + bp * v * sx[i] * sx[i]);
            num += a.w[i] * beta * v;
            den += a.w[i] * beta * u;
            suu += a.w[i] * u * u;
        }
        let next = num / den;
        if !next.is_finite() {
            break;
        }
        let done = (next - bp).abs() <= 1e-14 * (next.abs() + 1.0 / suu.sqrt());
        bp = next;
        if done {
            break;
        }
    }
    if chi2_at(bp) <= chi2_at(b) * (1.0 + 1e-12) {
        b = bp;
    }

    // 4. intercept and York's uncertainties: with the adjusted points
    //    Xᵢ = X̄ + βᵢ and their weighted mean x̄, σb² = 1/Σ Wᵢ(Xᵢ − x̄)²,
    //    σa² = 1/ΣW + x̄²σb², cov(a, b) = −x̄σb².
    let at = at_slope(x, y, sy, sx, b).ok_or(ErrKind::Num)?;
    let a = at.ym - b * at.xm;
    let sw: f64 = at.w.iter().sum();
    let adj: Vec<f64> = (0..n)
        .map(|i| at.xm + at.w[i] * ((x[i] - at.xm) * sy[i] * sy[i] + b * (y[i] - at.ym) * sx[i] * sx[i]))
        .collect();
    let xbar = (0..n).map(|i| at.w[i] * adj[i]).sum::<f64>() / sw;
    let suu: f64 = (0..n).map(|i| at.w[i] * (adj[i] - xbar).powi(2)).sum();
    if !(suu > 0.0) {
        return Err(ErrKind::Num);
    }
    let sb = (1.0 / suu).sqrt();
    let sa = (1.0 / sw + xbar * xbar / suu).sqrt();
    let cov = -xbar / suu;
    let chi2 = at.chi2;
    let dof = n - 2;
    let q = if dof > 0 { Some(gammq(0.5 * dof as f64, 0.5 * chi2)) } else { None };
    let rab = if sa > 0.0 && sb > 0.0 { cov / (sa * sb) } else { 0.0 };
    if ![a, b, sa, sb, cov].iter().all(|v| v.is_finite()) {
        return Err(ErrKind::Num);
    }
    Ok(Fit { n, a, b, sa, sb, cov, rab, chi2, dof, q, sy_est: None, r: pearson(x, y), weighted: true, with_x: true })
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
        let d = collect(&nums(&x), &nums(&y), SigmaArg::None, SigmaArg::None).unwrap();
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
        let d = collect(&nums(&x), &nums(&y), SigmaArg::Values(&nums(&s)), SigmaArg::None).unwrap();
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
        let d = collect(&nums(&x), &nums(&y), SigmaArg::None, SigmaArg::None).unwrap();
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
        let u = fit(&collect(&nums(&x), &nums(&y), SigmaArg::None, SigmaArg::None).unwrap()).unwrap();
        let c = fit(&collect(&nums(&x), &nums(&y), SigmaArg::Const(0.1), SigmaArg::None).unwrap()).unwrap();
        assert!(close(u.a, c.a, 1e-12) && close(u.b, c.b, 1e-12));
        // σb = σ / sqrt(Σ(x - x̄)²) = 0.1 / sqrt(5)
        assert!(close(c.sb, 0.1 / 5f64.sqrt(), 1e-12));
        assert!(c.q.is_some());
    }

    #[test]
    fn collecting() {
        let xs = vec![Value::Number(1.0), Value::Number(2.0), Value::Empty, Value::Text("x".into()), Value::Number(5.0)];
        let ys = vec![Value::Number(1.0), Value::Number(2.0), Value::Empty, Value::Number(4.0), Value::Error(ErrKind::Div0)];
        let d = collect(&xs, &ys, SigmaArg::None, SigmaArg::None).unwrap();
        assert_eq!(d.used, vec![0, 1]);
        assert_eq!(d.skipped, vec![3, 4]);
        // σ must be > 0 for every used point
        let s = vec![Value::Number(0.1), Value::Number(0.0), Value::Empty, Value::Empty, Value::Empty];
        assert_eq!(collect(&xs, &ys, SigmaArg::Values(&s), SigmaArg::None).unwrap_err(), CollectError::BadSigma(1));
        assert_eq!(collect(&xs, &ys[..3], SigmaArg::None, SigmaArg::None).unwrap_err(), CollectError::Shape);
        assert_eq!(collect(&xs, &ys, SigmaArg::Const(0.0), SigmaArg::None).unwrap_err(), CollectError::BadConstSigma);
        // too few points
        let d = collect(&xs[..2], &ys[..2], SigmaArg::None, SigmaArg::None).unwrap();
        assert_eq!(fit(&d), Err(ErrKind::Div0));
        // all x equal
        let xs = nums(&[1.0, 1.0, 1.0]);
        let d = collect(&xs, &nums(&[1.0, 2.0, 3.0]), SigmaArg::None, SigmaArg::None).unwrap();
        assert_eq!(fit(&d), Err(ErrKind::Div0));
    }

    /// York's (1966) data for Pearson's points, the usual benchmark for
    /// fits with errors in x and y (weights ωx = 1/σx², ωy = 1/σy²).
    fn york_data() -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
        let x = vec![0.0, 0.9, 1.8, 2.6, 3.3, 4.4, 5.2, 6.1, 6.5, 7.4];
        let y = vec![5.9, 5.4, 4.4, 4.6, 3.5, 3.7, 2.8, 2.8, 2.4, 1.5];
        let wx = [1000.0, 1000.0, 500.0, 800.0, 200.0, 80.0, 60.0, 20.0, 1.8, 1.0];
        let wy = [1.0, 1.8, 4.0, 8.0, 20.0, 20.0, 70.0, 70.0, 100.0, 500.0];
        let sx = wx.iter().map(|w: &f64| 1.0 / w.sqrt()).collect();
        let sy = wy.iter().map(|w: &f64| 1.0 / w.sqrt()).collect();
        (x, y, sx, sy)
    }

    #[test]
    fn errors_in_x_and_y_york_benchmark() {
        let (x, y, sx, sy) = york_data();
        let d = collect(&nums(&x), &nums(&y), SigmaArg::Values(&nums(&sy)), SigmaArg::Values(&nums(&sx))).unwrap();
        let f = fit(&d).unwrap();
        assert!(f.weighted && f.with_x && f.dof == 8 && f.sy_est.is_none());
        // a and b as published (York et al. 2004; Cantrell 2008):
        // b = −0.4805334, a = 5.4799102. σ, cov, χ² and Q checked against
        // scipy.odr (unscaled cov_beta) and scipy.stats.chi2.sf
        assert!(close(f.b, -0.480533407446202, 1e-9), "{}", f.b);
        assert!(close(f.a, 5.479910224032867, 1e-9), "{}", f.a);
        assert!(close(f.sb, 0.05798500900077441, 1e-7), "{}", f.sb);
        assert!(close(f.sa, 0.2949707354931085, 1e-7), "{}", f.sa);
        assert!(close(f.cov, -0.0164725446581158, 1e-6), "{}", f.cov);
        assert!(close(f.chi2, 11.866353194061448, 1e-9), "{}", f.chi2);
        assert!(close(f.q.unwrap(), 0.15726722869125828, 1e-7));
        // the published σ (0.0706, 0.3592) are these scaled by √(χ²/ν)
        let k = (f.chi2 / 8.0).sqrt();
        assert!((f.sb * k - 0.0706).abs() < 5e-5 && (f.sa * k - 0.3592).abs() < 5e-5);
    }

    /// With σx → 0 the fit becomes the ordinary weighted fit.
    #[test]
    fn tiny_sigma_x_is_the_ordinary_fit() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let y = [2.9, 5.2, 6.8, 9.3, 10.9, 13.4];
        let s = [0.2, 0.3, 0.2, 0.4, 0.3, 0.5];
        let w = fit(&collect(&nums(&x), &nums(&y), SigmaArg::Values(&nums(&s)), SigmaArg::None).unwrap()).unwrap();
        let z = fit(&collect(&nums(&x), &nums(&y), SigmaArg::Values(&nums(&s)), SigmaArg::Const(0.0)).unwrap()).unwrap();
        assert!(z.with_x && !w.with_x);
        for (u, v) in [(z.a, w.a), (z.b, w.b), (z.sa, w.sa), (z.sb, w.sb), (z.cov, w.cov), (z.chi2, w.chi2)] {
            assert!(close(u, v, 1e-10), "{} vs {}", u, v);
        }
        let t = fit(&collect(&nums(&x), &nums(&y), SigmaArg::Values(&nums(&s)), SigmaArg::Const(1e-9)).unwrap()).unwrap();
        assert!(close(t.b, w.b, 1e-12) && close(t.sb, w.sb, 1e-12));
    }

    /// Swapping the roles of x and y gives the same line (b → 1/b): only
    /// fits with errors in both variables have this symmetry.
    #[test]
    fn errors_in_x_and_y_are_symmetric() {
        let (x, y, sx, sy) = york_data();
        let f = fit(&collect(&nums(&x), &nums(&y), SigmaArg::Values(&nums(&sy)), SigmaArg::Values(&nums(&sx))).unwrap()).unwrap();
        let g = fit(&collect(&nums(&y), &nums(&x), SigmaArg::Values(&nums(&sx)), SigmaArg::Values(&nums(&sy))).unwrap()).unwrap();
        assert!(close(g.b, 1.0 / f.b, 1e-9) && close(g.a, -f.a / f.b, 1e-9));
        assert!(close(g.chi2, f.chi2, 1e-9));
    }

    /// σx only (y exact): the line through two points, and checks against
    /// x = (y − a)/b fitted the ordinary way.
    #[test]
    fn sigma_x_only() {
        let x = [0.1, 0.9, 2.2, 2.8, 4.1];
        let y = [1.0, 3.0, 5.0, 7.0, 9.0];
        let f = fit(&collect(&nums(&x), &nums(&y), SigmaArg::None, SigmaArg::Const(0.1)).unwrap()).unwrap();
        // x on y by NR fit with σ = 0.1: x = c + d·y, so b = 1/d, a = −c/d
        let g = fit(&collect(&nums(&y), &nums(&x), SigmaArg::Const(0.1), SigmaArg::None).unwrap()).unwrap();
        assert!(close(f.b, 1.0 / g.b, 1e-10) && close(f.a, -g.a / g.b, 1e-10), "{:?} {:?}", f, g);
        assert!(close(f.chi2, g.chi2, 1e-10) && f.q.is_some());
        assert!(close(f.sb, g.sb / (g.b * g.b), 1e-8)); // σ(1/d) = σd/d²
        // two points: exact line, χ² = 0
        let f = fit(&collect(&nums(&x[..2]), &nums(&y[..2]), SigmaArg::None, SigmaArg::Const(0.1)).unwrap()).unwrap();
        assert!(close(f.b, 2.5, 1e-12) && f.chi2 < 1e-20 && f.q.is_none());
    }

    /// Large and small units: the angle scan uses the data's own scale.
    #[test]
    fn errors_in_x_and_y_with_odd_units() {
        let (x, y, sx, sy) = york_data();
        let f = fit(&collect(&nums(&x), &nums(&y), SigmaArg::Values(&nums(&sy)), SigmaArg::Values(&nums(&sx))).unwrap()).unwrap();
        let k = 1e9;
        let ys: Vec<f64> = y.iter().map(|v| v * k).collect();
        let sys: Vec<f64> = sy.iter().map(|v| v * k).collect();
        let xs: Vec<f64> = x.iter().map(|v| v * 1e-6).collect();
        let sxs: Vec<f64> = sx.iter().map(|v| v * 1e-6).collect();
        let g = fit(&collect(&nums(&xs), &nums(&ys), SigmaArg::Values(&nums(&sys)), SigmaArg::Values(&nums(&sxs))).unwrap()).unwrap();
        assert!(close(g.b, f.b * k * 1e6, 1e-9) && close(g.a, f.a * k, 1e-9) && close(g.sb, f.sb * k * 1e6, 1e-7));
    }

    #[test]
    fn collecting_with_sigma_x() {
        let xs = nums(&[1.0, 2.0, 3.0]);
        let ys = nums(&[1.0, 2.1, 2.9]);
        // with σx, zeros are fine as long as each point has some σ > 0
        let sy = nums(&[0.1, 0.0, 0.1]);
        let sx = nums(&[0.0, 0.2, 0.0]);
        let d = collect(&xs, &ys, SigmaArg::Values(&sy), SigmaArg::Values(&sx)).unwrap();
        assert_eq!(d.sig.as_deref(), Some(&[0.1, 0.0, 0.1][..]));
        assert_eq!(d.sx.as_deref(), Some(&[0.0, 0.2, 0.0][..]));
        assert!(fit(&d).is_ok());
        // ...but not a point with neither
        let sx0 = nums(&[0.0, 0.0, 0.1]);
        assert_eq!(collect(&xs, &ys, SigmaArg::Values(&sy), SigmaArg::Values(&sx0)).unwrap_err(), CollectError::BadSigma(1));
        assert_eq!(collect(&xs, &ys, SigmaArg::Const(0.0), SigmaArg::Const(0.0)).unwrap_err(), CollectError::BadSigma(0));
        // negative, empty or text σx is refused
        let bad = vec![Value::Number(0.1), Value::Empty, Value::Number(0.1)];
        assert_eq!(collect(&xs, &ys, SigmaArg::None, SigmaArg::Values(&bad)).unwrap_err(), CollectError::BadSigma(1));
        assert_eq!(collect(&xs, &ys, SigmaArg::Const(0.1), SigmaArg::Const(-0.1)).unwrap_err(), CollectError::BadConstSigma);
        assert_eq!(collect(&xs, &ys, SigmaArg::Values(&sy), SigmaArg::Values(&sx[..2])).unwrap_err(), CollectError::Shape);
        // all x equal; σy = 0 with flat data (infinite weight)
        let d = collect(&nums(&[1.0, 1.0, 1.0]), &ys, SigmaArg::Const(0.1), SigmaArg::Const(0.1)).unwrap();
        assert_eq!(fit(&d), Err(ErrKind::Div0));
        let d = collect(&xs, &nums(&[2.0, 2.0, 2.0]), SigmaArg::None, SigmaArg::Const(0.1)).unwrap();
        assert_eq!(fit(&d), Err(ErrKind::Num));
    }
}
