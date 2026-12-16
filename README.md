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
value per point), the rows, the style and the linear fit. The rows are filled
in from the numbers in the chosen columns and follow column changes until you
edit them. Text just above the data (the column header) names the data set
and the axis labels. A summary at the bottom says how many points there are,
lists rows skipped because of text or errors, and shows the fit's a and b.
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

**Linear fit:** tick *Ajuste linear* in a data set's dialog to draw its straight-line fit
y = a + b·x, in the data set's colour, from its smallest to its largest x. It
is the same fit as *Análise → Regressão linear* (NR §15.2), made from the
points in the graph: weighted by σY when the data set has one (constant or
column), unweighted otherwise; σX is not used. A box in a corner of the graph
(the one hiding the fewest points) gives a ± σa and b ± σb, with σ rounded to
two significant figures and the value to the same decimal place. With several
data sets, each fit in the box is headed by its name and a sample of its line.
If a fit can't be made (too few points, all x equal, or σY ≤ 0 or empty for
some point), the box and the dialog summary say why. On log axes the straight
line is drawn as the curve it becomes.

Graph windows update live as the sheet changes. Each one also has:
* **Save image...** for PNG or SVG (at the window's size);
* **Print...** using the system print dialog, scaled to fit the page. Choose
  "Microsoft Print to PDF" on Windows to get a PDF.

Markers differ in both colour (colour-blind-safe palette) and shape, so graphs
stay readable when printed in black and white.

### Linear regression
*Análise → Regressão linear...* (Ctrl+L) fits a straight line **y = a + b·x**
by least squares, following Numerical Recipes §15.2 (routine `fit`). The dialog
asks for the x and y columns, the uncertainty in y (*nenhuma*, *constante* or a
column), the rows, and where to put the results. It is pre-filled from the
selection (2 columns: x, y; 3 columns: x, y, σy). A live preview shows N, a ± σa,
b ± σb, χ²/ν (and Q), and warns about skipped rows, problems such as σ ≤ 0,
and results that would overwrite cells.

*Inserir na planilha* writes a 13 × 3 results table (labels in the current
language) whose values are **live formulas**: if the data changes, the results
follow. The table has a and b with their uncertainties, cov(a, b), r(a, b), N,
ν = N − 2, χ², χ²/ν, then Q (with σy) or the estimated σ of y (without σy), and
Pearson's r.

* **With σy:** weights 1/σᵢ²; σa and σb come from the σᵢ; Q = Q(ν/2, χ²/2) is
  the probability of a χ² at least this large if the line and the σ are right.
  A constant σ gives the same a and b as no σ, with σa, σb and χ² from σ.
* **Without σy:** equal weights; as in NR, σa and σb are scaled by
  σ_est = √(χ²/ν), the scatter of the residuals. Q doesn't apply (needs N ≥ 3).
* Pearson's r is always computed without weights.

The formulas use the spreadsheet function
`LINFIT(x; y; [σy]; "quantity")`, which can also be typed directly:

```
=LINFIT($A$2:$A$8; $B$2:$B$8; $C$2:$C$8; "b")    slope, σy from a column
=LINFIT(A2:A8; B2:B8; 0.3; "sb")                 σ of the slope, constant σy
=LINFIT(A2:A8; B2:B8; "a")                       intercept, no σy
```

Quantities: `a`, `b`, `sa`, `sb`, `cov`, `rab`, `chi2`, `chi2r`, `dof`, `n`,
`q`, `sy`, `r`. x, y and σy ranges are paired cell by cell: blank rows are
ignored, rows with text or errors are left out, and σy must be > 0 for every
point used (otherwise `#NUM!`).

### Text in cells
Text that doesn't fit runs over into empty cells to its right, as in Excel.

### Files
Files are saved as CSV with the formulas kept, so they reopen as live formulas.
Opening accepts comma-, semicolon- (Brazilian Excel) and tab-separated files,
in UTF-8 or Latin-1. In semicolon-separated files, numbers written with a
decimal comma (`0,61`) are converted to a point on opening, since a comma there
can only be a decimal separator. The status bar reports how many were converted.
Pasted data is never converted.

## Code layout

* `src/formula.rs`: tokenizer, parser, evaluator, reference shifting. Has no GUI code.
* `src/sheet.rs`: cell storage, recalculation in dependency order (no
  recursion, cycle detection), CSV/clipboard I/O, unit tests.
* `src/i18n.rs`: all user-visible text in pt-BR, en and es, plus the saved language setting.
* `src/plot.rs`: graph model, with no GUI code: data sets, reading points from the
  sheet, axis ranges and ticks, and the fits drawn on graphs (`fit_series`,
  `fit_curve`, `value_pm`).
* `src/graph.rs`: graph window (with the list of data sets), the data set and
  axes-and-titles dialogs, drawing, printing, PNG/SVG export.
* `src/regress.rs`: straight-line fit (NR §15.2) and incomplete gamma Q, with
  no GUI code. Tests compare against closed-form formulas and NumPy/SciPy.
* `src/regdialog.rs`: regression dialog and the results table.
* `src/main.rs`: FLTK window, grid drawing, keyboard and mouse handling, undo.

The plotting and regression modules will read data through `Sheet`.
