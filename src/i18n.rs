//! User-interface languages. All text the user sees goes through here.
//!
//! What is NOT translated, on purpose:
//!   * function names (SUM, AVERAGE, ...) and error codes (#DIV/0!), so that
//!     saved files and formulas mean the same in every language;
//!   * the decimal separator, which is always '.'.

use crate::formula::{ErrKind, ParseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    PtBr,
    En,
    Es,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::PtBr, Lang::En, Lang::Es];

    pub fn code(self) -> &'static str {
        match self {
            Lang::PtBr => "pt-BR",
            Lang::En => "en",
            Lang::Es => "es",
        }
    }

    pub fn from_code(c: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.code().eq_ignore_ascii_case(c.trim()))
    }

    /// Each language is listed in its own name, so it can be found by
    /// someone who can't read the current one.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::PtBr => "Português (Brasil)",
            Lang::En => "English",
            Lang::Es => "Español",
        }
    }

    pub fn t(self) -> &'static Texts {
        match self {
            Lang::PtBr => &PT_BR,
            Lang::En => &EN,
            Lang::Es => &ES,
        }
    }
}

pub struct Texts {
    // menus ('&' marks the Alt+letter shortcut)
    pub m_file: &'static str,
    pub m_new: &'static str,
    pub m_open: &'static str,
    pub m_save: &'static str,
    pub m_save_as: &'static str,
    pub m_quit: &'static str,
    pub m_edit: &'static str,
    pub m_undo: &'static str,
    pub m_redo: &'static str,
    pub m_cut: &'static str,
    pub m_copy: &'static str,
    pub m_paste: &'static str,
    pub m_delete: &'static str,
    pub m_fill_down: &'static str,
    pub m_fill_right: &'static str,
    pub m_language: &'static str,
    pub m_help: &'static str,
    pub m_formulas: &'static str,

    // window, dialogs, file chooser
    pub untitled: &'static str,
    pub unsaved: &'static str,
    pub cancel: &'static str,
    pub discard: &'static str,
    pub close: &'static str,
    pub cant_save: &'static str,
    pub cant_open: &'static str,
    pub csv_files: &'static str,
    pub text_files: &'static str,
    pub converted_commas: &'static str, // {} = count

    // status bar
    pub count: &'static str,
    pub sum: &'static str,
    pub mean: &'static str,
    pub formula_error: &'static str,
    pub comma_hint: &'static str,

    pub help: &'static str, // {} = function list

    // graphs
    pub m_graph: &'static str,
    pub m_new_graph: &'static str,
    pub g_new: &'static str,
    pub g_name: &'static str,
    pub g_x: &'static str,
    pub g_y: &'static str,
    pub g_ex: &'static str,
    pub g_ey: &'static str,
    pub g_none: &'static str,
    pub g_const: &'static str,
    pub g_rows_from: &'static str,
    pub g_rows_to: &'static str,
    pub g_title: &'static str,
    pub g_xlabel: &'static str,
    pub g_ylabel: &'static str,
    pub g_series: &'static str,   // "Série" (+ number)
    pub g_points: &'static str,   // {} = count
    pub g_skipped: &'static str,  // {} = list of rows
    pub g_no_points: &'static str,
    pub g_bad_rows: &'static str,
    pub g_bad_const: &'static str,
    pub g_ok: &'static str,
    pub g_window: &'static str,   // {} = number
    pub g_print: &'static str,
    pub g_save_img: &'static str,
    pub g_edit_btn: &'static str,
    pub g_empty: &'static str,
    pub g_cant_print: &'static str,
    pub g_style: &'static str,
    pub g_styles: [&'static str; 3], // points, lines, lines and points
    pub g_nonpos: &'static str, // {} = list of rows
    pub g_fit_tip: &'static str,
    pub g_props: &'static str,
    pub g_series_list: &'static str,
    pub g_add_btn: &'static str,
    pub g_remove: &'static str,
    pub g_up: &'static str,
    pub g_down: &'static str,
    pub g_add_series: &'static str,
    pub g_edit_series: &'static str,
    pub g_add: &'static str,
    pub g_ok_btn: &'static str,
    pub g_min: &'static str,
    pub g_max: &'static str,
    pub g_log: &'static str,
    pub g_auto_hint: &'static str,
    pub g_bad_limit: &'static str,
    pub g_bad_range: &'static str,
    pub g_bad_loglim: &'static str,
    pub g_hint_add: &'static str,
    pub g_max_series: &'static str,
    pub g_fit_fail: &'static str,  // {} = reason
    pub g_fit_few: &'static str,
    pub g_fit_samex: &'static str,
    pub g_fit_sigma: &'static str,
    // linear regression
    pub m_analysis: &'static str,
    pub m_linreg: &'static str,
    pub r_title: &'static str,
    pub r_xcol: &'static str,
    pub r_ycol: &'static str,
    pub r_sigma: &'static str,
    pub r_output: &'static str,
    pub r_ok: &'static str,
    pub r_overwrite: &'static str,
    pub r_bad_cell: &'static str,
    pub r_on_data: &'static str,
    pub r_bad_sigma: &'static str,
    pub r_few: &'static str,
    pub r_vertical: &'static str,
    pub rt_title: &'static str,
    pub rt_data: &'static str,
    pub rt_none: &'static str,
    pub rt_const: &'static str,
    pub rt_value: &'static str,
    pub rt_unc: &'static str,
    pub rt_a: &'static str,
    pub rt_b: &'static str,
    pub rt_n: &'static str,
    pub rt_q: &'static str,
    pub rt_sy: &'static str,
    pub rt_r: &'static str,
    pub png_files: &'static str,
    pub svg_files: &'static str,
}

pub const EN: Texts = Texts {
    m_file: "&File",
    m_new: "&New",
    m_open: "&Open...",
    m_save: "&Save",
    m_save_as: "Save &As...",
    m_quit: "&Quit",
    m_edit: "&Edit",
    m_undo: "&Undo",
    m_redo: "&Redo",
    m_cut: "Cu&t",
    m_copy: "&Copy",
    m_paste: "&Paste",
    m_delete: "&Delete",
    m_fill_down: "Fill &Down",
    m_fill_right: "Fill &Right",
    m_language: "&Language",
    m_help: "&Help",
    m_formulas: "&Formulas...",
    untitled: "untitled",
    unsaved: "The sheet has unsaved changes. Discard them?",
    cancel: "Cancel",
    discard: "Discard",
    close: "Close",
    cant_save: "Could not save the file:",
    cant_open: "Could not open the file:",
    csv_files: "CSV files",
    text_files: "CSV / text files",
    converted_commas: "{} numbers written with a decimal comma were converted to use a decimal point.",
    count: "Count",
    sum: "Sum",
    mean: "Mean",
    formula_error: "Formula error",
    comma_hint: "This is text, not a number: use a point as the decimal separator (e.g. 3.14).",
    help: "Start a cell with = to enter a formula, e.g.  =A1*2  or  =SUM(A1:A10)\n\n\
           The decimal separator is always the point:  3.14   1.5e-3\n\n\
           Operators:  + - * / ^ (power)  % (percent)  & (join text)\n\
           Comparisons:  = <> < > <= >=\n\
           Separate function arguments with ; or ,\n\n\
           $ locks a reference when filling or copying:  $A$1  $A1  A$1\n\
           Ctrl+D fills the top cell down the selection.\n\
           Trigonometric functions use radians.\n\n\
           Functions:\n{}",
    m_graph: "&Graph",
    m_new_graph: "&New graph...",
    g_new: "New graph",
    g_name: "Name",
    g_x: "X axis",
    g_y: "Y axis",
    g_ex: "σ of X",
    g_ey: "σ of Y",
    g_none: "none",
    g_const: "constant",
    g_rows_from: "Rows: from",
    g_rows_to: "to",
    g_title: "Title",
    g_xlabel: "X label",
    g_ylabel: "Y label",
    g_series: "Series",
    g_points: "{} points",
    g_skipped: "rows ignored (text or error): {}",
    g_no_points: "There are no valid points to plot.",
    g_bad_rows: "Invalid row range.",
    g_bad_const: "Invalid σ value: use a number with a decimal point.",
    g_ok: "Plot",
    g_window: "Graph {}",
    g_print: "Print...",
    g_save_img: "Save image...",
    g_edit_btn: "Edit...",
    g_empty: "No valid points",
    g_cant_print: "Could not print.",
    png_files: "PNG image",
    svg_files: "SVG image",
    g_nonpos: "rows with a value ≤ 0 on a log axis: {}",
    g_fit_tip: "Linear fit y = a + b·x (weighted by σy, if given)",
    g_props: "Axes and titles",
    g_series_list: "Data sets",
    g_add_btn: "Add...",
    g_remove: "Remove",
    g_up: "Move up",
    g_down: "Move down",
    g_add_series: "Add data set",
    g_edit_series: "Edit data set",
    g_add: "Add",
    g_ok_btn: "OK",
    g_min: "min",
    g_max: "max",
    g_log: "Log scale",
    g_auto_hint: "Leave min and max blank for automatic limits.",
    g_bad_limit: "Invalid axis limit: use a number with a decimal point.",
    g_bad_range: "{}: min must be less than max.",
    g_bad_loglim: "{}: limits of a log scale must be > 0.",
    g_hint_add: "No data sets yet: use “Add...” on the right.",
    g_max_series: "At most {} data sets per graph.",
    g_fit_fail: "no fit: {}",
    g_fit_few: "too few points (min. 2 with σy, 3 without)",
    g_fit_samex: "all x values are equal",
    g_fit_sigma: "σy missing or ≤ 0 at some point",
    g_style: "Style",
    g_styles: ["Points", "Lines", "Lines and points"],
    m_analysis: "&Analysis",
    m_linreg: "&Linear regression...",
    r_title: "Linear regression",
    r_xcol: "x column",
    r_ycol: "y column",
    r_sigma: "σy (uncertainty in y)",
    r_output: "Put results from cell",
    r_ok: "Insert into sheet",
    r_overwrite: "{} cells with content will be overwritten.",
    r_bad_cell: "Invalid destination cell (e.g. H1).",
    r_on_data: "The results would cover the data: choose another cell.",
    r_bad_sigma: "σy must be a number > 0 for every point (row {}).",
    r_few: "At least {} points are needed.",
    r_vertical: "All x values are equal: the line would be vertical.",
    rt_title: "Linear regression: y = a + b·x",
    rt_data: "x: {x} · y: {y} · σy: {s}",
    rt_none: "none (equal weights)",
    rt_const: "{} (constant)",
    rt_value: "Value",
    rt_unc: "Uncertainty",
    rt_a: "a (intercept)",
    rt_b: "b (slope)",
    rt_n: "N (points)",
    rt_q: "Q (probability of a larger χ²)",
    rt_sy: "estimated σ of y",
    rt_r: "Pearson r",
};

pub const PT_BR: Texts = Texts {
    m_file: "&Arquivo",
    m_new: "&Novo",
    m_open: "&Abrir...",
    m_save: "&Salvar",
    m_save_as: "Salvar &como...",
    m_quit: "Sai&r",
    m_edit: "&Editar",
    m_undo: "&Desfazer",
    m_redo: "&Refazer",
    m_cut: "Recor&tar",
    m_copy: "&Copiar",
    m_paste: "Co&lar",
    m_delete: "&Excluir",
    m_fill_down: "Preencher para &baixo",
    m_fill_right: "Preencher para a d&ireita",
    m_language: "&Idioma",
    m_help: "Aj&uda",
    m_formulas: "&Fórmulas...",
    untitled: "sem título",
    unsaved: "A planilha tem alterações não salvas. Descartá-las?",
    cancel: "Cancelar",
    discard: "Descartar",
    close: "Fechar",
    cant_save: "Não foi possível salvar o arquivo:",
    cant_open: "Não foi possível abrir o arquivo:",
    csv_files: "Arquivos CSV",
    text_files: "Arquivos CSV / texto",
    converted_commas: "{} números escritos com vírgula decimal foram convertidos para usar ponto decimal.",
    count: "Contagem",
    sum: "Soma",
    mean: "Média",
    formula_error: "Erro na fórmula",
    comma_hint: "Isto é texto, não número: use ponto como separador decimal (ex.: 3.14).",
    help: "Comece uma célula com = para digitar uma fórmula, ex.:  =A1*2  ou  =SUM(A1:A10)\n\n\
           O separador decimal é sempre o ponto:  3.14   1.5e-3\n\n\
           Operadores:  + - * / ^ (potência)  % (porcentagem)  & (junta textos)\n\
           Comparações:  = <> < > <= >=\n\
           Separe os argumentos das funções com ; ou ,\n\n\
           $ fixa uma referência ao preencher ou copiar:  $A$1  $A1  A$1\n\
           Ctrl+D copia a primeira célula para baixo na seleção.\n\
           As funções trigonométricas usam radianos.\n\n\
           Funções (os nomes são sempre em inglês):\n{}",
    m_graph: "&Gráfico",
    m_new_graph: "&Novo gráfico...",
    g_new: "Novo gráfico",
    g_name: "Nome",
    g_x: "Eixo X",
    g_y: "Eixo Y",
    g_ex: "σ de X",
    g_ey: "σ de Y",
    g_none: "nenhuma",
    g_const: "constante",
    g_rows_from: "Linhas: da",
    g_rows_to: "até",
    g_title: "Título",
    g_xlabel: "Rótulo X",
    g_ylabel: "Rótulo Y",
    g_series: "Série",
    g_points: "{} pontos",
    g_skipped: "linhas ignoradas (texto ou erro): {}",
    g_no_points: "Não há pontos válidos para o gráfico.",
    g_bad_rows: "Intervalo de linhas inválido.",
    g_bad_const: "Valor de σ inválido: use um número com ponto decimal.",
    g_ok: "Fazer o gráfico",
    g_window: "Gráfico {}",
    g_print: "Imprimir...",
    g_save_img: "Salvar imagem...",
    g_edit_btn: "Editar...",
    g_empty: "Sem pontos válidos",
    g_cant_print: "Não foi possível imprimir.",
    png_files: "Imagem PNG",
    svg_files: "Imagem SVG",
    g_nonpos: "linhas com valor ≤ 0 em eixo log: {}",
    g_fit_tip: "Ajuste linear y = a + b·x (ponderado por σy, se houver)",
    g_props: "Eixos e títulos",
    g_series_list: "Séries",
    g_add_btn: "Adicionar...",
    g_remove: "Remover",
    g_up: "Mover para cima",
    g_down: "Mover para baixo",
    g_add_series: "Adicionar série",
    g_edit_series: "Editar série",
    g_add: "Adicionar",
    g_ok_btn: "OK",
    g_min: "mín",
    g_max: "máx",
    g_log: "Escala log",
    g_auto_hint: "Deixe mín e máx em branco para limites automáticos.",
    g_bad_limit: "Limite de eixo inválido: use um número com ponto decimal.",
    g_bad_range: "{}: mín deve ser menor que máx.",
    g_bad_loglim: "{}: em escala log os limites devem ser > 0.",
    g_hint_add: "Nenhuma série ainda: use “Adicionar...” à direita.",
    g_max_series: "No máximo {} séries por gráfico.",
    g_fit_fail: "sem ajuste: {}",
    g_fit_few: "poucos pontos (mín. 2 com σy, 3 sem)",
    g_fit_samex: "todos os x são iguais",
    g_fit_sigma: "σy ausente ou ≤ 0 em algum ponto",
    g_style: "Estilo",
    g_styles: ["Pontos", "Linhas", "Linhas e pontos"],
    m_analysis: "&Análise",
    m_linreg: "&Regressão linear...",
    r_title: "Regressão linear",
    r_xcol: "Coluna x",
    r_ycol: "Coluna y",
    r_sigma: "σy (incerteza em y)",
    r_output: "Resultados a partir da célula",
    r_ok: "Inserir na planilha",
    r_overwrite: "{} células com conteúdo serão substituídas.",
    r_bad_cell: "Célula de destino inválida (ex.: H1).",
    r_on_data: "Os resultados ficariam em cima dos dados: escolha outra célula.",
    r_bad_sigma: "σy deve ser um número > 0 em todos os pontos (linha {}).",
    r_few: "São necessários pelo menos {} pontos.",
    r_vertical: "Todos os x são iguais: a reta seria vertical.",
    rt_title: "Regressão linear: y = a + b·x",
    rt_data: "x: {x} · y: {y} · σy: {s}",
    rt_none: "nenhuma (pesos iguais)",
    rt_const: "{} (constante)",
    rt_value: "Valor",
    rt_unc: "Incerteza",
    rt_a: "a (coeficiente linear)",
    rt_b: "b (coeficiente angular)",
    rt_n: "N (pontos)",
    rt_q: "Q (probabilidade de um χ² maior)",
    rt_sy: "σ estimado de y",
    rt_r: "r de Pearson",
};

pub const ES: Texts = Texts {
    m_file: "&Archivo",
    m_new: "&Nuevo",
    m_open: "&Abrir...",
    m_save: "&Guardar",
    m_save_as: "Guardar c&omo...",
    m_quit: "&Salir",
    m_edit: "&Edición",
    m_undo: "&Deshacer",
    m_redo: "&Rehacer",
    m_cut: "Cor&tar",
    m_copy: "&Copiar",
    m_paste: "&Pegar",
    m_delete: "&Eliminar",
    m_fill_down: "Rellenar hacia a&bajo",
    m_fill_right: "Rellenar hacia la de&recha",
    m_language: "&Idioma",
    m_help: "A&yuda",
    m_formulas: "&Fórmulas...",
    untitled: "sin título",
    unsaved: "La hoja tiene cambios sin guardar. ¿Descartarlos?",
    cancel: "Cancelar",
    discard: "Descartar",
    close: "Cerrar",
    cant_save: "No se pudo guardar el archivo:",
    cant_open: "No se pudo abrir el archivo:",
    csv_files: "Archivos CSV",
    text_files: "Archivos CSV / texto",
    converted_commas: "Se convirtieron {} números escritos con coma decimal para usar punto decimal.",
    count: "Recuento",
    sum: "Suma",
    mean: "Media",
    formula_error: "Error en la fórmula",
    comma_hint: "Esto es texto, no un número: use el punto como separador decimal (p. ej. 3.14).",
    help: "Empiece una celda con = para escribir una fórmula, p. ej.  =A1*2  o  =SUM(A1:A10)\n\n\
           El separador decimal es siempre el punto:  3.14   1.5e-3\n\n\
           Operadores:  + - * / ^ (potencia)  % (porcentaje)  & (une textos)\n\
           Comparaciones:  = <> < > <= >=\n\
           Separe los argumentos de las funciones con ; o ,\n\n\
           $ fija una referencia al rellenar o copiar:  $A$1  $A1  A$1\n\
           Ctrl+D copia la primera celda hacia abajo en la selección.\n\
           Las funciones trigonométricas usan radianes.\n\n\
           Funciones (los nombres siempre están en inglés):\n{}",
    m_graph: "&Gráfico",
    m_new_graph: "&Nuevo gráfico...",
    g_new: "Nuevo gráfico",
    g_name: "Nombre",
    g_x: "Eje X",
    g_y: "Eje Y",
    g_ex: "σ de X",
    g_ey: "σ de Y",
    g_none: "ninguna",
    g_const: "constante",
    g_rows_from: "Filas: desde",
    g_rows_to: "hasta",
    g_title: "Título",
    g_xlabel: "Etiqueta X",
    g_ylabel: "Etiqueta Y",
    g_series: "Serie",
    g_points: "{} puntos",
    g_skipped: "filas ignoradas (texto o error): {}",
    g_no_points: "No hay puntos válidos para graficar.",
    g_bad_rows: "Rango de filas no válido.",
    g_bad_const: "Valor de σ no válido: use un número con punto decimal.",
    g_ok: "Graficar",
    g_window: "Gráfico {}",
    g_print: "Imprimir...",
    g_save_img: "Guardar imagen...",
    g_edit_btn: "Editar...",
    g_empty: "Sin puntos válidos",
    g_cant_print: "No se pudo imprimir.",
    png_files: "Imagen PNG",
    svg_files: "Imagen SVG",
    g_nonpos: "filas con valor ≤ 0 en eje log: {}",
    g_fit_tip: "Ajuste lineal y = a + b·x (ponderado por σy, si lo hay)",
    g_props: "Ejes y títulos",
    g_series_list: "Series",
    g_add_btn: "Añadir...",
    g_remove: "Quitar",
    g_up: "Subir",
    g_down: "Bajar",
    g_add_series: "Añadir serie",
    g_edit_series: "Editar serie",
    g_add: "Añadir",
    g_ok_btn: "Aceptar",
    g_min: "mín",
    g_max: "máx",
    g_log: "Escala log",
    g_auto_hint: "Deje mín y máx en blanco para límites automáticos.",
    g_bad_limit: "Límite de eje no válido: use un número con punto decimal.",
    g_bad_range: "{}: mín debe ser menor que máx.",
    g_bad_loglim: "{}: en escala log los límites deben ser > 0.",
    g_hint_add: "Aún no hay series: use “Añadir...” a la derecha.",
    g_max_series: "Como máximo {} series por gráfico.",
    g_fit_fail: "sin ajuste: {}",
    g_fit_few: "pocos puntos (mín. 2 con σy, 3 sin)",
    g_fit_samex: "todos los x son iguales",
    g_fit_sigma: "σy ausente o ≤ 0 en algún punto",
    g_style: "Estilo",
    g_styles: ["Puntos", "Líneas", "Líneas y puntos"],
    m_analysis: "&Análisis",
    m_linreg: "&Regresión lineal...",
    r_title: "Regresión lineal",
    r_xcol: "Columna x",
    r_ycol: "Columna y",
    r_sigma: "σy (incertidumbre en y)",
    r_output: "Resultados a partir de la celda",
    r_ok: "Insertar en la hoja",
    r_overwrite: "Se sobrescribirán {} celdas con contenido.",
    r_bad_cell: "Celda de destino no válida (p. ej. H1).",
    r_on_data: "Los resultados quedarían sobre los datos: elija otra celda.",
    r_bad_sigma: "σy debe ser un número > 0 en todos los puntos (fila {}).",
    r_few: "Se necesitan al menos {} puntos.",
    r_vertical: "Todos los x son iguales: la recta sería vertical.",
    rt_title: "Regresión lineal: y = a + b·x",
    rt_data: "x: {x} · y: {y} · σy: {s}",
    rt_none: "ninguna (pesos iguales)",
    rt_const: "{} (constante)",
    rt_value: "Valor",
    rt_unc: "Incertidumbre",
    rt_a: "a (ordenada al origen)",
    rt_b: "b (pendiente)",
    rt_n: "N (puntos)",
    rt_q: "Q (probabilidad de un χ² mayor)",
    rt_sy: "σ estimada de y",
    rt_r: "r de Pearson",
};

impl Lang {
    pub fn error_hint(self, e: ErrKind) -> &'static str {
        use ErrKind::*;
        match (self, e) {
            (Lang::En, Div0) => "division by zero",
            (Lang::En, Value) => "wrong kind of value (e.g. text where a number is needed)",
            (Lang::En, Ref) => "reference to a cell that doesn't exist",
            (Lang::En, Name) => "unknown function name",
            (Lang::En, Num) => "invalid numeric result (e.g. square root or log of a negative number)",
            (Lang::En, Na) => "value not available",
            (Lang::En, Parse) => "the formula could not be read",
            (Lang::En, Circ) => "circular reference: the formula depends on itself",

            (Lang::PtBr, Div0) => "divisão por zero",
            (Lang::PtBr, Value) => "tipo de valor errado (ex.: texto onde se espera um número)",
            (Lang::PtBr, Ref) => "referência a uma célula que não existe",
            (Lang::PtBr, Name) => "nome de função desconhecido",
            (Lang::PtBr, Num) => "resultado numérico inválido (ex.: raiz ou logaritmo de número negativo)",
            (Lang::PtBr, Na) => "valor não disponível",
            (Lang::PtBr, Parse) => "não foi possível ler a fórmula",
            (Lang::PtBr, Circ) => "referência circular: a fórmula depende de si mesma",

            (Lang::Es, Div0) => "división por cero",
            (Lang::Es, Value) => "tipo de valor incorrecto (p. ej. texto donde se espera un número)",
            (Lang::Es, Ref) => "referencia a una celda que no existe",
            (Lang::Es, Name) => "nombre de función desconocido",
            (Lang::Es, Num) => "resultado numérico no válido (p. ej. raíz o logaritmo de un número negativo)",
            (Lang::Es, Na) => "valor no disponible",
            (Lang::Es, Parse) => "no se pudo leer la fórmula",
            (Lang::Es, Circ) => "referencia circular: la fórmula depende de sí misma",
        }
    }

    pub fn parse_error(self, e: &ParseError) -> String {
        use ParseError::*;
        match self {
            Lang::En => match e {
                Empty => "the formula is empty".into(),
                Incomplete => "the formula ends too early".into(),
                BadNumber(t) => format!("'{}' is not a valid number", t),
                BadChar(c) => format!("unexpected character '{}'", c),
                UnterminatedText => "text is missing its closing quote \"".into(),
                Unexpected(t) => format!("unexpected '{}'", t),
                MissingParen => "missing closing parenthesis ')'".into(),
                ExpectedSep(f) => format!("expected ';' or ')' in {}(...)", f),
                BadRange => "invalid range (use e.g. A1:A10)".into(),
                UnknownName(n) => format!("unknown name '{}'", n),
            },
            Lang::PtBr => match e {
                Empty => "a fórmula está vazia".into(),
                Incomplete => "a fórmula termina antes do esperado".into(),
                BadNumber(t) => format!("'{}' não é um número válido", t),
                BadChar(c) => format!("caractere inesperado '{}'", c),
                UnterminatedText => "falta fechar as aspas \" do texto".into(),
                Unexpected(t) => format!("'{}' inesperado", t),
                MissingParen => "falta fechar o parêntese ')'".into(),
                ExpectedSep(f) => format!("esperava ';' ou ')' em {}(...)", f),
                BadRange => "intervalo inválido (use p. ex. A1:A10)".into(),
                UnknownName(n) => format!("nome desconhecido '{}'", n),
            },
            Lang::Es => match e {
                Empty => "la fórmula está vacía".into(),
                Incomplete => "la fórmula termina antes de lo esperado".into(),
                BadNumber(t) => format!("'{}' no es un número válido", t),
                BadChar(c) => format!("carácter inesperado '{}'", c),
                UnterminatedText => "falta cerrar las comillas \" del texto".into(),
                Unexpected(t) => format!("'{}' inesperado", t),
                MissingParen => "falta cerrar el paréntesis ')'".into(),
                ExpectedSep(f) => format!("se esperaba ';' o ')' en {}(...)", f),
                BadRange => "rango no válido (use p. ej. A1:A10)".into(),
                UnknownName(n) => format!("nombre desconocido '{}'", n),
            },
        }
    }
}

// ------------------------------------------------------------ saved choice

/// Settings file: %APPDATA%\carcara\settings.txt on Windows,
/// ~/.config/carcara/settings.txt elsewhere.
fn settings_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))?;
    Some(base.join("carcara").join("settings.txt"))
}

/// The language saved last time, or Brazilian Portuguese on first run.
pub fn load_lang() -> Lang {
    settings_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("lang=").and_then(Lang::from_code)))
        .unwrap_or(Lang::PtBr)
}

/// Best effort: if the settings can't be written the program still works,
/// it just starts in the default language next time.
pub fn save_lang(l: Lang) {
    if let Some(p) = settings_path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, format!("lang={}\n", l.code()));
    }
}
