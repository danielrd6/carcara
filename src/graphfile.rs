//! Graphs saved inside the CSV file, as plain-text instructions below the
//! data. Each instruction is a row with a single cell in column A:
//!
//! ```text
//! #carcara graph
//! #carcara open=yes
//! #carcara title=Radioactive decay
//! #carcara x_label=t (s)
//! #carcara y_label=V (V)
//! #carcara y_log=yes
//! #carcara x_min=0
//! #carcara series=V (V)
//! #carcara x=A
//! #carcara y=B
//! #carcara sigma_y=C
//! #carcara rows=2-9
//! #carcara style=points
//! #carcara color=1
//! #carcara fit=function
//! #carcara function=A*exp(-x/tau)
//! #carcara initial A=10
//! #carcara initial tau=2
//! #carcara end
//! ```
//!
//! Keys are English and never translated, so files move between languages.
//! Columns are letters and rows are numbered as on screen (from 1). Keys after
//! `series=` belong to that data set. Unknown keys and bad values are
//! skipped, so a hand-edited or newer file still opens. Other programs (Excel,
//! LibreOffice) show these rows as text at the bottom, and keep them.
//! No GUI code.

use crate::formula::{self, CellRef};
use crate::plot::{ErrSpec, FitModel, PlotSpec, Series, Style, MAX_SERIES};

/// Every saved line starts with this (after optional spaces).
pub const PREFIX: &str = "#carcara";

/// Is this row (its fields) a graph instruction? Only column A may hold text.
pub fn is_graph_row(fields: &[String]) -> bool {
    fields.first().is_some_and(|f| f.trim_start().starts_with(PREFIX)) && fields[1..].iter().all(|f| f.trim().is_empty())
}

fn col_letters(c: usize) -> String {
    formula::col_name(c)
}

fn parse_col(s: &str) -> Option<usize> {
    let s = s.trim();
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    CellRef::parse(&format!("{}1", s)).map(|r| r.col).filter(|&c| c < crate::COLS)
}

fn err_text(e: ErrSpec) -> Option<String> {
    match e {
        ErrSpec::None => None,
        ErrSpec::Const(v) => Some(format!("{}", v)),
        ErrSpec::Column(c) => Some(col_letters(c)),
    }
}

fn parse_err(s: &str) -> Option<ErrSpec> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") {
        return Some(ErrSpec::None);
    }
    if let Ok(v) = s.parse::<f64>() {
        return (v.is_finite() && v >= 0.0).then_some(ErrSpec::Const(v));
    }
    parse_col(s).map(ErrSpec::Column)
}

fn style_text(s: Style) -> &'static str {
    match s {
        Style::Points => "points",
        Style::Lines => "lines",
        Style::LinesPoints => "lines+points",
    }
}

/// Text kept on one line (titles can't hold line breaks).
fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

fn yes_no(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

/// The instruction lines for these graphs (`open`: is the window shown).
pub fn to_lines(graphs: &[(PlotSpec, bool)]) -> Vec<String> {
    let mut out = Vec::new();
    // "#carcara key=value", or just "#carcara key" when there is no value
    let mut put = |k: &str, v: &str| out.push(if v.is_empty() { format!("{} {}", PREFIX, k) } else { format!("{} {}={}", PREFIX, k, v) });
    for (g, open) in graphs {
        put("graph", "");
        put("open", yes_no(*open));
        put("title", &one_line(&g.title));
        put("x_label", &one_line(&g.x_label));
        put("y_label", &one_line(&g.y_label));
        put("x_log", yes_no(g.x_log));
        put("y_log", yes_no(g.y_log));
        for (k, v) in [("x_min", g.x_min), ("x_max", g.x_max), ("y_min", g.y_min), ("y_max", g.y_max)] {
            if let Some(v) = v {
                put(k, &format!("{}", v));
            }
        }
        for s in &g.series {
            put("series", &one_line(&s.name));
            put("x", &col_letters(s.x_col));
            put("y", &col_letters(s.y_col));
            if let Some(e) = err_text(s.ex) {
                put("sigma_x", &e);
            }
            if let Some(e) = err_text(s.ey) {
                put("sigma_y", &e);
            }
            put("rows", &format!("{}-{}", s.row_from + 1, s.row_to + 1));
            put("style", style_text(s.style));
            put("color", &(s.mark + 1).to_string());
            match &s.fit {
                None => {}
                Some(FitModel::Linear) => put("fit", "line"),
                Some(FitModel::Function { expr, init }) => {
                    put("fit", "function");
                    put("function", &one_line(expr));
                    for (n, v) in init {
                        put(&format!("initial {}", n), &format!("{}", v));
                    }
                }
            }
        }
        put("end", "");
    }
    out
}

fn new_series() -> Series {
    Series {
        name: String::new(),
        x_col: usize::MAX, // must be given
        y_col: usize::MAX,
        ex: ErrSpec::None,
        ey: ErrSpec::None,
        style: Style::Points,
        fit: None,
        row_from: 0,
        row_to: 0,
        mark: usize::MAX, // first free colour if not given
    }
}

/// Graphs read back from instruction lines (the text of column A). Data sets
/// without valid x and y columns are dropped; a graph left with none is kept
/// empty (its window can get data sets again).
pub fn from_lines(lines: &[String]) -> Vec<(PlotSpec, bool)> {
    let mut graphs: Vec<(PlotSpec, bool)> = Vec::new();
    let mut cur: Option<(PlotSpec, bool)> = None;
    let mut fit_kind: Option<String> = None;

    fn finish_series(g: &mut PlotSpec, fit_kind: &mut Option<String>) {
        let Some(s) = g.series.last_mut() else { return };
        match fit_kind.take().as_deref() {
            Some("line") => s.fit = Some(FitModel::Linear),
            Some("function") => {
                // set already if there was a function=; otherwise no fit
            }
            _ => s.fit = None,
        }
        if matches!(&s.fit, Some(FitModel::Function { expr, .. }) if expr.trim().is_empty()) {
            s.fit = None;
        }
        if s.x_col == usize::MAX || s.y_col == usize::MAX {
            g.series.pop();
        }
    }

    fn finish_graph(mut g: PlotSpec, open: bool, fit_kind: &mut Option<String>, out: &mut Vec<(PlotSpec, bool)>) {
        finish_series(&mut g, fit_kind);
        g.series.truncate(MAX_SERIES);
        // colours: keep valid distinct ones, give the rest the first free
        let mut used = [false; MAX_SERIES];
        for s in g.series.iter_mut() {
            if s.mark < MAX_SERIES && !used[s.mark] {
                used[s.mark] = true;
            } else {
                s.mark = usize::MAX;
            }
        }
        for s in g.series.iter_mut().filter(|s| s.mark == usize::MAX) {
            let m = (0..MAX_SERIES).find(|&k| !used[k]).unwrap_or(0);
            used[m] = true;
            s.mark = m;
        }
        // limits that make no sense fall back to automatic
        for (lo, hi, log) in [(&mut g.x_min, &mut g.x_max, g.x_log), (&mut g.y_min, &mut g.y_max, g.y_log)] {
            if log {
                lo.take_if(|v| *v <= 0.0);
                hi.take_if(|v| *v <= 0.0);
            }
            if let (Some(a), Some(b)) = (*lo, *hi) {
                if a >= b {
                    *lo = None;
                    *hi = None;
                }
            }
        }
        out.push((g, open));
    }

    for line in lines {
        let Some(rest) = line.trim_start().strip_prefix(PREFIX) else { continue };
        let rest = rest.trim();
        let (key, val) = match rest.split_once('=') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (rest, ""),
        };
        match key {
            "graph" => {
                if let Some((g, o)) = cur.take() {
                    finish_graph(g, o, &mut fit_kind, &mut graphs);
                }
                cur = Some((PlotSpec::default(), true));
                continue;
            }
            "end" => {
                if let Some((g, o)) = cur.take() {
                    finish_graph(g, o, &mut fit_kind, &mut graphs);
                }
                continue;
            }
            _ => {}
        }
        let Some((g, open)) = cur.as_mut() else { continue };
        let yes = || matches!(val.to_ascii_lowercase().as_str(), "yes" | "true" | "1");
        let num = || val.parse::<f64>().ok().filter(|v| v.is_finite());
        if key == "series" {
            finish_series(g, &mut fit_kind);
            let mut s = new_series();
            s.name = val.to_string();
            g.series.push(s);
            continue;
        }
        match (g.series.last_mut(), key) {
            (None, "open") => *open = yes(),
            (None, "title") => g.title = val.to_string(),
            (None, "x_label") => g.x_label = val.to_string(),
            (None, "y_label") => g.y_label = val.to_string(),
            (None, "x_log") => g.x_log = yes(),
            (None, "y_log") => g.y_log = yes(),
            (None, "x_min") => g.x_min = num(),
            (None, "x_max") => g.x_max = num(),
            (None, "y_min") => g.y_min = num(),
            (None, "y_max") => g.y_max = num(),
            (Some(s), "x") => s.x_col = parse_col(val).unwrap_or(usize::MAX),
            (Some(s), "y") => s.y_col = parse_col(val).unwrap_or(usize::MAX),
            (Some(s), "sigma_x") => s.ex = parse_err(val).unwrap_or(ErrSpec::None),
            (Some(s), "sigma_y") => s.ey = parse_err(val).unwrap_or(ErrSpec::None),
            (Some(s), "rows") => {
                let r = val.split_once('-').and_then(|(a, b)| Some((a.trim().parse::<usize>().ok()?, b.trim().parse::<usize>().ok()?)));
                if let Some((a, b)) = r.filter(|(a, b)| *a >= 1 && a <= b) {
                    s.row_from = a - 1;
                    s.row_to = b - 1;
                }
            }
            (Some(s), "style") => {
                s.style = match val {
                    "lines" => Style::Lines,
                    "lines+points" => Style::LinesPoints,
                    _ => Style::Points,
                }
            }
            (Some(s), "color") => {
                if let Ok(c) = val.parse::<usize>() {
                    s.mark = c.wrapping_sub(1);
                }
            }
            (Some(_), "fit") => fit_kind = Some(val.to_ascii_lowercase()),
            (Some(s), "function") => s.fit = Some(FitModel::Function { expr: val.to_string(), init: Vec::new() }),
            (Some(s), k) if k.starts_with("initial ") => {
                let name = k["initial ".len()..].trim();
                if let (Some(FitModel::Function { init, .. }), Some(v)) = (&mut s.fit, num()) {
                    if !name.is_empty() {
                        init.retain(|(n, _)| n != name);
                        init.push((name.to_string(), v));
                    }
                }
            }
            _ => {} // unknown or misplaced: ignored
        }
    }
    if let Some((g, o)) = cur.take() {
        finish_graph(g, o, &mut fit_kind, &mut graphs); // no "end": keep what was read
    }
    graphs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<(PlotSpec, bool)> {
        let s1 = Series {
            name: "V (V); decay".into(),
            x_col: 0,
            y_col: 1,
            ex: ErrSpec::Const(0.05),
            ey: ErrSpec::Column(2),
            style: Style::LinesPoints,
            fit: Some(FitModel::Function { expr: "A*exp(-x/tau) + c".into(), init: vec![("A".into(), 10.0), ("tau".into(), 2.5e-3), ("c".into(), -0.1)] }),
            row_from: 1,
            row_to: 8,
            mark: 3,
        };
        let s2 = Series { name: "second".into(), x_col: 27, y_col: 3, ex: ErrSpec::None, ey: ErrSpec::None, style: Style::Points, fit: Some(FitModel::Linear), row_from: 0, row_to: 99, mark: 0 };
        let g1 = PlotSpec {
            series: vec![s1, s2],
            title: "Decaimento = test, with \"quotes\"".into(),
            x_label: "t (s)".into(),
            y_label: "V (V)".into(),
            x_log: false,
            y_log: true,
            x_min: Some(0.0),
            x_max: None,
            y_min: Some(0.1),
            y_max: Some(20.0),
        };
        let g2 = PlotSpec::default(); // a graph with no data sets
        vec![(g1, true), (g2, false)]
    }

    #[test]
    fn round_trip() {
        let g = sample();
        let lines = to_lines(&g);
        assert_eq!(lines[0], "#carcara graph");
        assert_eq!(lines.last().unwrap(), "#carcara end");
        assert!(lines.contains(&"#carcara x=AB".to_string()));
        assert!(lines.contains(&"#carcara initial tau=0.0025".to_string()));
        assert_eq!(from_lines(&lines), g);
    }

    #[test]
    fn through_the_csv_file() {
        // the lines survive being saved in and read from a CSV, as one cell each
        let mut sheet = crate::sheet::Sheet::new();
        sheet.load_text("t,V,sV\n0,10.2,0.3\n1,6.0,0.2\n");
        let csv = sheet.to_csv_with(&to_lines(&sample()));
        let mut back = crate::sheet::Sheet::new();
        let (_, lines) = back.load_text_with_graphs(&csv);
        assert_eq!(from_lines(&lines), sample());
        assert_eq!(back.to_csv(), sheet.to_csv()); // and they are not cells
        // also from a semicolon file as Brazilian Excel would save it
        let excel = "t;V\r\n0;1,5\r\n;\r\n\"#carcara graph\";\r\n#carcara series=V;\r\n#carcara x=A;\r\n#carcara y=B;\r\n#carcara end;\r\n";
        let mut s = crate::sheet::Sheet::new();
        let (n, lines) = s.load_text_with_graphs(excel);
        assert_eq!(n, 1);
        let g = from_lines(&lines);
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].0.series[0].x_col, g[0].0.series[0].y_col), (0, 1));
        assert_eq!(s.extent(), (2, 2));
    }

    #[test]
    fn tolerant_reading() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // hand-written: spaces, unknown keys, bad values, no "end"
        let g = from_lines(&l(&[
            "  #carcara graph",
            "#carcara  title = My graph ",
            "#carcara colour_scheme=dark",
            "#carcara x_min = abc",
            "#carcara series = a",
            "#carcara x = A",
            "#carcara y = 7",
            "#carcara series = b",
            "#carcara x = A",
            "#carcara y = c",
            "#carcara sigma_y = -1",
            "#carcara color = 99",
            "#carcara fit = function",
        ]));
        assert_eq!(g.len(), 1);
        let (p, open) = &g[0];
        assert!(*open);
        assert_eq!(p.title, "My graph");
        assert_eq!(p.x_min, None);
        assert_eq!(p.series.len(), 1); // "a" had no valid y column
        let s = &p.series[0];
        assert_eq!((s.name.as_str(), s.y_col, s.ey, s.mark, &s.fit), ("b", 2, ErrSpec::None, 0, &None));
        // limits that make no sense are dropped
        let g = from_lines(&l(&["#carcara graph", "#carcara y_log=yes", "#carcara y_min=-1", "#carcara x_min=5", "#carcara x_max=2", "#carcara end"]));
        assert_eq!((g[0].0.y_min, g[0].0.x_min, g[0].0.x_max), (None, None, None));
        // lines outside graph/end are ignored
        assert!(from_lines(&l(&["#carcara title=x", "#carcara end"])).is_empty());
    }

    #[test]
    fn graph_rows() {
        let f = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(is_graph_row(&f(&["#carcara x=A"])));
        assert!(is_graph_row(&f(&["  #carcara end", "", " "])));
        assert!(!is_graph_row(&f(&["#carcara x=A", "5"])));
        assert!(!is_graph_row(&f(&["", "#carcara x=A"])));
        assert!(!is_graph_row(&f(&["carcara x=A"])));
    }
}
