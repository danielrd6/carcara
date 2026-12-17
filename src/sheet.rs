//! The spreadsheet model: cell storage, recalculation and CSV I/O.
//! Independent of the GUI so it can be tested on its own and reused by the
//! plotting and regression modules later.

use crate::formula::{self, CellRef, CellSource, ErrKind, Expr, Value};
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone)]
pub struct Cell {
    /// Exactly what the user typed (e.g. "=A1*2" or "3,14").
    pub input: String,
    /// Parsed formula, if the input starts with '='. Err holds the parse message.
    pub formula: Option<Result<Expr, formula::ParseError>>,
    pub value: Value,
}

#[derive(Default)]
pub struct Sheet {
    cells: HashMap<CellRef, Cell>,
}

impl CellSource for Sheet {
    fn value(&self, r: CellRef) -> Value {
        self.cells.get(&r).map(|c| c.value.clone()).unwrap_or(Value::Empty)
    }

    fn range_values(&self, tl: CellRef, br: CellRef) -> Vec<Value> {
        let mut refs = self.refs_in(tl, br);
        refs.sort();
        refs.into_iter().map(|r| self.cells[&r].value.clone()).collect()
    }
}

/// Turn plain (non-formula) input into a value.
fn literal(input: &str) -> Value {
    let t = input.trim();
    if t.is_empty() {
        Value::Empty
    } else if let Some(x) = formula::parse_number(t) {
        Value::Number(x)
    } else if let Some(s) = t.strip_prefix('\'') {
        Value::Text(s.to_string()) // leading ' forces text, as in Excel
    } else {
        Value::Text(input.to_string())
    }
}

impl Sheet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn input(&self, r: CellRef) -> &str {
        self.cells.get(&r).map(|c| c.input.as_str()).unwrap_or("")
    }

    pub fn get(&self, r: CellRef) -> Value {
        CellSource::value(self, r)
    }

    /// Bottom-right corner of the used area (exclusive), i.e. (rows, cols).
    pub fn extent(&self) -> (usize, usize) {
        self.cells.keys().fold((0, 0), |(r, c), k| (r.max(k.row + 1), c.max(k.col + 1)))
    }

    /// Set a cell's content and recalculate. Empty input clears the cell.
    #[allow(dead_code)]
    pub fn set(&mut self, r: CellRef, input: &str) {
        self.set_no_recalc(r, input);
        self.recalc();
    }

    /// Set many cells at once (paste, file load) with a single recalculation.
    pub fn set_many<I: IntoIterator<Item = (CellRef, String)>>(&mut self, items: I) {
        for (r, s) in items {
            self.set_no_recalc(r, &s);
        }
        self.recalc();
    }

    fn set_no_recalc(&mut self, r: CellRef, input: &str) {
        if input.trim().is_empty() {
            self.cells.remove(&r);
            return;
        }
        let formula = input.strip_prefix('=').map(formula::parse);
        let value = match &formula {
            None => literal(input),
            Some(Err(_)) => Value::Error(ErrKind::Parse),
            Some(Ok(_)) => Value::Empty, // filled in by recalc
        };
        self.cells.insert(r, Cell { input: input.to_string(), formula, value });
    }

    pub fn clear(&mut self) {
        self.cells.clear();
    }

    /// Error message for a cell whose formula failed to parse.
    pub fn parse_error(&self, r: CellRef) -> Option<&formula::ParseError> {
        match self.cells.get(&r)?.formula.as_ref()? {
            Err(m) => Some(m),
            Ok(_) => None,
        }
    }

    fn refs_in(&self, tl: CellRef, br: CellRef) -> Vec<CellRef> {
        let area = (br.row - tl.row + 1) * (br.col - tl.col + 1);
        let inside = |k: &CellRef| k.row >= tl.row && k.row <= br.row && k.col >= tl.col && k.col <= br.col;
        if area > self.cells.len() {
            self.cells.keys().filter(|k| inside(k)).copied().collect()
        } else {
            let mut v = Vec::new();
            for row in tl.row..=br.row {
                for col in tl.col..=br.col {
                    let k = CellRef::new(row, col);
                    if self.cells.contains_key(&k) {
                        v.push(k);
                    }
                }
            }
            v
        }
    }

    /// Recalculate every formula in dependency order (Kahn's topological sort).
    /// No recursion, so long chains (A2=A1+1 filled down 100k rows) are safe.
    /// Formulas left over after the sort are part of, or depend on, a cycle.
    pub fn recalc(&mut self) {
        let formulas: Vec<CellRef> = self
            .cells
            .iter()
            .filter(|(_, c)| matches!(c.formula, Some(Ok(_))))
            .map(|(k, _)| *k)
            .collect();

        let mut indeg: HashMap<CellRef, usize> = formulas.iter().map(|k| (*k, 0)).collect();
        let mut users: HashMap<CellRef, Vec<CellRef>> = HashMap::new();
        let mut rects = Vec::new();
        for f in &formulas {
            rects.clear();
            if let Some(Ok(e)) = &self.cells[f].formula {
                e.deps(&mut rects);
            }
            for &(tl, br) in &rects {
                for d in self.refs_in(tl, br) {
                    if indeg.contains_key(&d) {
                        *indeg.get_mut(f).unwrap() += 1;
                        users.entry(d).or_default().push(*f);
                    }
                }
            }
        }

        let mut queue: VecDeque<CellRef> = indeg.iter().filter(|(_, n)| **n == 0).map(|(k, _)| *k).collect();
        let mut done = 0;
        while let Some(k) = queue.pop_front() {
            done += 1;
            let v = match &self.cells[&k].formula {
                Some(Ok(e)) => formula::eval(e, self),
                _ => unreachable!(),
            };
            self.cells.get_mut(&k).unwrap().value = v;
            if let Some(us) = users.get(&k) {
                for u in us {
                    let n = indeg.get_mut(u).unwrap();
                    *n -= 1;
                    if *n == 0 {
                        queue.push_back(*u);
                    }
                }
            }
        }
        if done < formulas.len() {
            for (k, n) in &indeg {
                if *n > 0 {
                    self.cells.get_mut(k).unwrap().value = Value::Error(ErrKind::Circ);
                }
            }
        }
    }

    // ------------------------------------------------------------ text I/O

    /// Rectangle of inputs as tab-separated text (for the clipboard), the
    /// format Excel and LibreOffice use. A cell holding a tab or a line
    /// break, or starting with a quote mark, is put in quotes (as Excel does)
    /// so that pasting gives it back unchanged.
    pub fn to_tsv(&self, tl: CellRef, br: CellRef) -> String {
        let quote = |v: &str| -> String {
            if v.contains(['\t', '\n', '\r']) || v.starts_with('"') {
                format!("\"{}\"", v.replace('"', "\"\""))
            } else {
                v.to_string()
            }
        };
        let mut s = String::new();
        for row in tl.row..=br.row {
            let line: Vec<String> = (tl.col..=br.col).map(|c| quote(self.input(CellRef::new(row, c)))).collect();
            s.push_str(&line.join("\t"));
            s.push('\n');
        }
        s
    }

    /// Whole sheet as CSV. Formulas are saved as typed, so they survive a round trip.
    pub fn to_csv(&self) -> String {
        let (rows, cols) = self.extent();
        let mut s = String::new();
        for row in 0..rows {
            let line: Vec<String> = (0..cols).map(|c| csv_quote(self.input(CellRef::new(row, c)))).collect();
            s.push_str(&line.join(","));
            s.push_str("\r\n");
        }
        s
    }

    /// As `to_csv`, with graph instructions below the data: an empty row,
    /// then one row per line, each a single cell in column A.
    pub fn to_csv_with(&self, graph_lines: &[String]) -> String {
        let mut s = self.to_csv();
        if !graph_lines.is_empty() {
            if !s.is_empty() {
                s.push_str("\r\n");
            }
            for l in graph_lines {
                s.push_str(&csv_quote(l));
                s.push_str("\r\n");
            }
        }
        s
    }

    /// Load CSV/TSV text, replacing the sheet.
    ///
    /// Semicolon-separated files are what Brazilian/European Excel writes; in
    /// them a comma can only be a decimal separator, so "0,61" becomes 0.61.
    /// Returns how many such numbers were converted.
    #[allow(dead_code)] // the app uses load_text_with_graphs; tests use this
    pub fn load_text(&mut self, text: &str) -> usize {
        self.load_text_with_graphs(text).0
    }

    /// As `load_text`, but rows holding a graph instruction (`#carcara ...`
    /// alone in column A, see `graphfile`) are taken out and returned
    /// instead of becoming cells. Their rows are left empty, so the rows
    /// below keep their numbers.
    pub fn load_text_with_graphs(&mut self, text: &str) -> (usize, Vec<String>) {
        self.clear();
        let mut rows = parse_delimited(text);
        let mut graph_lines = Vec::new();
        for row in rows.iter_mut() {
            if crate::graphfile::is_graph_row(row) {
                graph_lines.push(row[0].trim().to_string());
                row.clear();
            }
        }
        let mut converted = 0;
        if guess_delimiter(text) == ';' {
            for f in rows.iter_mut().flatten() {
                if formula::looks_like_comma_decimal(f) {
                    *f = f.replace(',', ".");
                    converted += 1;
                }
            }
        }
        let mut items = Vec::new();
        for (i, row) in rows.into_iter().enumerate() {
            for (j, field) in row.into_iter().enumerate() {
                items.push((CellRef::new(i, j), field));
            }
        }
        self.set_many(items);
        (converted, graph_lines)
    }

    /// Paste delimited text with its top-left corner at `at`.
    /// Returns the size (rows, cols) of the pasted block.
    #[allow(dead_code)]
    pub fn paste_text(&mut self, at: CellRef, text: &str) -> (usize, usize) {
        let rows = parse_clipboard(text);
        let h = rows.len();
        let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let mut items = Vec::new();
        for (i, row) in rows.into_iter().enumerate() {
            for (j, field) in row.into_iter().enumerate() {
                items.push((CellRef::new(at.row + i, at.col + j), field));
            }
        }
        self.set_many(items);
        (h, w)
    }
}

/// Work out what pasting `text` onto the selection tl..=br does.
///
/// * If the selection is larger than the copied block and its height and width
///   are whole multiples of the block's, the block is repeated to fill it
///   (a single copied cell fills any selection).
/// * Otherwise the block is pasted once, starting at the selection's top-left.
///
/// `src` is the top-left of the copied block when it came from this sheet:
/// then relative references in formulas move with each destination cell
/// (`$`-locked parts stay). Text from other programs is pasted as is.
///
/// Returns the edits and the bottom-right of the pasted area.
pub fn paste_plan(
    text: &str,
    src: Option<CellRef>,
    tl: CellRef,
    br: CellRef,
    max_cols: usize,
) -> (Vec<(CellRef, String)>, CellRef) {
    let block = parse_clipboard(text);
    let h = block.len();
    let w = block.iter().map(|r| r.len()).max().unwrap_or(0);
    if h == 0 || w == 0 {
        return (Vec::new(), tl);
    }
    let (sel_h, sel_w) = (br.row - tl.row + 1, br.col - tl.col + 1);
    let tile = (sel_h > h || sel_w > w) && sel_h % h == 0 && sel_w % w == 0;
    let (rh, rw) = if tile { (sel_h, sel_w) } else { (h, w) };
    let mut edits = Vec::new();
    for i in 0..rh {
        for j in 0..rw {
            let dest = CellRef::new(tl.row + i, tl.col + j);
            if dest.col >= max_cols {
                continue;
            }
            let (bi, bj) = (i % h, j % w);
            let f = block[bi].get(bj).map(String::as_str).unwrap_or("");
            let v = match src {
                Some(s0) => {
                    // offset from the cell this entry was copied from
                    let dr = dest.row as i64 - (s0.row + bi) as i64;
                    let dc = dest.col as i64 - (s0.col + bj) as i64;
                    formula::shift_refs(f, dr, dc)
                }
                None => f.to_string(),
            };
            edits.push((dest, v));
        }
    }
    let end = CellRef::new(tl.row + rh - 1, (tl.col + rw - 1).min(max_cols - 1));
    (edits, end)
}

fn csv_quote(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r', ';', '\t']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Guess the delimiter from the first line: tab, then ';' (Brazilian Excel CSV), then ','.
fn guess_delimiter(text: &str) -> char {
    // Look only outside quoted fields, so a formula like "=SUM(A1;A2)" doesn't mislead.
    let first: String = text
        .lines()
        .next()
        .unwrap_or("")
        .split('"')
        .step_by(2)
        .collect();
    if first.contains('\t') {
        '\t'
    } else if first.contains(';') {
        ';'
    } else {
        ','
    }
}

/// Parse a file's text, guessing its delimiter (see `guess_delimiter`).
pub fn parse_delimited(text: &str) -> Vec<Vec<String>> {
    parse_with(text, guess_delimiter(text))
}

/// Parse clipboard text. The clipboard is always tab-separated (as Excel and
/// LibreOffice copy), so commas and semicolons inside a cell, e.g. in
/// `=LOG(4, 2)`, never split it.
pub fn parse_clipboard(text: &str) -> Vec<Vec<String>> {
    parse_with(text, '\t')
}

/// Minimal RFC-4180 style parser with quoted fields.
fn parse_with(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == delim {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> CellRef {
        CellRef::parse(s).unwrap()
    }
    fn num(sh: &Sheet, s: &str) -> f64 {
        match sh.get(r(s)) {
            Value::Number(x) => x,
            v => panic!("{} is {:?}", s, v),
        }
    }
    fn eval1(f: &str) -> Value {
        let mut sh = Sheet::new();
        sh.set(r("A1"), f);
        sh.get(r("A1"))
    }

    #[test]
    fn refs() {
        assert_eq!(r("A1"), CellRef::new(0, 0));
        assert_eq!(r("$b$12"), CellRef::new(11, 1));
        assert_eq!(r("AA3"), CellRef::new(2, 26));
        assert_eq!(formula::col_name(27), "AB");
        assert!(CellRef::parse("A0").is_none());
        assert!(CellRef::parse("1A").is_none());
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(eval1("=1+2*3"), Value::Number(7.0));
        assert_eq!(eval1("=(1+2)*3"), Value::Number(9.0));
        assert_eq!(eval1("=-2^2"), Value::Number(-4.0));
        assert_eq!(eval1("=2^3^2"), Value::Number(512.0));
        assert_eq!(eval1("=2^-1"), Value::Number(0.5));
        assert_eq!(eval1("=1.5e-3*1000"), Value::Number(1.5));
        assert_eq!(eval1("=50%"), Value::Number(0.5));
        assert_eq!(eval1("=1/0"), Value::Error(ErrKind::Div0));
        assert_eq!(eval1("=1+"), Value::Error(ErrKind::Parse));
        assert_eq!(formula::parse("SUM(A1"), Err(formula::ParseError::MissingParen));
        assert_eq!(formula::parse("(1+2"), Err(formula::ParseError::MissingParen));
        assert_eq!(eval1("=FOO(1)"), Value::Error(ErrKind::Name));
        assert_eq!(eval1("=\"v = \" & 3"), Value::Text("v = 3".into()));
        assert_eq!(eval1("=IF(2>1; \"yes\"; \"no\")"), Value::Text("yes".into()));
        assert_eq!(eval1("=SQRT(-1)"), Value::Error(ErrKind::Num));
        assert_eq!(eval1("=ROUND(PI(), 2)"), Value::Number(3.14));
    }

    #[test]
    fn literals() {
        assert_eq!(eval1("3.14"), Value::Number(3.14));
        assert_eq!(eval1("3,14"), Value::Text("3,14".into())); // decimal is '.' only
        assert!(formula::looks_like_comma_decimal("3,14"));
        assert!(!formula::looks_like_comma_decimal("a,b"));
        assert!(!formula::looks_like_comma_decimal("1,234.5"));
        assert_eq!(eval1("2.5E3"), Value::Number(2500.0));
        assert_eq!(eval1("'42"), Value::Text("42".into()));
        assert_eq!(eval1("t (s)"), Value::Text("t (s)".into()));
    }

    #[test]
    fn dependencies_and_ranges() {
        let mut sh = Sheet::new();
        sh.set(r("A1"), "1");
        sh.set(r("A2"), "2");
        sh.set(r("A3"), "3");
        sh.set(r("A4"), "x"); // text ignored by SUM
        sh.set(r("B1"), "=SUM(A1:A10)");
        sh.set(r("C1"), "=B1*2");
        assert_eq!(num(&sh, "B1"), 6.0);
        assert_eq!(num(&sh, "C1"), 12.0);
        sh.set(r("A1"), "10");
        assert_eq!(num(&sh, "C1"), 30.0);
        sh.set(r("D1"), "=AVERAGE(A1:A3)");
        assert_eq!(num(&sh, "D1"), 5.0);
        sh.set(r("D2"), "=STDEV(A1:A3)");
        assert!((num(&sh, "D2") - 4.358898943540674).abs() < 1e-12);
        // reverse range order works too
        sh.set(r("D3"), "=SUM(A3:A1)");
        assert_eq!(num(&sh, "D3"), 15.0);
    }

    #[test]
    fn cycles_detected() {
        let mut sh = Sheet::new();
        sh.set(r("A1"), "=B1+1");
        sh.set(r("B1"), "=A1+1");
        sh.set(r("C1"), "=A1");
        sh.set(r("D1"), "=SUM(D1:D2)");
        assert_eq!(sh.get(r("A1")), Value::Error(ErrKind::Circ));
        assert_eq!(sh.get(r("C1")), Value::Error(ErrKind::Circ));
        assert_eq!(sh.get(r("D1")), Value::Error(ErrKind::Circ));
        sh.set(r("B1"), "5"); // break the cycle
        assert_eq!(num(&sh, "C1"), 6.0);
    }

    #[test]
    fn long_chain_no_stack_overflow() {
        let mut sh = Sheet::new();
        let mut items = vec![(CellRef::new(0, 0), "1".to_string())];
        for i in 1..100_000 {
            items.push((CellRef::new(i, 0), format!("=A{}+1", i)));
        }
        sh.set_many(items);
        assert_eq!(num(&sh, "A100000"), 100000.0);
    }

    #[test]
    fn errors_propagate() {
        let mut sh = Sheet::new();
        sh.set(r("A1"), "=1/0");
        sh.set(r("A2"), "=A1+1");
        sh.set(r("A3"), "=SUM(A1:A2)");
        assert_eq!(sh.get(r("A2")), Value::Error(ErrKind::Div0));
        assert_eq!(sh.get(r("A3")), Value::Error(ErrKind::Div0));
    }

    #[test]
    fn csv_round_trip() {
        let mut sh = Sheet::new();
        sh.set(r("A1"), "t (s)");
        sh.set(r("B1"), "x, \"cm\"");
        sh.set(r("A2"), "0.5");
        sh.set(r("B2"), "=SUM(A2;A2)");
        let csv = sh.to_csv();
        let mut sh2 = Sheet::new();
        sh2.load_text(&csv);
        assert_eq!(sh2.input(r("B1")), "x, \"cm\"");
        assert_eq!(num(&sh2, "A2"), 0.5);
        assert_eq!(num(&sh2, "B2"), 1.0);
    }

    #[test]
    fn paste_tsv_and_semicolon_csv() {
        let mut sh = Sheet::new();
        let (h, w) = sh.paste_text(r("B2"), "1\t2\n3\t4\n");
        assert_eq!((h, w), (2, 2));
        assert_eq!(num(&sh, "C3"), 4.0);
        assert_eq!(sh.load_text("a;b\n1,5;2,5\n"), 2);
        assert_eq!(num(&sh, "B2"), 2.5);
        assert_eq!(sh.input(r("B2")), "2.5");
        // in comma- or tab-separated data a comma is never turned into a point
        sh.paste_text(r("A1"), "\"1,5\"\t2\n");
        assert_eq!(sh.get(r("A1")), Value::Text("1,5".into()));
    }

    #[test]
    fn shifting_refs() {
        use formula::shift_refs;
        assert_eq!(shift_refs("=A1*2+$B$1", 1, 0), "=A2*2+$B$1");
        assert_eq!(shift_refs("=SUM(A1:A3)/$C1", 2, 1), "=SUM(B3:B5)/$C3");
        assert_eq!(shift_refs("=LOG10(A1)", 1, 0), "=LOG10(A2)");
        assert_eq!(shift_refs("=\"A1\"&A1", 1, 0), "=\"A1\"&A2");
        assert_eq!(shift_refs("=1E5+A2", -1, 0), "=1E5+A1");
        assert_eq!(shift_refs("=A1", -1, 0), "=#REF!");
        assert_eq!(eval1("=#REF!+1"), Value::Error(ErrKind::Ref));
        assert_eq!(shift_refs("3,5", 1, 0), "3,5");
    }

    #[test]
    fn paste_one_cell_over_range() {
        let get = |e: &[(CellRef, String)], c: &str| e.iter().find(|(k, _)| *k == r(c)).map(|(_, v)| v.clone());
        // C2 = A2*B2 copied, pasted down C3:C6 and across D2:F2
        let (e, end) = paste_plan("=A2*B2\n", Some(r("C2")), r("C3"), r("C6"), 52);
        assert_eq!(e.len(), 4);
        assert_eq!(get(&e, "C3").unwrap(), "=A3*B3");
        assert_eq!(get(&e, "C6").unwrap(), "=A6*B6");
        assert_eq!(end, r("C6"));
        let (e, _) = paste_plan("=A2*B2", Some(r("C2")), r("D2"), r("F2"), 52);
        assert_eq!(get(&e, "F2").unwrap(), "=D2*E2");
        // a 2-D range, with locked parts staying put
        let (e, _) = paste_plan("=A1*$B$1+$C1+D$1", Some(r("E1")), r("F2"), r("G3"), 52);
        assert_eq!(e.len(), 4);
        assert_eq!(get(&e, "G3").unwrap(), "=C3*$B$1+$C3+F$1");
        // text and numbers are simply repeated
        let (e, _) = paste_plan("9.81", Some(r("A1")), r("B1"), r("B3"), 52);
        assert!(e.iter().all(|(_, v)| v == "9.81"));
    }

    #[test]
    fn paste_block_tiles_or_not() {
        let get = |e: &[(CellRef, String)], c: &str| e.iter().find(|(k, _)| *k == r(c)).map(|(_, v)| v.clone());
        // 1x2 block over a 3x2 selection: repeated in every row
        let (e, end) = paste_plan("=A1\t=B1\n", Some(r("C1")), r("C2"), r("D4"), 52);
        assert_eq!(e.len(), 6);
        assert_eq!(get(&e, "D4").unwrap(), "=B4");
        assert_eq!(end, r("D4"));
        // 2x1 block over a 3x1 selection: 3 isn't a multiple of 2, pasted once
        let (e, end) = paste_plan("1\n2\n", None, r("A1"), r("A3"), 52);
        assert_eq!(e.len(), 2);
        assert_eq!(end, r("A2"));
        // a single destination cell: the block is pasted once, whole
        let (e, end) = paste_plan("1\t2\n3\t4\n", None, r("B2"), r("B2"), 52);
        assert_eq!(e.len(), 4);
        assert_eq!(end, r("C3"));
        // external text never has references shifted
        let (e, _) = paste_plan("=A1", None, r("B1"), r("B3"), 52);
        assert!(e.iter().all(|(_, v)| v == "=A1"));
    }

    #[test]
    fn linfit_function() {
        let mut sh = Sheet::new();
        let x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let y = [2.9, 5.2, 6.8, 9.3, 10.9, 13.4];
        let s = [0.2, 0.3, 0.2, 0.4, 0.3, 0.5];
        let mut items = vec![(r("A1"), "x".to_string()), (r("B1"), "y".into()), (r("C1"), "σy".into())];
        for i in 0..6 {
            items.push((CellRef::new(i + 1, 0), x[i].to_string()));
            items.push((CellRef::new(i + 1, 1), y[i].to_string()));
            items.push((CellRef::new(i + 1, 2), s[i].to_string()));
        }
        sh.set_many(items);
        sh.set(r("E1"), "=LINFIT($A$2:$A$7; $B$2:$B$7; $C$2:$C$7; \"b\")");
        sh.set(r("E2"), "=LINFIT(A2:A7, B2:B7, C2:C7, \"q\")");
        sh.set(r("E3"), "=LINFIT(A2:A7; B2:B7; \"q\")"); // no σ: Q doesn't apply
        sh.set(r("E4"), "=LINFIT(A2:A7; B2:B7; 0.3; \"n\")");
        sh.set(r("E5"), "=LINFIT(A2:A7; B2:B6; \"a\")"); // ranges of different sizes
        sh.set(r("E6"), "=LINFIT(A2:A7; B2:B7; \"slope\")");
        assert!((num(&sh, "E1") - 2.033748579).abs() < 1e-8);
        assert!((num(&sh, "E2") - 0.6117207293).abs() < 1e-8);
        assert_eq!(sh.get(r("E3")), Value::Error(ErrKind::Na));
        assert_eq!(num(&sh, "E4"), 6.0);
        assert_eq!(sh.get(r("E5")), Value::Error(ErrKind::Value));
        assert_eq!(sh.get(r("E6")), Value::Error(ErrKind::Name));
        // live: changing data changes the fit; a bad σ gives #NUM!
        sh.set(r("B7"), "=2+2*A7");
        assert!((num(&sh, "E1") - 2.033748579).abs() > 1e-3);
        sh.set(r("C3"), "0");
        assert_eq!(sh.get(r("E1")), Value::Error(ErrKind::Num));
        // a blank row in the middle is simply ignored
        sh.set(r("C3"), "0.3");
        sh.set_many(vec![(r("A4"), String::new()), (r("B4"), String::new()), (r("C4"), String::new())]);
        sh.set(r("E7"), "=LINFIT(A2:A7; B2:B7; C2:C7; \"n\")");
        assert_eq!(num(&sh, "E7"), 5.0);
    }

    #[test]
    fn linfit_with_sigma_x() {
        let mut sh = Sheet::new();
        let y = [2.9, 5.2, 6.8, 9.3, 10.9, 13.4];
        let s = [0.2, 0.3, 0.2, 0.4, 0.3, 0.5];
        let mut items = Vec::new();
        for i in 0..6 {
            items.push((CellRef::new(i + 1, 0), (i + 1).to_string()));
            items.push((CellRef::new(i + 1, 1), y[i].to_string()));
            items.push((CellRef::new(i + 1, 2), s[i].to_string()));
            items.push((CellRef::new(i + 1, 3), "0.1".to_string()));
        }
        sh.set_many(items);
        // reference: York's iteration run separately (scipy.odr agrees to 1e-8)
        sh.set(r("F1"), "=LINFIT(A2:A7; B2:B7; C2:C7; D2:D7; \"b\")");
        sh.set(r("F2"), "=LINFIT(A2:A7; B2:B7; C2:C7; 0.1; \"b\")"); // constant σx, same thing
        sh.set(r("F3"), "=LINFIT(A2:A7; B2:B7; C2:C7; D2:D7; \"sb\")");
        sh.set(r("F4"), "=LINFIT(A2:A7; B2:B7; C2:C7; D2:D7; \"q\")");
        sh.set(r("F5"), "=LINFIT(A2:A7; B2:B7; C2:C7; D2:D7; \"sy\")"); // weighted: #N/A
        sh.set(r("F6"), "=LINFIT(A2:A7; B2:B7; C2:C7; 0; \"b\")"); // σx = 0: the ordinary fit
        sh.set(r("F7"), "=LINFIT(A2:A7; B2:B7; 0; D2:D7; \"b\")"); // σx only
        sh.set(r("F8"), "=LINFIT(A2:A7; B2:B7; 0; 0; \"b\")"); // no σ at all
        sh.set(r("F9"), "=LINFIT(A2:A7; B2:B7; C2:C7; D2:D6; \"b\")"); // σx range too short
        assert!((num(&sh, "F1") - 2.043162289166355).abs() < 1e-9);
        assert!((num(&sh, "F2") - 2.043162289166355).abs() < 1e-9);
        assert!((num(&sh, "F3") - 0.09052666707580631).abs() < 1e-9);
        assert!((num(&sh, "F4") - 0.7758234257695651).abs() < 1e-9);
        assert_eq!(sh.get(r("F5")), Value::Error(ErrKind::Na));
        assert!((num(&sh, "F6") - 2.033748579).abs() < 1e-8);
        assert!((num(&sh, "F7") - 2.066805362921869).abs() < 1e-9);
        assert_eq!(sh.get(r("F8")), Value::Error(ErrKind::Num));
        assert_eq!(sh.get(r("F9")), Value::Error(ErrKind::Value));
        // with σx, a σy of 0 at one point is fine; a negative σx is not
        sh.set(r("C3"), "0");
        assert!(matches!(sh.get(r("F1")), Value::Number(_)));
        sh.set(r("D3"), "-0.1");
        assert_eq!(sh.get(r("F1")), Value::Error(ErrKind::Num));
    }

    /// Every example in docs/functions.md must give the result shown there.
    /// A table row is an example when one cell holds just `=formula` and the
    /// next cell holds the expected display (text in parentheses = no check).
    #[test]
    fn documented_examples() {
        let doc = include_str!("../docs/functions.md");
        let section_sheet = |section: &str| -> Sheet {
            let mut sh = Sheet::new();
            if section.starts_with("Statistics") {
                sh.set_many(
                    [("A1", "t (s)"), ("A2", "2"), ("A3", "4"), ("A4", "4"), ("A5", "6")]
                        .map(|(c, v)| (r(c), v.to_string())),
                );
            } else if section.starts_with("Linear regression") {
                let y = ["2.9", "5.2", "6.8", "9.3", "10.9", "13.4"];
                let s = ["0.2", "0.3", "0.2", "0.4", "0.3", "0.5"];
                let mut items = Vec::new();
                for i in 0..6 {
                    items.push((CellRef::new(i + 1, 0), (i + 1).to_string()));
                    items.push((CellRef::new(i + 1, 1), y[i].to_string()));
                    items.push((CellRef::new(i + 1, 2), s[i].to_string()));
                }
                sh.set_many(items);
            }
            sh
        };
        let mut section = String::new();
        let mut checked = 0;
        for line in doc.lines() {
            if let Some(h) = line.strip_prefix("## ") {
                section = h.to_string();
                continue;
            }
            if !line.starts_with('|') {
                continue;
            }
            // no formula on the page contains '|', so splitting on it is safe
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            for w in cells.windows(2) {
                let (f, expected) = (w[0], w[1]);
                let is_formula = f.starts_with("`=") && f.ends_with('`') && f.matches('`').count() == 2;
                if !is_formula || expected.is_empty() || expected.starts_with('(') {
                    continue;
                }
                let formula = &f[1..f.len() - 1];
                let mut sh = section_sheet(&section);
                let at = r("Z100");
                sh.set(at, formula);
                let got = sh.get(at).display();
                let want = expected.split_whitespace().next().unwrap();
                assert_eq!(got, want, "{} (section {})", formula, section);
                checked += 1;
            }
        }
        assert_eq!(checked, 51, "number of examples checked in docs/functions.md");
    }

    /// Copy → paste must give back exactly what was copied, whatever the
    /// cells contain: argument separators, tabs, line breaks or quotes.
    #[test]
    fn copy_paste_round_trip() {
        let cells = [
            "=LOG(4, 2)",
            "=IF(A1>0; 1; 2)",
            "3,14",
            "a;b;c",
            "two\twords",
            "line 1\nline 2",
            "\"quoted\" text",
            "say \"hi\"",
            "",
        ];
        for (i, c) in cells.iter().enumerate() {
            // one cell at a time, and all of them as a column
            let mut sh = Sheet::new();
            sh.set(r("A1"), c);
            let text = sh.to_tsv(r("A1"), r("A1"));
            // pasted as outside text, so no reference shifting is involved
            let (edits, end) = paste_plan(&text, None, r("C1"), r("C1"), 52);
            assert_eq!(end, r("C1"), "cell {}: {:?} became {:?}", i, c, edits);
            assert_eq!(edits, vec![(r("C1"), c.to_string())], "cell {}", i);
        }
        let mut sh = Sheet::new();
        sh.set_many(cells.iter().enumerate().map(|(i, c)| (CellRef::new(i, 0), c.to_string())));
        sh.set(r("B1"), "=SUM(A1, 2)");
        let n = cells.len() - 1;
        let text = sh.to_tsv(r("A1"), CellRef::new(n, 1));
        let (edits, end) = paste_plan(&text, None, r("D1"), r("D1"), 52);
        assert_eq!(end, CellRef::new(n, 4));
        for (i, c) in cells.iter().enumerate() {
            assert!(edits.contains(&(CellRef::new(i, 3), c.to_string())), "row {}: {:?}", i, c);
        }
        assert!(edits.contains(&(r("E1"), "=SUM(A1, 2)".to_string())));
    }

    #[test]
    fn number_format() {
        assert_eq!(formula::format_number(0.1 + 0.2), "0.3");
        assert_eq!(formula::format_number(1.0 / 3.0), "0.3333333333");
        assert_eq!(formula::format_number(6.02214076e23), "6.02214076E23");
        assert_eq!(formula::format_number(-1.6e-19), "-1.6E-19");
        assert_eq!(formula::format_number(1234567.0), "1234567");
        assert_eq!(formula::format_number_sig(0.5411764706, 4), "0.5412");
        assert_eq!(formula::format_number_sig(123456789.0, 4), "1.235E8");
        assert_eq!(formula::format_number_sig(98765.0, 5), "98765");
    }
    // RANDNORM(mean; σ)
    // 
    #[test]
    fn randnorm() {
        let mut sh = Sheet::new();

        // σ = 0 should always return the mean
        sh.set(r("A1"), "=RANDNORM(10; 0)");
        assert_eq!(num(&sh, "A1"), 10.0);

        // Checking errors
        for (f, e) in [
            ("=RANDNORM(0; -1)", ErrKind::Num),
            ("=RANDNORM(5)", ErrKind::Value),
            ("=RANDNORM(1; 2; 3)", ErrKind::Value),
            ("=RANDNORM(\"x\"; 1)", ErrKind::Value),
        ] {
            sh.set(r("A2"), f);
            assert_eq!(sh.get(r("A2")), Value::Error(e), "{}", f);
        }

        // many draws through the formula engine, as a student would use it
        const N: usize = 10_000;
        let (mu, sigma) = (5.0, 2.0);
        sh.set_many((0..N).map(|i| (CellRef::new(i, 1), "=RANDNORM(5; 2)".to_string())));
        let xs: Vec<f64> = (0..N)
            .map(|i| match sh.get(CellRef::new(i, 1)) {
                Value::Number(v) => v,
                v => panic!("row {}: {:?}", i + 1, v),
            })
            .collect();
        let n = N as f64;
        let mean = xs.iter().sum::<f64>() / n;
        let sd = (xs.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
        let within = xs.iter().filter(|v| (*v - mu).abs() < sigma).count() as f64 / n;
        // standard errors: of the mean σ/√N, of the sd ≈ σ/√(2N),
        // of a proportion p √(p(1−p)/N) with p = 0.6827 for ±1σ
        let p = 0.682_689_492;
        assert!((mean - mu).abs() < 5.0 * sigma / n.sqrt(), "mean {}", mean);
        assert!((sd - sigma).abs() < 5.0 * sigma / (2.0 * n).sqrt(), "sd {}", sd);
        assert!((within - p).abs() < 5.0 * (p * (1.0 - p) / n).sqrt(), "within ±1σ: {}", within);

        // a recalculation draws new values
        let before = num(&sh, "B1");
        sh.recalc();
        assert_ne!(before, num(&sh, "B1"));
    }
}
