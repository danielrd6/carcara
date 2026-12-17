//! Formula language: tokenizer, parser and evaluator.
//!
//! Syntax (Excel-like):
//!   =A1*2 + B$3          cell references; $ locks a column/row when filling or copying
//!   =SUM(A1:A10)         ranges
//!   =IF(A1>0; 1; -1)     arguments separated by ';' or ','
//!   =2^-3, =1.5e-3       the decimal separator is always '.' (in formulas and plain numbers)
//!   ="m/s" & A1          text and concatenation
//!
//! Operator precedence, lowest to highest:
//!   comparisons (= <> < > <= >=)  <  &  <  + -  <  * /  <  unary -  <  ^  <  %
//! Note: `^` binds tighter than unary minus, so `-2^2 = -4` (math convention).

use std::fmt;
use rand_distr::{Distribution, Normal};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellRef {
    pub row: usize,
    pub col: usize,
}

impl CellRef {
    pub fn new(row: usize, col: usize) -> Self {
        CellRef { row, col }
    }

    /// Parse "A1", "$B$12", "AA3" (case-insensitive).
    pub fn parse(s: &str) -> Option<CellRef> {
        parse_ref_full(s).map(|(r, _, _)| r)
    }

    pub fn name(&self) -> String {
        format!("{}{}", col_name(self.col), self.row + 1)
    }
}

/// Parse a reference and also report whether column and row are absolute ($).
pub fn parse_ref_full(s: &str) -> Option<(CellRef, bool, bool)> {
        let b = s.as_bytes();
        let mut i = 0;
        let col_abs = i < b.len() && b[i] == b'$';
        if col_abs {
            i += 1;
        }
        let mut col: usize = 0;
        let start = i;
        while i < b.len() && b[i].is_ascii_alphabetic() {
            col = col.checked_mul(26)?.checked_add((b[i].to_ascii_uppercase() - b'A' + 1) as usize)?;
            i += 1;
        }
        if i == start || i - start > 3 {
            return None;
        }
        let row_abs = i < b.len() && b[i] == b'$';
        if row_abs {
            i += 1;
        }
        let rs = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == rs || i != b.len() {
            return None;
        }
        let row: usize = s[rs..].parse().ok()?;
        if row == 0 {
            return None;
        }
        Some((CellRef { row: row - 1, col: col - 1 }, col_abs, row_abs))
}

/// Rewrite a formula as if it were copied `dr` rows down and `dc` columns right:
/// relative references move, `$`-locked parts stay. References pushed off the
/// sheet become #REF!. Non-formula input is returned unchanged.
pub fn shift_refs(input: &str, dr: i64, dc: i64) -> String {
    if !input.starts_with('=') || (dr == 0 && dc == 0) {
        return input.to_string();
    }
    let c: Vec<char> = input.chars().collect();
    let word = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '.' || ch == '$';
    let mut out = String::with_capacity(input.len() + 8);
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch == '"' {
            // copy a text literal verbatim
            out.push(ch);
            i += 1;
            while i < c.len() {
                out.push(c[i]);
                i += 1;
                if c[i - 1] == '"' {
                    if i < c.len() && c[i] == '"' {
                        out.push('"');
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
        } else if (ch.is_alphabetic() || ch == '$') && (i == 0 || !word(c[i - 1])) {
            let st = i;
            while i < c.len() && word(c[i]) {
                i += 1;
            }
            let ident: String = c[st..i].iter().collect();
            let mut j = i;
            while j < c.len() && c[j] == ' ' {
                j += 1;
            }
            let is_call = j < c.len() && c[j] == '(';
            match parse_ref_full(&ident) {
                Some((r, ca, ra)) if !is_call => {
                    let col = if ca { r.col as i64 } else { r.col as i64 + dc };
                    let row = if ra { r.row as i64 } else { r.row as i64 + dr };
                    if col < 0 || row < 0 {
                        out.push_str("#REF!");
                    } else {
                        if ca {
                            out.push('$');
                        }
                        out.push_str(&col_name(col as usize));
                        if ra {
                            out.push('$');
                        }
                        out.push_str(&(row + 1).to_string());
                    }
                }
                _ => out.push_str(&ident),
            }
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

pub fn col_name(mut col: usize) -> String {
    let mut s = Vec::new();
    col += 1;
    while col > 0 {
        let r = (col - 1) % 26;
        s.push(b'A' + r as u8);
        col = (col - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrKind {
    Div0,
    Value,
    Ref,
    Name,
    Num,
    Na,
    Parse,
    Circ,
}

impl fmt::Display for ErrKind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            ErrKind::Div0 => "#DIV/0!",
            ErrKind::Value => "#VALUE!",
            ErrKind::Ref => "#REF!",
            ErrKind::Name => "#NAME?",
            ErrKind::Num => "#NUM!",
            ErrKind::Na => "#N/A",
            ErrKind::Parse => "#PARSE!",
            ErrKind::Circ => "#CIRC!",
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(ErrKind),
}

impl Value {
    pub fn display(&self) -> String {
        match self {
            Value::Empty => String::new(),
            Value::Number(x) => format_number(*x),
            Value::Text(s) => s.clone(),
            Value::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
            Value::Error(e) => e.to_string(),
        }
    }

    fn to_number(&self) -> Result<f64, ErrKind> {
        match self {
            Value::Empty => Ok(0.0),
            Value::Number(x) => Ok(*x),
            Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            Value::Text(s) => parse_number(s).ok_or(ErrKind::Value),
            Value::Error(e) => Err(*e),
        }
    }

    fn to_text(&self) -> Result<String, ErrKind> {
        match self {
            Value::Error(e) => Err(*e),
            v => Ok(v.display()),
        }
    }

    fn to_bool(&self) -> Result<bool, ErrKind> {
        match self {
            Value::Bool(b) => Ok(*b),
            Value::Error(e) => Err(*e),
            Value::Text(s) if s.eq_ignore_ascii_case("true") => Ok(true),
            Value::Text(s) if s.eq_ignore_ascii_case("false") => Ok(false),
            v => Ok(v.to_number()? != 0.0),
        }
    }
}

/// Format a number compactly: up to 10 significant digits, scientific
/// notation for very large or very small magnitudes.
pub fn format_number(x: f64) -> String {
    format_number_sig(x, 10)
}

/// Like `format_number` but with at most `sig` significant digits (1..=15).
pub fn format_number_sig(x: f64, sig: usize) -> String {
    let sig = sig.clamp(1, 15) as i32;
    if x.is_nan() {
        return "#NUM!".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return "0".into();
    }
    let ax = x.abs();
    if (1e-4..1e10).contains(&ax) && ax.log10().floor() as i32 + 1 <= sig.max(4) {
        let digits = (sig - 1 - ax.log10().floor() as i32).clamp(0, 14) as usize;
        let s = format!("{:.*}", digits, x);
        trim_zeros(&s)
    } else {
        let s = format!("{:.*e}", (sig - 1) as usize, x);
        let (m, e) = s.split_once('e').unwrap();
        format!("{}E{}", trim_zeros(m), e)
    }
}

fn trim_zeros(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

/// Parse a number typed by a user as plain cell content.
/// The decimal separator is always '.', e.g. "3.14", "-2", "1.5e-3".
pub fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    // Reject things like "inf"/"nan" that Rust's parser would accept.
    if !t.bytes().all(|c| c.is_ascii_digit() || b"+-.eE".contains(&c)) {
        return None;
    }
    t.parse().ok()
}

/// True for text like "3,14" or "-0,5e-3": a number typed with a decimal
/// comma, which carcará treats as text. Used to warn the user.
pub fn looks_like_comma_decimal(s: &str) -> bool {
    let t = s.trim();
    t.matches(',').count() == 1 && !t.contains('.') && parse_number(&t.replace(',', ".")).is_some()
}

// ---------------------------------------------------------------- tokens

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String), // function name, cell ref, TRUE/FALSE
    Op(&'static str),
    LParen,
    RParen,
    Sep,
    Colon,
    Err(ErrKind),
}

fn tokenize(s: &str) -> Result<Vec<Tok>, ParseError> {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || (ch == '.' && i + 1 < c.len() && c[i + 1].is_ascii_digit()) {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') {
                let mut j = i + 1;
                if j < c.len() && (c[j] == '+' || c[j] == '-') {
                    j += 1;
                }
                if j < c.len() && c[j].is_ascii_digit() {
                    i = j;
                    while i < c.len() && c[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let t: String = c[st..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| ParseError::BadNumber(t.clone()))?));
        } else if ch.is_alphabetic() || ch == '$' || ch == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '$' || c[i] == '_' || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Ident(c[st..i].iter().collect()));
        } else if ch == '#' {
            let st = i;
            i += 1;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '/') {
                i += 1;
            }
            if i < c.len() && (c[i] == '!' || c[i] == '?') {
                i += 1;
            }
            let t: String = c[st..i].iter().collect();
            let k = [ErrKind::Div0, ErrKind::Value, ErrKind::Ref, ErrKind::Name, ErrKind::Num, ErrKind::Na]
                .into_iter()
                .find(|k| k.to_string().eq_ignore_ascii_case(&t))
                .ok_or(ParseError::UnknownName(t.clone()))?;
            out.push(Tok::Err(k));
        } else if ch == '"' {
            i += 1;
            let mut s = String::new();
            loop {
                if i >= c.len() {
                    return Err(ParseError::UnterminatedText);
                }
                if c[i] == '"' {
                    if i + 1 < c.len() && c[i + 1] == '"' {
                        s.push('"');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                s.push(c[i]);
                i += 1;
            }
            out.push(Tok::Str(s));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            let op2 = ["<=", ">=", "<>"].iter().find(|o| **o == two);
            if let Some(o) = op2 {
                out.push(Tok::Op(o));
                i += 2;
                continue;
            }
            let t = match ch {
                '+' => Tok::Op("+"),
                '-' => Tok::Op("-"),
                '*' => Tok::Op("*"),
                '/' => Tok::Op("/"),
                '^' => Tok::Op("^"),
                '&' => Tok::Op("&"),
                '%' => Tok::Op("%"),
                '=' => Tok::Op("="),
                '<' => Tok::Op("<"),
                '>' => Tok::Op(">"),
                '(' => Tok::LParen,
                ')' => Tok::RParen,
                ';' | ',' => Tok::Sep,
                ':' => Tok::Colon,
                _ => return Err(ParseError::BadChar(ch)),
            };
            out.push(t);
            i += 1;
        }
    }
    Ok(out)
}

impl fmt::Display for Tok {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Tok::Num(x) => write!(f, "{}", format_number(*x)),
            Tok::Str(s) => write!(f, "\"{}\"", s),
            Tok::Ident(s) => f.write_str(s),
            Tok::Op(o) => f.write_str(o),
            Tok::LParen => f.write_str("("),
            Tok::RParen => f.write_str(")"),
            Tok::Sep => f.write_str(";"),
            Tok::Colon => f.write_str(":"),
            Tok::Err(k) => write!(f, "{}", k),
        }
    }
}

/// Why a formula could not be read. Turned into a message in the
/// user's language by the i18n module.
#[derive(Debug, Clone, PartialEq)]
pub enum ParseError {
    Empty,
    Incomplete,
    BadNumber(String),
    BadChar(char),
    UnterminatedText,
    Unexpected(String),
    MissingParen,
    ExpectedSep(String),
    BadRange,
    UnknownName(String),
    /// A name used as a function in a fit expression that isn't one, e.g.
    /// `a(x+1)` for `a*(x+1)`.
    UnknownFunction(String),
}

// ---------------------------------------------------------------- AST

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
    Str(String),
    Bool(bool),
    Err(ErrKind),
    Ref(CellRef),
    Range(CellRef, CellRef),
    Neg(Box<Expr>),
    Percent(Box<Expr>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    /// A free name in a fit expression (`x` or a parameter); see `parse_fit`.
    Var(String),
}

impl Expr {
    /// Every cell this expression reads, as (top-left, bottom-right) rectangles.
    pub fn deps(&self, out: &mut Vec<(CellRef, CellRef)>) {
        match self {
            Expr::Ref(r) => out.push((*r, *r)),
            Expr::Range(a, b) => out.push((*a, *b)),
            Expr::Neg(e) | Expr::Percent(e) => e.deps(out),
            Expr::Bin(_, a, b) => {
                a.deps(out);
                b.deps(out);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.deps(out)),
            _ => {}
        }
    }

    /// Free names (`Var`) in order of first appearance, without repeats.
    pub fn vars(&self, out: &mut Vec<String>) {
        match self {
            Expr::Var(n) => {
                if !out.contains(n) {
                    out.push(n.clone());
                }
            }
            Expr::Neg(e) | Expr::Percent(e) => e.vars(out),
            Expr::Bin(_, a, b) => {
                a.vars(out);
                b.vars(out);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.vars(out)),
            _ => {}
        }
    }
}

struct Parser {
    t: Vec<Tok>,
    p: usize,
    /// Fit-expression mode: names are variables, not cell references.
    vars: bool,
}

pub fn parse(src: &str) -> Result<Expr, ParseError> {
    parse_mode(src, false)
}

/// Parse the function of a fit, such as `A*exp(-x/tau) + c`. Every name that
/// isn't a function call (or TRUE/FALSE) is a variable (`Expr::Var`), so
/// names like `a1` or `B2` are parameters here, not cells; there are no cell
/// references or ranges. Function names are checked now, and the ones that
/// make no sense in a fitted function (LINFIT, RANDNORM) are refused.
pub fn parse_fit(src: &str) -> Result<Expr, ParseError> {
    parse_mode(src, true)
}

fn parse_mode(src: &str, vars: bool) -> Result<Expr, ParseError> {
    let mut p = Parser { t: tokenize(src)?, p: 0, vars };
    if p.t.is_empty() {
        return Err(ParseError::Empty);
    }
    let e = p.comparison()?;
    if p.p != p.t.len() {
        return Err(ParseError::Unexpected(p.t[p.p].to_string()));
    }
    Ok(e)
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.p)
    }
    fn peek_op(&self, ops: &[&'static str]) -> Option<&'static str> {
        match self.peek() {
            Some(Tok::Op(o)) if ops.contains(o) => Some(o),
            _ => None,
        }
    }

    fn comparison(&mut self) -> Result<Expr, ParseError> {
        let mut l = self.concat()?;
        while let Some(o) = self.peek_op(&["=", "<>", "<", ">", "<=", ">="]) {
            self.p += 1;
            let r = self.concat()?;
            l = Expr::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn concat(&mut self) -> Result<Expr, ParseError> {
        let mut l = self.additive()?;
        while let Some(o) = self.peek_op(&["&"]) {
            self.p += 1;
            let r = self.additive()?;
            l = Expr::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn additive(&mut self) -> Result<Expr, ParseError> {
        let mut l = self.term()?;
        while let Some(o) = self.peek_op(&["+", "-"]) {
            self.p += 1;
            let r = self.term()?;
            l = Expr::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn term(&mut self) -> Result<Expr, ParseError> {
        let mut l = self.unary()?;
        while let Some(o) = self.peek_op(&["*", "/"]) {
            self.p += 1;
            let r = self.unary()?;
            l = Expr::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn unary(&mut self) -> Result<Expr, ParseError> {
        if let Some(o) = self.peek_op(&["-", "+"]) {
            self.p += 1;
            let e = self.unary()?;
            return Ok(if o == "-" { Expr::Neg(Box::new(e)) } else { e });
        }
        self.power()
    }
    fn power(&mut self) -> Result<Expr, ParseError> {
        let base = self.postfix()?;
        if self.peek_op(&["^"]).is_some() {
            self.p += 1;
            let exp = self.unary()?; // right-assoc, allows 2^-3
            return Ok(Expr::Bin("^", Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }
    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.primary()?;
        while self.peek_op(&["%"]).is_some() {
            self.p += 1;
            e = Expr::Percent(Box::new(e));
        }
        Ok(e)
    }
    fn primary(&mut self) -> Result<Expr, ParseError> {
        let tok = self.peek().cloned().ok_or(ParseError::Incomplete)?;
        self.p += 1;
        match tok {
            Tok::Num(x) => Ok(Expr::Num(x)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Err(k) => Ok(Expr::Err(k)),
            Tok::LParen => {
                let e = self.comparison()?;
                if self.peek() != Some(&Tok::RParen) {
                    return Err(ParseError::MissingParen);
                }
                self.p += 1;
                Ok(e)
            }
            Tok::Ident(name) => {
                if self.peek() == Some(&Tok::LParen) {
                    self.p += 1;
                    let mut args = Vec::new();
                    if self.peek() == Some(&Tok::RParen) {
                        self.p += 1;
                    } else {
                        loop {
                            args.push(self.comparison()?);
                            match self.peek() {
                                Some(Tok::Sep) => self.p += 1,
                                Some(Tok::RParen) => {
                                    self.p += 1;
                                    break;
                                }
                                None => return Err(ParseError::MissingParen),
                                _ => return Err(ParseError::ExpectedSep(name)),
                            }
                        }
                    }
                    let up = name.to_ascii_uppercase();
                    if self.vars && (!FUNCTIONS.contains(&up.as_str()) || up == "LINFIT" || up == "RANDNORM") {
                        return Err(ParseError::UnknownFunction(name));
                    }
                    return Ok(Expr::Call(up, args));
                }
                if self.vars {
                    return Ok(match name.to_ascii_uppercase().as_str() {
                        "TRUE" => Expr::Bool(true),
                        "FALSE" => Expr::Bool(false),
                        _ => Expr::Var(name),
                    });
                }
                if let Some(a) = CellRef::parse(&name) {
                    if self.peek() == Some(&Tok::Colon) {
                        self.p += 1;
                        match self.peek().cloned() {
                            Some(Tok::Ident(n2)) => {
                                let b = CellRef::parse(&n2).ok_or(ParseError::BadRange)?;
                                self.p += 1;
                                let tl = CellRef::new(a.row.min(b.row), a.col.min(b.col));
                                let br = CellRef::new(a.row.max(b.row), a.col.max(b.col));
                                return Ok(Expr::Range(tl, br));
                            }
                            _ => return Err(ParseError::BadRange),
                        }
                    }
                    return Ok(Expr::Ref(a));
                }
                match name.to_ascii_uppercase().as_str() {
                    "TRUE" => Ok(Expr::Bool(true)),
                    "FALSE" => Ok(Expr::Bool(false)),
                    _ => Err(ParseError::UnknownName(name)),
                }
            }
            t => Err(ParseError::Unexpected(t.to_string())),
        }
    }
}

// ---------------------------------------------------------------- LINFIT

/// LINFIT(x; y; [σy; [σx]]; "quantity"): straight-line fit y = a + b·x (see
/// `regress`). x and y are ranges of equal size, paired cell by cell; σy and
/// σx are ranges of the same size or numbers (the same σ for every point).
/// σy may be left out for no uncertainties; with σx, σy = 0 means y exact.
/// Quantity: a, b, sa, sb, cov, rab, chi2, chi2r, dof, n, q, sy, r.
fn linfit(args: &[Expr], src: &dyn CellSource) -> Result<Value, ErrKind> {
    use crate::regress::{self, CollectError, SigmaArg};
    if !(3..=5).contains(&args.len()) {
        return Err(ErrKind::Value);
    }
    let grid = |e: &Expr| -> Result<Vec<Value>, ErrKind> {
        match e {
            Expr::Range(tl, br) => Ok(src.range_grid(*tl, *br)),
            Expr::Ref(r) => Ok(vec![src.value(*r)]),
            _ => Err(ErrKind::Value),
        }
    };
    let xs = grid(&args[0])?;
    let ys = grid(&args[1])?;
    let what = eval_inner(args.last().unwrap(), src)?.to_text()?;
    // a range gives one σ per point; anything else is a constant σ
    let sigma_grid = |e: &Expr| -> Result<Option<Vec<Value>>, ErrKind> {
        match e {
            Expr::Range(..) => Ok(Some(grid(e)?)),
            _ => Ok(None),
        }
    };
    fn sigma_arg<'a>(e: &Expr, g: &'a Option<Vec<Value>>, src: &dyn CellSource) -> Result<SigmaArg<'a>, ErrKind> {
        Ok(match g {
            Some(v) => SigmaArg::Values(v),
            None => SigmaArg::Const(eval_inner(e, src)?.to_number()?),
        })
    }
    let sy_grid = if args.len() >= 4 { sigma_grid(&args[2])? } else { None };
    let sx_grid = if args.len() == 5 { sigma_grid(&args[3])? } else { None };
    let sig = if args.len() >= 4 { sigma_arg(&args[2], &sy_grid, src)? } else { SigmaArg::None };
    let sx = if args.len() == 5 { sigma_arg(&args[3], &sx_grid, src)? } else { SigmaArg::None };
    let data = regress::collect(&xs, &ys, sig, sx).map_err(|e| match e {
        CollectError::Shape => ErrKind::Value,
        CollectError::BadSigma(_) | CollectError::BadConstSigma => ErrKind::Num,
    })?;
    let fit = regress::fit(&data)?;
    num(regress::quantity(&fit, &what)?)
}

// ---------------------------------------------------------------- evaluation

/// Anything that can supply cell values to the evaluator.
pub trait CellSource {
    fn value(&self, r: CellRef) -> Value;
    /// Non-empty cells inside a rectangle, in row-major order.
    fn range_values(&self, tl: CellRef, br: CellRef) -> Vec<Value>;
    /// Value of a free name (`Expr::Var`, fit expressions only).
    fn var(&self, _name: &str) -> Option<f64> {
        None
    }
    /// Every cell of a rectangle, empty ones included, in row-major order,
    /// so that several ranges can be paired position by position.
    fn range_grid(&self, tl: CellRef, br: CellRef) -> Vec<Value> {
        let mut v = Vec::new();
        for r in tl.row..=br.row {
            for c in tl.col..=br.col {
                v.push(self.value(CellRef::new(r, c)));
            }
        }
        v
    }
}

/// Argument after evaluation: either a single value or the contents of a range.
enum Arg {
    One(Value),
    Many(Vec<Value>),
}

pub fn eval(e: &Expr, src: &dyn CellSource) -> Value {
    match eval_inner(e, src) {
        Ok(v) => v,
        Err(k) => Value::Error(k),
    }
}

fn eval_inner(e: &Expr, src: &dyn CellSource) -> Result<Value, ErrKind> {
    Ok(match e {
        Expr::Num(x) => Value::Number(*x),
        Expr::Str(s) => Value::Text(s.clone()),
        Expr::Bool(b) => Value::Bool(*b),
        Expr::Err(k) => return Err(*k),
        Expr::Ref(r) => match src.value(*r) {
            Value::Error(k) => return Err(k),
            v => v,
        },
        Expr::Range(_, _) => return Err(ErrKind::Value), // a range alone is not a value
        Expr::Neg(a) => Value::Number(-eval_inner(a, src)?.to_number()?),
        Expr::Percent(a) => Value::Number(eval_inner(a, src)?.to_number()? / 100.0),
        Expr::Bin(op, a, b) => {
            let va = eval_inner(a, src)?;
            let vb = eval_inner(b, src)?;
            match *op {
                "&" => Value::Text(va.to_text()? + &vb.to_text()?),
                "=" | "<>" | "<" | ">" | "<=" | ">=" => {
                    let ord = compare(&va, &vb);
                    use std::cmp::Ordering::*;
                    Value::Bool(match *op {
                        "=" => ord == Equal,
                        "<>" => ord != Equal,
                        "<" => ord == Less,
                        ">" => ord == Greater,
                        "<=" => ord != Greater,
                        _ => ord != Less,
                    })
                }
                _ => {
                    let x = va.to_number()?;
                    let y = vb.to_number()?;
                    let r = match *op {
                        "+" => x + y,
                        "-" => x - y,
                        "*" => x * y,
                        "/" => {
                            if y == 0.0 {
                                return Err(ErrKind::Div0);
                            }
                            x / y
                        }
                        "^" => x.powf(y),
                        _ => unreachable!(),
                    };
                    num(r)?
                }
            }
        }
        Expr::Call(name, args) => call(name, args, src)?,
        Expr::Var(n) => Value::Number(src.var(n).ok_or(ErrKind::Name)?),
    })
}

fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Value::Text(_), _) => Greater,
        (_, Value::Text(_)) => Less,
        _ => {
            let x = a.to_number().unwrap_or(0.0);
            let y = b.to_number().unwrap_or(0.0);
            x.partial_cmp(&y).unwrap_or(Equal)
        }
    }
}

fn num(x: f64) -> Result<Value, ErrKind> {
    if x.is_finite() {
        Ok(Value::Number(x))
    } else {
        Err(ErrKind::Num)
    }
}

/// Collect numbers from arguments. Inside ranges, text and empty cells are
/// skipped (like Excel); a directly given argument must be numeric.
fn numbers(args: &[Arg]) -> Result<Vec<f64>, ErrKind> {
    let mut v = Vec::new();
    for a in args {
        match a {
            Arg::One(x) => v.push(x.to_number()?),
            Arg::Many(xs) => {
                for x in xs {
                    match x {
                        Value::Number(n) => v.push(*n),
                        Value::Error(e) => return Err(*e),
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(v)
}

pub const FUNCTIONS: &[&str] = &[
    "SUM", "AVERAGE", "MIN", "MAX", "COUNT", "STDEV", "STDEVP", "VAR", "VARP", "SQRT", "ABS",
    "EXP", "LN", "LOG10", "LOG", "SIN", "COS", "TAN", "ASIN", "ACOS", "ATAN", "ATAN2", "PI",
    "RADIANS", "DEGREES", "POWER", "ROUND", "INT", "MOD", "SIGN", "IF", "AND", "OR", "NOT", "LINFIT",
    "RANDNORM",
];

fn call(name: &str, args: &[Expr], src: &dyn CellSource) -> Result<Value, ErrKind> {
    if name == "LINFIT" {
        return linfit(args, src);
    }
    // IF is lazy: only the chosen branch is evaluated.
    if name == "IF" {
        if args.len() < 2 || args.len() > 3 {
            return Err(ErrKind::Value);
        }
        let c = eval_inner(&args[0], src)?.to_bool()?;
        return if c {
            eval_inner(&args[1], src)
        } else if args.len() == 3 {
            eval_inner(&args[2], src)
        } else {
            Ok(Value::Bool(false))
        };
    }

    let mut a = Vec::with_capacity(args.len());
    for e in args {
        a.push(match e {
            Expr::Range(tl, br) => Arg::Many(src.range_values(*tl, *br)),
            _ => Arg::One(eval_inner(e, src)?),
        });
    }
    let n = a.len();
    let arity = |lo: usize, hi: usize| if n < lo || n > hi { Err(ErrKind::Value) } else { Ok(()) };
    let x = |i: usize| -> Result<f64, ErrKind> {
        match &a[i] {
            Arg::One(v) => v.to_number(),
            Arg::Many(_) => Err(ErrKind::Value),
        }
    };
    let f1 = |f: fn(f64) -> f64| -> Result<Value, ErrKind> {
        arity(1, 1)?;
        num(f(x(0)?))
    };

    match name {
        "SUM" => num(numbers(&a)?.iter().sum()),
        "COUNT" => Ok(Value::Number(numbers(&a)?.len() as f64)),
        "AVERAGE" | "MEAN" => {
            let v = numbers(&a)?;
            if v.is_empty() {
                return Err(ErrKind::Div0);
            }
            num(v.iter().sum::<f64>() / v.len() as f64)
        }
        "MIN" | "MAX" => {
            let v = numbers(&a)?;
            if v.is_empty() {
                return Ok(Value::Number(0.0));
            }
            let it = v.iter().copied();
            num(if name == "MIN" { it.fold(f64::INFINITY, f64::min) } else { it.fold(f64::NEG_INFINITY, f64::max) })
        }
        "STDEV" | "STDEVP" | "VAR" | "VARP" => {
            let v = numbers(&a)?;
            let pop = name.ends_with('P');
            let dof = if pop { v.len() as f64 } else { v.len() as f64 - 1.0 };
            if dof <= 0.0 {
                return Err(ErrKind::Div0);
            }
            let m = v.iter().sum::<f64>() / v.len() as f64;
            let var = v.iter().map(|t| (t - m).powi(2)).sum::<f64>() / dof;
            num(if name.starts_with("VAR") { var } else { var.sqrt() })
        }
        "SQRT" => {
            arity(1, 1)?;
            let v = x(0)?;
            if v < 0.0 {
                return Err(ErrKind::Num);
            }
            num(v.sqrt())
        }
        "ABS" => f1(f64::abs),
        "EXP" => f1(f64::exp),
        "LN" => {
            arity(1, 1)?;
            let v = x(0)?;
            if v <= 0.0 {
                return Err(ErrKind::Num);
            }
            num(v.ln())
        }
        "LOG10" => {
            arity(1, 1)?;
            let v = x(0)?;
            if v <= 0.0 {
                return Err(ErrKind::Num);
            }
            num(v.log10())
        }
        "LOG" => {
            arity(1, 2)?;
            let v = x(0)?;
            let b = if n == 2 { x(1)? } else { 10.0 };
            if v <= 0.0 || b <= 0.0 || b == 1.0 {
                return Err(ErrKind::Num);
            }
            num(v.log(b))
        }
        "RANDNORM" => {
            arity(2, 2)?;
            let mean = x(0)?;
            let sd = x(1)?;
            if !(sd >= 0.0) {
                return Err(ErrKind::Num); // σ < 0; written as !(σ >= 0) so NaN is caught too
            }
            let normal = Normal::new(mean, sd).map_err(|_| ErrKind::Num)?;
            num(normal.sample(&mut rand::rng()))
        }
        "SIN" => f1(f64::sin),
        "COS" => f1(f64::cos),
        "TAN" => f1(f64::tan),
        "ASIN" => f1(f64::asin),
        "ACOS" => f1(f64::acos),
        "ATAN" => f1(f64::atan),
        "ATAN2" => {
            // Excel order: ATAN2(x; y)
            arity(2, 2)?;
            num(x(1)?.atan2(x(0)?))
        }
        "PI" => {
            arity(0, 0)?;
            Ok(Value::Number(std::f64::consts::PI))
        }
        "RADIANS" => f1(f64::to_radians),
        "DEGREES" => f1(f64::to_degrees),
        "POWER" => {
            arity(2, 2)?;
            num(x(0)?.powf(x(1)?))
        }
        "ROUND" => {
            arity(1, 2)?;
            let d = if n == 2 { x(1)?.trunc() } else { 0.0 };
            let p = 10f64.powf(d);
            num((x(0)? * p).round() / p)
        }
        "INT" => f1(f64::floor),
        "SIGN" => f1(|v| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 }),
        "MOD" => {
            arity(2, 2)?;
            let d = x(1)?;
            if d == 0.0 {
                return Err(ErrKind::Div0);
            }
            let v = x(0)?;
            num(v - d * (v / d).floor())
        }
        "AND" | "OR" => {
            let mut bools = Vec::new();
            for arg in &a {
                match arg {
                    Arg::One(v) => bools.push(v.to_bool()?),
                    Arg::Many(vs) => {
                        for v in vs {
                            bools.push(v.to_bool()?)
                        }
                    }
                }
            }
            Ok(Value::Bool(if name == "AND" { bools.iter().all(|b| *b) } else { bools.iter().any(|b| *b) }))
        }
        "NOT" => {
            arity(1, 1)?;
            match &a[0] {
                Arg::One(v) => Ok(Value::Bool(!v.to_bool()?)),
                _ => Err(ErrKind::Value),
            }
        }
        _ => Err(ErrKind::Name),
    }
}
