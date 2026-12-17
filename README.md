# carcará

A lightweight lab data tool for undergraduate classes: spreadsheet, graphs and
linear regression. Written in Rust with FLTK,
it needs no GPU and has no runtime to install. The release executable is about
1.4 MB and uses about 16 MB of RAM.

## Getting the Windows program

GitHub Actions builds `carcara.exe` on every push (`.github/workflows/build.yml`):

* **Latest build:** open the repository's *Actions* tab, pick the latest run
  of *build*, and download the `carcara-windows-x86_64` artifact (a zip with
  `carcara.exe`). Artifacts need a GitHub login and expire after 90 days.
* **Releases:** pushing a tag such as `v0.1.0` also publishes a GitHub
  Release with `carcara.exe` attached, downloadable by anyone:

  ```
  git tag v0.1.0
  git push origin v0.1.0
  ```

The exe has the Microsoft C runtime linked in, so it runs on a plain Windows 10
install: copy the single file to the lab machines. Being unsigned, it may
trigger a SmartScreen warning ("More info → Run anyway").

## Building it yourself

On Windows 10 or 11:

1. Install Rust from <https://rustup.rs> (the default MSVC toolchain). If the
   installer asks for the *Visual Studio C++ Build Tools*, accept.
2. In this folder, either:

   ```
   cargo build --release --features bundled
   ```

   which downloads prebuilt FLTK libraries (quickest; the exe needs the Visual
   C++ Redistributable, `VCRUNTIME140.dll`, on the machines that run it), or
   the same self-contained build as GitHub Actions, which compiles FLTK from
   source and needs CMake:

   ```
   set RUSTFLAGS=-C target-feature=+crt-static
   cargo build --release --features static-crt
   ```
3. The program is `target\release\carcara.exe`.

On Linux (Debian/Ubuntu), install the X11/Pango development packages listed
in the workflow file, then `cargo build --release`.

On macOS (with Rust and the Xcode command-line tools installed),

```
scripts/make-macos-app.sh
```

builds the program and wraps it as `target/release/carcara.app`, which can be
double-clicked or dragged to Applications.

Run the tests with `cargo test`.

## Using the spreadsheet

On macOS, use ⌘ wherever this table says Ctrl.

| Action | Keys |
|---|---|
| Edit a cell | just type (replaces), or Enter / F2 / double-click (edits) |
| Confirm | Enter (moves down), Tab (moves right), ↑/↓ |
| Cancel editing | Esc |
| Select a range | Shift + arrows, or drag with the mouse |
| Jump to the edge / top-left | Ctrl + arrows / Ctrl+Home |
| Copy, cut, paste | Ctrl+C, Ctrl+X, Ctrl+V (also to/from Excel, LibreOffice, instrument software) |
| Fill down / right | Ctrl+D / Ctrl+R |
| Clear | Delete |
| Undo / redo | Ctrl+Z / Ctrl+Y |
| New, open, save | Ctrl+N, Ctrl+O, Ctrl+S |

**Pasting over a range.** Copy one cell and paste it onto a selected range:
the cell goes into every cell of the range, and relative references follow
each destination. For example, copy `C2` holding `=A2*B2`, select `C3:C50`,
paste, and `C10` gets `=A10*B10`. Pasting across a row works the same way
sideways, and `$` keeps a reference fixed (`=A2*$B$1`). A copied block also
repeats when the selection is a whole multiple of its size (a 1×2 block over a
10×2 selection fills all 10 rows). Otherwise the block is pasted once at the
top-left of the selection. Data copied from other programs is pasted as is.

With several cells selected, the status bar shows their count, sum and mean.
When a formula has an error, the status bar says what is wrong.

### Language
*Idioma / Language* menu: Português (Brasil), English or Español. The choice
is remembered (in `%APPDATA%\carcara\settings.txt`). The default is Brazilian
Portuguese. Function names (SUM, AVERAGE, ...) and error codes stay the same in
every language, so files and formulas are portable.

### Numbers
The decimal separator is always the point, in every language: `3.14`,
`1.5e-3`. Something like `3,14` is kept as text, and the status bar explains
why. Start with `'` to force text, e.g. `'007`.

### Formulas
Start with `=`. Arguments may be separated with `;` or `,`.

```
=A2*2            =(B3-B2)/(A3-A2)       =SUM(A2:A20)
=2^-3            =50%                   ="v = " & C2
=IF(A2>0; SQRT(A2); 0)                  =STDEV(B2:B9)/SQRT(COUNT(B2:B9))
```

* Operators: `+ - * / ^ %`, `&` joins text, comparisons `= <> < > <= >=`.
* `^` binds tighter than a leading minus: `-2^2 = -4`, as in mathematics (Excel gives 4).
* `$` locks a reference when filling or copying: `$A$1`, `$A1`, `A$1`.
* Functions: SUM, AVERAGE, MIN, MAX, COUNT, STDEV, STDEVP, VAR, VARP, SQRT,
  ABS, EXP, LN, LOG10, LOG(x; base), SIN, COS, TAN, ASIN, ACOS, ATAN,
  ATAN2(x; y), PI(), RADIANS, DEGREES, POWER, ROUND(x; digits), INT, MOD,
  SIGN, IF, AND, OR, NOT, LINFIT, RANDNORM. Trigonometric functions use
  radians.
* Errors: `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!`, `#N/A`,
  `#PARSE!` (formula couldn't be read), `#CIRC!` (formula depends on itself).

**[docs/functions.md](docs/functions.md)** describes every function, with
examples, edge cases and error values.

### Graphs
*Gráfico → Novo gráfico...* (Ctrl+G) opens a graph window. With two or more
columns of numbers selected, the graph appears straight away with data sets
guessed from the selection:

| Columns selected | Becomes |
|---|---|
| 2 | X, Y |
| 3 | X, Y, σY |
| 4 | X, σX, Y, σY |
| 5 or more | X, then one data set per remaining column |

With one column or a single cell selected, the dialog for the first data set
opens first (button *Fazer o gráfico*), suggesting the first two columns that
contain numbers.

The window has the graph on the left and the list of data sets on the right
(up to five), each shown with a sample of its marker and line:
* **Adicionar...** opens the data set dialog for a new one, suggesting the
  next column not used yet;
* **Editar...** (or a double click on the list) edits the selected data set;
* **Remover**, and the arrows to change the order (legend order).
A data set keeps its colour and marker when others are removed or moved.

**Data set dialog:** name, X and Y columns, an uncertainty for each axis
(*none*, a *constant* such as the instrument resolution, or a *column* with one
value per point), the rows and the style. The rows are filled
in from the numbers in the chosen columns and follow column changes until you
edit them. Text just above the data (the column header) names the data set
and the axis labels. A summary at the bottom says how many points there are,
and lists rows skipped because of text or errors.
Blank rows are skipped silently. An empty σ cell counts as zero.

**Eixos e títulos...** sets the title, the axis labels, and for each axis the
limits (*mín*, *máx*; blank = automatic, from the data plus a 5% margin) and a
log scale. One limit can be fixed and the other left automatic.

**Style:** each data set has a *Estilo* (style): *Pontos* (points,
the default), *Linhas* (lines) or *Linhas e pontos* (lines and points). Lines
join the points in row order, as in Excel or LibreOffice, so sort the rows by X
if you want a curve from left to right. Error bars are drawn in every style.
With lines only, each data set has its own dash pattern (solid, dashed,
dotted...) so it stays distinguishable when printed in black and white.

**Log scales:** tick *Escala log* for X and/or Y in *Eixos e títulos*
(any combination: log-log or semi-log). On a log axis:
* points with a value ≤ 0 can't be drawn; they are left out and the summary
  lists their rows;
* labels go at powers of ten (every 2nd, 3rd... decade when the range is very
  wide), with small ticks at 2–9 × 10ⁿ. When the range is under about a
  decade and a half, 2 and 5 × 10ⁿ are labelled too;
* an error bar reaching zero or below runs off the edge of the graph, with no
  cap at that end.

**Ajuste... (fits):** the button on the graph window's toolbar opens the fit
dialog. Choose a data set, then *Nenhum* (no fit), *Reta* (straight line
y = a + b·x) or *Função* (a function you type). Switching to another data set
keeps what you set for the previous one; *OK* applies the fits of all of them.

* **Straight line:** the same fit as *Análise → Regressão linear*
  (NR §15.2, analytical; York's method when the data set has σX).
* **Function:** type the right-hand side of y = f(x), using `x` and names of
  your choice for the parameters, with the spreadsheet's operators and
  functions: `A*exp(-x/tau) + c`, `a + b*x + c*x^2`, `A*sin(w*x + phi)`,
  `k*x^n`. Names are case-sensitive and may contain digits (`a1`, `B2` are
  parameters here, not cells); multiplication needs `*`. Up to 6 parameters.
  A field appears for the initial value of each (1 by default). The fit is
  made by the Levenberg–Marquardt method (NR §15.5) from those values, so a
  function with several minima (a sine's frequency, for example) needs
  initial values near the answer.

Both kinds are fitted to the points in the graph: weighted by σY and/or σX when
the data set has them (constant or column), unweighted otherwise, with the
uncertainties then scaled by the scatter of the residuals. The dialog says
which weighting is used and shows the result as you type: each parameter ± its
uncertainty, χ²/ν and Q with σ, or the standard deviation of the residuals
without. Errors in the function, an invalid initial value, too few points, a
function that can't be calculated at some x with the initial values
(`ln(x - c)` below x = c...), redundant parameters (`a*b*x`) or a fit that
doesn't converge are reported there.

**Errors in x (σX):** an error in x moves a point sideways, which on a curve of
slope f′(x) looks like an error f′(x)·σx in y. So with σX each point counts with
its *effective variance* σᵢ² = σyᵢ² + (f′(xᵢ)·σxᵢ)², and the fit minimises
χ² = Σ ((yᵢ − f(xᵢ))/σᵢ)². Since σᵢ depends on the parameters through the slope,
this is done iteratively: for the straight line by York's method (York et al.
2004, NR §15.3), for a function by Levenberg–Marquardt on the residuals with
σᵢ recomputed at every step (f′ taken numerically). Both give the same line
for `a + b*x`. Notes:
* A data set may have σX without σY (y exact). With both, a point may have
  σy = 0 or σx = 0 (e.g. an empty cell), but not both. Without σX, every point
  needs σy > 0, as before.
* χ² with σX can have more than one minimum. The function fit therefore first
  fits without σX, from your initial values, and starts from that result; the
  straight line scans all slopes before refining.
* σX = 0 everywhere gives the same fit as without σX. A fit with σy = 0 where
  the curve is flat fails, with a message: that point would have no σ.

The curve is drawn in the data set's colour, from its smallest to its largest
x (broken where the function can't be calculated, or where y ≤ 0 on a log y
axis). A box in a corner of the graph (the one hiding the fewest points) gives
the function and its parameters, σ rounded to two significant figures and the
value to the same decimal place; with several data sets, each fit is headed by
its name and a sample of its line. If a fit can't be made, the box says why.

Graph windows update live as the sheet changes. Each one also has:
* **Save image...** for PNG or SVG (at the window's size);
* **Print...** using the system print dialog, scaled to fit the page. Choose
  "Microsoft Print to PDF" on Windows to get a PDF;
* **Excluir gráfico** (delete graph), after asking, since it can't be undone.

Closing a graph window doesn't delete the graph: every graph of the file is
listed at the bottom of the *Gráfico* menu ("1: title", or "1: Gráfico 1"
without a title), and choosing it opens the window again. Graphs are saved
with the file (see *Files*), and the ones that were open when the file was
saved open with it.

Markers differ in both colour (colour-blind-safe palette) and shape, so graphs
stay readable when printed in black and white.

### Linear regression
*Análise → Regressão linear...* (Ctrl+L) fits a straight line **y = a + b·x**
by least squares, following Numerical Recipes §15.2 (routine `fit`), or York's
method when x has uncertainties too. The dialog asks for the x and y columns,
the uncertainties in y and in x (each *nenhuma*, *constante* or a column), the
rows, and where to put the results. It is pre-filled from the selection
(2 columns: x, y; 3 columns: x, y, σy; 4 columns: x, σx, y, σy, as for graphs).
A live preview shows N, a ± σa, b ± σb, χ²/ν (and Q), and warns about skipped
rows, problems such as a point without σ, and results that would overwrite
cells.

*Inserir na planilha* writes a 13 × 3 results table (labels in the current
language) whose values are **live formulas**: if the data changes, the results
follow. The table has a and b with their uncertainties, cov(a, b), r(a, b), N,
ν = N − 2, χ², χ²/ν, then Q (with σ) or the estimated σ of y (without σ), and
Pearson's r.

* **With σy:** weights 1/σᵢ²; σa and σb come from the σᵢ; Q = Q(ν/2, χ²/2) is
  the probability of a χ² at least this large if the line and the σ are right.
  A constant σ gives the same a and b as no σ, with σa, σb and χ² from σ.
* **Without σy:** equal weights; as in NR, σa and σb are scaled by
  σ_est = √(χ²/ν), the scatter of the residuals. Q doesn't apply (needs N ≥ 3).
* **With σx (and σy):** each point counts with its effective variance
  σᵢ² = σyᵢ² + b²σxᵢ², and the line minimising χ² = Σ (yᵢ − a − b·xᵢ)²/σᵢ² is
  found by a scan over all slopes and York's iteration (York et al. 2004,
  *Am. J. Phys.* 72, 367; NR §15.3 `fitexy`). σa, σb and cov(a, b) are York's
  (equal to ODR's unscaled covariance); χ² and Q as with σy. With σx only, y is
  taken as exact. Some papers quote York's σa, σb multiplied by √(χ²/ν);
  carcará gives them unscaled, from the σ entered.
* Pearson's r is always computed without weights.

The formulas use the spreadsheet function
`LINFIT(x; y; [σy]; "quantity")`, or `LINFIT(x; y; σy; σx; "quantity")` with
uncertainties in x, which can also be typed directly:

```
=LINFIT($A$2:$A$8; $B$2:$B$8; $C$2:$C$8; "b")    slope, σy from a column
=LINFIT(A2:A8; B2:B8; 0.3; "sb")                 σ of the slope, constant σy
=LINFIT(A2:A8; B2:B8; "a")                       intercept, no σy
=LINFIT(A2:A8; B2:B8; C2:C8; D2:D8; "b")         slope, σy and σx from columns
=LINFIT(A2:A8; B2:B8; 0; 0.05; "b")              slope, y exact, σx = 0.05
```

Quantities: `a`, `b`, `sa`, `sb`, `cov`, `rab`, `chi2`, `chi2r`, `dof`, `n`,
`q`, `sy`, `r`. x, y, σy and σx ranges are paired cell by cell: blank rows are
ignored and rows with text or errors are left out. Without σx, σy must be > 0
for every point used; with σx, each point needs σy > 0 or σx > 0, and no σ may
be negative (otherwise `#NUM!`). See `docs/functions.md` for details.

### Text in cells
Text that doesn't fit runs over into empty cells to its right, as in Excel.

### Files
Files are saved as CSV with the formulas kept, so they reopen as live formulas.
Opening accepts comma-, semicolon- (Brazilian Excel) and tab-separated files,
in UTF-8 or Latin-1. In semicolon-separated files, numbers written with a
decimal comma (`0,61`) are converted to a point on opening, since a comma there
can only be a decimal separator. The status bar reports how many were converted.
Pasted data is never converted.

**Graphs are saved in the same CSV file**, as plain-text instructions below
the data, after an empty row. Each instruction is one row with a single cell
in column A, starting with `#carcara`:

```text
#carcara graph
#carcara open=yes
#carcara title=Descarga RC
#carcara x_label=t (s)
#carcara y_label=V (V)
#carcara x_log=no
#carcara y_log=yes
#carcara series=V (V)
#carcara x=A
#carcara y=B
#carcara sigma_y=C
#carcara rows=2-9
#carcara style=points
#carcara color=1
#carcara fit=function
#carcara function=A*exp(-x/tau)
#carcara initial A=10
#carcara initial tau=2
#carcara end
```

Columns are letters and rows are numbered as on screen. Other keys:
`x_min`, `x_max`, `y_min`, `y_max` (fixed axis limits), `sigma_x`, and for
σ a number (constant) or a column; `style` is `points`, `lines` or
`lines+points`; `fit` is `line` or `function`. Keys are in English in every
language. When reading, rows like these are not put in the sheet, unknown
keys and invalid values are skipped (so a hand-edited file still opens), and
data sets without valid x and y columns are dropped.

Excel and LibreOffice show these rows as text at the bottom of the sheet and
keep them when the file is saved again as CSV, so the graphs survive a trip
through them (as long as the rows aren't deleted or edited there).

Making, changing or deleting a graph counts as an unsaved change (the `*` in
the title, and the question before closing); opening or closing a graph
window doesn't.

## Code layout

* `src/formula.rs`: tokenizer, parser (also for fit functions), evaluator,
  reference shifting. Has no GUI code.
* `src/sheet.rs`: cell storage, recalculation in dependency order (no
  recursion, cycle detection), CSV/clipboard I/O, unit tests.
* `src/i18n.rs`: all user-visible text in pt-BR, en and es, plus the saved language setting.
* `src/plot.rs`: graph model, with no GUI code: data sets, reading points from the
  sheet, axis ranges and ticks, and the fits drawn on graphs (`fit_series`,
  `fit_curve`, `value_pm`).
* `src/graph.rs`: graph window (with the list of data sets), the data set,
  axes-and-titles and fit dialogs, drawing, printing, PNG/SVG export.
* `src/graphfile.rs`: writing graphs as `#carcara` instructions and reading
  them back, with no GUI code (the CSV side is in `sheet.rs`:
  `to_csv_with`, `load_text_with_graphs`).
* `src/nlfit.rs`: fit of a function typed by the user (Levenberg–Marquardt,
  NR §15.5, numerical derivatives; effective variance with σx), with no GUI
  code. The function is parsed by `formula.rs` in its fit mode (`parse_fit`:
  names are variables, not cells). Tests compare against the straight-line
  fit, SciPy's `curve_fit` and, with σx, SciPy's `least_squares`.
* `src/regress.rs`: straight-line fit (NR §15.2; York's method with σx) and
  incomplete gamma Q, with no GUI code. Tests compare against closed-form
  formulas, NumPy/SciPy and York's benchmark data (checked with SciPy's ODR).
* `src/regdialog.rs`: regression dialog and the results table.
* `src/main.rs`: FLTK window, grid drawing, keyboard and mouse handling, undo.

The plotting and regression modules will read data through `Sheet`.
