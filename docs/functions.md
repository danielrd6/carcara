# Formula functions

Every function that can be used in a carcará formula, with examples. Function
names are the same in every interface language, and can be typed in upper or
lower case (`sum` works as well as `SUM`).

All examples on this page are checked by the program's tests
(`documented_examples` in `src/sheet.rs`), so they show exactly what carcará
computes.

## Basics

* A formula starts with `=`: `=A1*2`, `=SUM(A1:A10)`.
* The decimal separator is always the point: `3.14`, `1.5e-3`.
* Separate function arguments with `;` or `,`: `=ROUND(A1; 2)` and
  `=ROUND(A1, 2)` are the same.
* A **range** is written `A1:B10` (top-left and bottom-right corners, in any
  order).
* `$` locks a column or row when a formula is filled or copied: `$A$1`, `$A1`,
  `A$1`.
* Text in a formula goes between double quotes: `="v = " & A1`. Write a quote
  inside text as two quotes: `="say ""hi"""`.
* `TRUE` and `FALSE` can be typed as values.

### Operators

From lowest to highest precedence:

| Operator | Meaning | Example | Result |
|---|---|---|---|
| `=` `<>` `<` `>` `<=` `>=` | comparison | `=2>1` | TRUE |
| `&` | join text | `="a" & 1` | a1 |
| `+` `-` | add, subtract | `=1+2*3` | 7 |
| `*` `/` | multiply, divide | `=7/2` | 3.5 |
| `-` (leading) | negative | `=-3` | -3 |
| `^` | power (right to left) | `=2^3^2` | 512 |
| `%` | percent (after a number) | `=50%` | 0.5 |

`^` binds tighter than a leading minus, as in mathematics: `=-2^2` gives
**-4**. (Excel gives 4.) Use parentheses to be explicit: `=(-2)^2` gives 4.

Text comparisons ignore upper/lower case, and any text counts as larger than
any number.

### How arguments are read

* **Ranges** (`A1:A10`) in `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `STDEV`,
  `STDEVP`, `VAR`, `VARP` use only the cells holding numbers. Empty cells and
  text are skipped, so a header row inside the range does no harm.
* **Single values** (`A1`, `3`, `"3"`) must be numbers. Text that reads as a
  number counts as that number. Other text gives `#VALUE!`. An empty cell
  counts as 0, and TRUE/FALSE as 1/0.
* **Errors spread:** if any cell a function uses holds an error, the result is
  that error, so a `#DIV/0!` in the data shows up in its `SUM` too.

## Statistics

| Function | What it gives |
|---|---|
| `SUM(values...)` | Sum. |
| `AVERAGE(values...)` | Mean. `MEAN` is accepted as another name. `#DIV/0!` if there are no numbers. |
| `MIN(values...)`, `MAX(values...)` | Smallest / largest value; 0 if there are no numbers. |
| `COUNT(values...)` | How many numbers there are. |
| `STDEV(values...)` | **Sample** standard deviation, dividing by N − 1. `#DIV/0!` with fewer than 2 numbers. |
| `STDEVP(values...)` | **Population** standard deviation, dividing by N. |
| `VAR(values...)`, `VARP(values...)` | The same as variances (the squares of `STDEV` and `STDEVP`). |

Each takes any mix of ranges and single values: `=SUM(A2:A10; C2; 5)`.

Examples, with A1:A5 holding the header `t (s)` and the numbers 2, 4, 4, 6:

| Formula | Result |
|---|---|
| `=SUM(A1:A5)` | 16 |
| `=AVERAGE(A1:A5)` | 4 |
| `=COUNT(A1:A5)` | 4 |
| `=MIN(A1:A5; 3)` | 2 |
| `=STDEV(A1:A5)` | 1.632993162 |
| `=STDEVP(A1:A5)` | 1.414213562 |
| `=STDEV(A2:A5)/SQRT(COUNT(A2:A5))` | 0.8164965809 (standard error of the mean) |

## Random numbers

| Function | What it gives |
|---|---|
| `RANDNORM(mean; σ)` | A random number from a normal (Gaussian) distribution with that mean and standard deviation. σ = 0 gives the mean itself; a negative σ gives `#NUM!`. |

Every `RANDNORM` cell draws a **new value whenever the sheet is recalculated**,
that is, after any edit anywhere in the sheet, and graphs of those cells move
with it. (Excel's random functions behave the same way.) There is no way yet to
freeze a set of drawn values as plain numbers.

| Formula | Result |
|---|---|
| `=RANDNORM(10; 0)` | 10 |
| `=RANDNORM(0; -1)` | #NUM! |
| `=RANDNORM(9.81; 0.05)` | (a different value each time, around 9.81) |
| `=2 + 3*A2 + RANDNORM(0; 0.5)` | (a point near the line y = 2 + 3x, with noise of σ = 0.5) |

The last example is a quick way to make **simulated data**: fill it down a
column next to a column of x values, then try `LINFIT` or a graph on it and
compare the fitted a and b with the true 2 and 3. With 20 points, each of a
and b lands within one σ of its true value about two times in three, but both
at once only a little more than half the time.

## Arithmetic

| Function | What it gives | Example | Result |
|---|---|---|---|
| `ABS(x)` | Absolute value. | `=ABS(-2.5)` | 2.5 |
| `SQRT(x)` | Square root. `#NUM!` if x < 0. | `=SQRT(16)` | 4 |
| `POWER(x; y)` | x to the power y, same as `x^y`. `#NUM!` for a negative x with a fractional y. | `=POWER(2; 10)` | 1024 |
| `EXP(x)` | e to the power x. | `=EXP(1)` | 2.718281828 |
| `LN(x)` | Natural logarithm. `#NUM!` if x ≤ 0. | `=LN(EXP(2))` | 2 |
| `LOG10(x)` | Base-10 logarithm. `#NUM!` if x ≤ 0. | `=LOG10(1000)` | 3 |
| `LOG(x; [base])` | Logarithm in any base; base 10 if left out. | `=LOG(8; 2)` | 3 |
| `ROUND(x; [digits])` | Rounds to `digits` decimals (0 if left out), halves away from zero. Negative `digits` round to tens, hundreds... | `=ROUND(2.5)` | 3 |
| | | `=ROUND(-3.14159; 2)` | -3.14 |
| | | `=ROUND(1234; -2)` | 1200 |
| `INT(x)` | Rounds **down** to a whole number (towards −∞). | `=INT(2.7)` | 2 |
| | | `=INT(-2.5)` | -3 |
| `MOD(x; d)` | Remainder of x / d, with the **sign of d**. `#DIV/0!` if d = 0. | `=MOD(7; 3)` | 1 |
| | | `=MOD(-7; 3)` | 2 |
| `SIGN(x)` | 1, 0 or −1. | `=SIGN(-0.2)` | -1 |
| `PI()` | π. Needs the empty parentheses. | `=PI()` | 3.141592654 |

## Trigonometry

Angles are in **radians**. Convert degrees with `RADIANS` and back with
`DEGREES`.

| Function | What it gives | Example | Result |
|---|---|---|---|
| `SIN(x)`, `COS(x)`, `TAN(x)` | Sine, cosine, tangent. | `=SIN(RADIANS(30))` | 0.5 |
| `ASIN(x)`, `ACOS(x)` | Inverse sine / cosine, in radians. `#NUM!` outside −1…1. | `=DEGREES(ACOS(0))` | 90 |
| `ATAN(x)` | Inverse tangent, between −π/2 and π/2. | `=DEGREES(ATAN(1))` | 45 |
| `ATAN2(x; y)` | Angle of the point (x, y), between −π and π, so it tells the quadrants apart. | `=DEGREES(ATAN2(-1; 1))` | 135 |
| `RADIANS(deg)` | Degrees to radians. | `=RADIANS(180)` | 3.141592654 |
| `DEGREES(rad)` | Radians to degrees. | `=DEGREES(PI()/2)` | 90 |

**Careful with `ATAN2`:** as in Excel and LibreOffice, x comes first:
`ATAN2(x; y)`. Most programming languages and many textbooks write
atan2(y, x), in the opposite order.

## Logic

| Function | What it gives | Example | Result |
|---|---|---|---|
| `IF(test; if_true; [if_false])` | `if_true` when the test holds, else `if_false` (FALSE if left out). Only the chosen branch is computed. | `=IF(2>1; "yes"; "no")` | yes |
| | | `=IF(A2=0; 0; 1/A2)` | (no `#DIV/0!` when A2 is 0) |
| `AND(values...)` | TRUE if all are true. | `=AND(1<2; 3<4)` | TRUE |
| `OR(values...)` | TRUE if at least one is true. | `=OR(1>2; 3<4)` | TRUE |
| `NOT(x)` | The opposite. | `=NOT(1>2)` | TRUE |

Numbers count as true unless they are 0. The texts `TRUE` and `FALSE` are
accepted. Other text gives `#VALUE!`.

## Linear regression: `LINFIT`

```
LINFIT(x; y; [σy]; "quantity")
LINFIT(x; y; σy; σx; "quantity")
```

Fits the straight line **y = a + b·x** by least squares and returns one
quantity of the fit. This is the function behind *Análise → Regressão linear*,
which writes a whole table of them. With uncertainties in y only (or none) the
fit is the one of Numerical Recipes §15.2; with uncertainties in x as well, see
[Errors in x and y](#errors-in-x-and-y) below.

* `x`, `y`: ranges with the same number of cells, paired cell by cell. A row
  is used when both cells hold numbers. Blank rows are ignored, and rows with
  text or errors are left out.
* `σy` (optional): the uncertainty of each y, as
  * a range of the same size as y (every used point needs σ > 0, otherwise
    `#NUM!`);
  * a single number, the same σ for every point;
  * left out, for no uncertainties: all points weigh the same, and the
    uncertainties of a and b come from the scatter of the points.
* `σx` (optional, 5-argument form only): the uncertainty of each x, as a range
  of the same size or a single number. In this form σy must be given too; write
  `0` for σy when y is exact and only x is uncertain.
* `"quantity"`: which result to return, in quotes:

| Quantity | Meaning |
|---|---|
| `"a"` | Intercept (coeficiente linear). |
| `"b"` | Slope (coeficiente angular). |
| `"sa"`, `"sb"` | Uncertainties σa and σb. |
| `"cov"` | Covariance of a and b. |
| `"rab"` | Correlation of a and b, cov / (σa σb). |
| `"n"` | Number of points used, N. |
| `"dof"` | Degrees of freedom, ν = N − 2. |
| `"chi2"` | χ², the sum of ((y − a − b·x) / σ)². Without σy, the sum of squared residuals. |
| `"chi2r"` | χ²/ν. |
| `"q"` | Goodness of fit: the probability of a χ² at least this large if the line and the σ are right. Only with σy (or σx); otherwise `#N/A`. |
| `"sy"` | Estimated σ of the y values, √(χ²/ν). Only without any σ; otherwise `#N/A`. |
| `"r"` | Pearson correlation coefficient of x and y (always unweighted). |

It needs at least 2 points with σ and 3 without. All x equal gives
`#DIV/0!`. x and y ranges of different sizes give `#VALUE!`, and an unknown
quantity gives `#NAME?`.

Examples, with x in A2:A7 (1, 2, …, 6), y in B2:B7 (2.9, 5.2, 6.8, 9.3, 10.9,
13.4) and σy in C2:C7 (0.2, 0.3, 0.2, 0.4, 0.3, 0.5):

| Formula | Result |
|---|---|
| `=LINFIT(A2:A7; B2:B7; C2:C7; "b")` | 2.033748579 |
| `=LINFIT(A2:A7; B2:B7; C2:C7; "sb")` | 0.07204868632 |
| `=LINFIT(A2:A7; B2:B7; C2:C7; "q")` | 0.6117207293 |
| `=LINFIT(A2:A7; B2:B7; 0.3; "n")` | 6 |
| `=LINFIT(A2:A7; B2:B7; "q")` | #N/A (no σy) |
| `=LINFIT(A2:A7; B2:B7; C2:C7; 0.1; "b")` | 2.043162289 (σx = 0.1 too) |
| `=LINFIT(A2:A7; B2:B7; C2:C7; 0.1; "sb")` | 0.09052666708 |
| `=LINFIT(A2:A7; B2:B7; C2:C7; 0.1; "q")` | 0.7758234258 |
| `=LINFIT(A2:A7; B2:B7; 0; 0.1; "b")` | 2.066805363 (σx only, y exact) |

Use `$` when the formula will be copied, so the ranges stay put:
`=LINFIT($A$2:$A$7; $B$2:$B$7; $C$2:$C$7; "a")`.

### Errors in x and y

When x is uncertain too, a point is off the line partly because of its x: an
error σx moves the point sideways, which on a line of slope b looks like an
error b·σx in y. So each point counts with its **effective variance**

> σᵢ² = σyᵢ² + b²·σxᵢ²

and the fit minimises χ² = Σ (yᵢ − a − b·xᵢ)² / σᵢ². Because σᵢ depends on b,
this is no longer a simple formula: carcará finds the minimum numerically (a
scan over the line's angle, then York's iteration, as in York et al. 2004,
*Am. J. Phys.* 72, 367, and Numerical Recipes §15.3 `fitexy`). The
uncertainties σa, σb and cov(a, b) are York's; χ², ν = N − 2 and Q are used as
with σy.

Things worth knowing:

* With σx, a point may have σy = 0 or σx = 0, but not both; any σ that isn't a
  number ≥ 0 gives `#NUM!`. (Without σx, σy must be > 0, as before.)
* σx = 0 everywhere gives exactly the fit with σy only.
* The fit treats x and y alike: swapping the columns (and σx with σy) gives
  the same line, written as x = −a/b + y/b. A fit with σy only does not.
* σx only (σy = 0): with y exact, the line is the one that fits x as a
  function of y.
* Some references (York 2004, for instance) multiply σa and σb by √(χ²/ν);
  carcará does not, so that σa and σb come from the σ you entered, as in
  the other fits.
* Flat data with σy = 0 (every point's σ would be zero) gives `#NUM!`.

## Error values

| Error | Meaning |
|---|---|
| `#DIV/0!` | Division by zero, or a statistic of too few numbers. |
| `#VALUE!` | Wrong kind of value, e.g. text where a number is needed, or the wrong number of arguments. |
| `#REF!` | Reference to a cell that doesn't exist, e.g. after filling a formula above row 1. |
| `#NAME?` | Unknown function name (or `LINFIT` quantity). |
| `#NUM!` | Invalid numeric result: square root or logarithm of a negative number, overflow, a point without a σ > 0 in `LINFIT`, or σ < 0 in `RANDNORM`. |
| `#N/A` | Not available, e.g. `LINFIT`'s `"q"` without σy. |
| `#PARSE!` | The formula can't be read; the status bar says why. |
| `#CIRC!` | Circular reference: the formula depends on itself. |
