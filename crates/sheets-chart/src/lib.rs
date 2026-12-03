use serde::{Deserialize, Serialize};
use sheets_core::sheet::Sheet;
use std::fmt::{self, Write};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartType {
    Bar,
    Line,
    Pie,
    Scatter,
    Area,
    Column,
    Doughnut,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartSeries {
    pub name: String,
    pub x_column: u32,
    pub y_column: u32,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartConfig {
    pub title: String,
    pub chart_type: ChartType,
    pub series: Vec<ChartSeries>,
    pub header_row: u32,
    pub data_start_row: u32,
    pub data_end_row: u32,
    pub x_axis_label: Option<String>,
    pub y_axis_label: Option<String>,
    pub legend_position: LegendPosition,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LegendPosition {
    None,
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartData {
    pub series_name: String,
    pub points: Vec<(String, f64)>,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartResult {
    pub title: String,
    pub chart_type: ChartType,
    pub data: Vec<ChartData>,
    pub x_axis_label: String,
    pub y_axis_label: String,
    pub svg: String,
}

#[derive(Debug, Error, Serialize)]
pub enum ChartError {
    #[error("No series defined")]
    NoSeries,
    #[error("No data points found")]
    NoData,
    #[error("Invalid data range")]
    InvalidRange,
    #[error("Chart has too many rows or series. Choose a smaller range or fewer series.")]
    RangeLimit,
    #[error("Chart range has too many potential points. Choose a smaller range or fewer series.")]
    PointLimit,
    #[error("Chart data is too large to read. Choose a smaller range.")]
    DataLimit,
    #[error("Chart labels are too large. Shorten the labels or choose a smaller range.")]
    LabelLimit,
    #[error("Chart preview is too large to display. Choose a smaller range or shorter labels.")]
    SvgLimit,
    #[error("Series {0} has no numeric data")]
    NoNumericData(String),
}

/// A chart object persisted on a worksheet and round-tripped through XLSX.
///
/// `ChartConfig` is oriented to rendering chart previews from sheet data by
/// column index. `ChartObject` captures the persisted, on-sheet chart: the
/// OOXML chart subset that 900Sheets preserves on import and re-emits on
/// export. It records worksheet range references rather than extracted data so
/// the chart travels with the workbook instead of a point-in-time snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChartObject {
    /// Chart title text. `None` round-trips a chart with no `<c:title>`.
    pub title: Option<String>,
    /// Chart family. `Bar` selects horizontal bars, `Column` vertical; both map
    /// to an OOXML `barChart` distinguished by the `barDir` attribute.
    pub chart_type: ChartType,
    /// On-sheet anchor of the chart frame. Maps to one of the OOXML drawing
    /// anchor elements (`twoCellAnchor`, `oneCellAnchor`, `absoluteAnchor`).
    /// The kind is preserved so charts imported under a one-cell or absolute
    /// anchor are not collapsed into a degenerate two-cell frame on re-export.
    pub anchor: ChartAnchor,
    /// One or more data series, each with optional worksheet range references
    /// for its title, category axis, and values.
    pub series: Vec<ChartObjectSeries>,
    /// Legend placement.
    pub legend_position: LegendPosition,
}

impl ChartObject {
    /// Validate that the persisted chart is internally consistent and within
    /// workbook bounds. Used by the XLSX exporter to reject records that
    /// cannot round-trip, matching how `sheets_tables::Table::validate` gates
    /// table export.
    pub fn validate(&self, max_rows: u32, max_cols: u32) -> Result<(), ChartObjectError> {
        if self.series.is_empty() {
            return Err(ChartObjectError::NoSeries);
        }
        if !is_round_trip_chart_type(&self.chart_type) {
            return Err(ChartObjectError::UnsupportedType);
        }
        self.anchor.validate(max_rows, max_cols)?;
        Ok(())
    }
}

/// The OOXML drawing anchor element a chart frame uses. Preserving the kind
/// avoids collapsing a `oneCellAnchor` (which has only a `from` marker plus an
/// EMU extent) or an `absoluteAnchor` (EMU position plus extent) into a
/// degenerate `twoCellAnchor` on re-export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ChartAnchorKind {
    #[default]
    TwoCell,
    OneCell,
    Absolute,
}

/// On-sheet anchor of a chart frame. Cell markers are 0-based row/column.
/// Extent and position are English Metric Units (914400 per inch), used by
/// `oneCell` and `absolute` anchors. `Copy` so it can be moved out of a
/// borrowed `ChartObject` during export planning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartAnchor {
    pub kind: ChartAnchorKind,
    /// First cell marker for `twoCell` and `oneCell` anchors.
    #[serde(default)]
    pub from_row: u32,
    #[serde(default)]
    pub from_col: u32,
    /// Second cell marker for `twoCell` anchors.
    #[serde(default)]
    pub to_row: u32,
    #[serde(default)]
    pub to_col: u32,
    /// Frame extent in EMU, used by `oneCell` and `absolute` anchors.
    #[serde(default)]
    pub ext_cx: u32,
    #[serde(default)]
    pub ext_cy: u32,
    /// Absolute position in EMU, used by `absolute` anchors.
    #[serde(default)]
    pub pos_x: u32,
    #[serde(default)]
    pub pos_y: u32,
}

impl ChartAnchor {
    /// Create a `twoCell` anchor spanning `(from_row, from_col)` to
    /// `(to_row, to_col)`.
    pub fn new(from_row: u32, from_col: u32, to_row: u32, to_col: u32) -> Self {
        Self {
            kind: ChartAnchorKind::TwoCell,
            from_row,
            from_col,
            to_row,
            to_col,
            ext_cx: 0,
            ext_cy: 0,
            pos_x: 0,
            pos_y: 0,
        }
    }

    /// Create a `oneCell` anchor pinned at `(from_row, from_col)` with an EMU
    /// extent of `(ext_cx, ext_cy)`.
    pub fn one_cell(from_row: u32, from_col: u32, ext_cx: u32, ext_cy: u32) -> Self {
        Self {
            kind: ChartAnchorKind::OneCell,
            from_row,
            from_col,
            to_row: from_row,
            to_col: from_col,
            ext_cx,
            ext_cy,
            pos_x: 0,
            pos_y: 0,
        }
    }

    /// Create an `absolute` anchor at EMU position `(pos_x, pos_y)` with an
    /// frame extent of `(ext_cx, ext_cy)`.
    pub fn absolute(pos_x: u32, pos_y: u32, ext_cx: u32, ext_cy: u32) -> Self {
        Self {
            kind: ChartAnchorKind::Absolute,
            from_row: 0,
            from_col: 0,
            to_row: 0,
            to_col: 0,
            ext_cx,
            ext_cy,
            pos_x,
            pos_y,
        }
    }

    /// Validate that cell markers are within workbook bounds. Absolute anchors
    /// are pinned by EMU coordinates, not cells, so they always pass.
    fn validate(&self, max_rows: u32, max_cols: u32) -> Result<(), ChartObjectError> {
        if self.kind == ChartAnchorKind::Absolute {
            return Ok(());
        }
        if self.from_row >= max_rows
            || self.from_col >= max_cols
            || self.to_row >= max_rows
            || self.to_col >= max_cols
        {
            return Err(ChartObjectError::AnchorOutOfRange);
        }
        Ok(())
    }
}

/// A single persisted chart series. Each reference is a worksheet range
/// string in the form Excel stores, for example `Sheet1!$A$2:$A$4`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartObjectSeries {
    /// Worksheet reference for the series title, e.g. `Sheet1!$B$1`.
    pub name_ref: Option<String>,
    /// Worksheet range reference for the category axis.
    pub category_ref: Option<String>,
    /// Worksheet range reference for the numeric values.
    pub value_ref: Option<String>,
}

/// The chart families that 900Sheets preserves through XLSX round trips.
/// `Scatter` is a valid render type but is not yet part of the persisted
/// subset because its `xVal`/`yVal` pair model is not yet modeled.
fn is_round_trip_chart_type(chart_type: &ChartType) -> bool {
    matches!(
        chart_type,
        ChartType::Bar
            | ChartType::Column
            | ChartType::Line
            | ChartType::Pie
            | ChartType::Area
            | ChartType::Doughnut
    )
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ChartObjectError {
    #[error("chart has no series")]
    NoSeries,
    #[error("chart type is not part of the XLSX round-trip subset")]
    UnsupportedType,
    #[error("chart anchor is outside workbook bounds")]
    AnchorOutOfRange,
}

const DEFAULT_COLORS: [&str; 10] = [
    "#4285F4", "#EA4335", "#FBBC04", "#34A853", "#FF6D01", "#46BDC6", "#7B1FA2", "#E91E63",
    "#00BCD4", "#8BC34A",
];

/// Validate a caller-supplied color before writing it to SVG `fill` and `stroke` attributes.
///
/// Accepts `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` hex, `rgb()/rgba()` with
/// digits and separators only, and the CSS named colors 900Sheets uses.
/// Anything else falls back to `fallback` so a bad value can never reach the SVG.
fn sanitize_chart_color(color: &str, fallback: &str) -> String {
    let trimmed = color.trim();
    if is_safe_hex_color(trimmed) || is_safe_rgb_color(trimmed) || is_named_color(trimmed) {
        trimmed.to_string()
    } else {
        fallback.to_string()
    }
}

fn is_safe_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_safe_rgb_color(value: &str) -> bool {
    let inner = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))
        .and_then(|v| v.strip_suffix(')'));
    let Some(inner) = inner else {
        return false;
    };
    !inner.is_empty()
        && inner
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b' ' || b == b',' || b == b'.' || b == b'%')
}

fn is_named_color(value: &str) -> bool {
    value.len() <= "fuchsia".len()
        && matches!(
            value.to_ascii_lowercase().as_str(),
            "red"
                | "green"
                | "blue"
                | "yellow"
                | "orange"
                | "purple"
                | "pink"
                | "brown"
                | "black"
                | "white"
                | "gray"
                | "grey"
                | "cyan"
                | "magenta"
                | "lime"
                | "teal"
                | "navy"
                | "maroon"
                | "olive"
                | "silver"
                | "aqua"
                | "fuchsia"
        )
}

#[derive(Clone, Copy)]
struct ChartLimits {
    rows: u32,
    series: usize,
    points: usize,
    numeric_bytes: usize,
    label_bytes: usize,
    svg_bytes: usize,
}

const CHART_LIMITS: ChartLimits = ChartLimits {
    rows: 10_000,
    series: 32,
    points: 20_000,
    numeric_bytes: 4 * 1024 * 1024,
    label_bytes: 1024 * 1024,
    svg_bytes: 4 * 1024 * 1024,
};

pub fn extract_chart_data(
    sheet: &Sheet,
    config: &ChartConfig,
) -> Result<Vec<ChartData>, ChartError> {
    extract_bounded_data(sheet, config, CHART_LIMITS)
}

fn extract_bounded_data(
    sheet: &Sheet,
    config: &ChartConfig,
    limits: ChartLimits,
) -> Result<Vec<ChartData>, ChartError> {
    if config.series.is_empty() {
        return Err(ChartError::NoSeries);
    }
    if config.data_end_row < config.data_start_row
        || config.data_end_row >= sheet.max_rows()
        || config.header_row >= sheet.max_rows()
    {
        return Err(ChartError::InvalidRange);
    }
    let rows = config.data_end_row - config.data_start_row + 1;
    if rows > limits.rows || config.series.len() > limits.series {
        return Err(ChartError::RangeLimit);
    }
    if config
        .series
        .iter()
        .any(|series| series.x_column >= sheet.max_cols() || series.y_column >= sheet.max_cols())
    {
        return Err(ChartError::InvalidRange);
    }
    // Count row lookups even when the data is sparse.
    if rows as usize > limits.points / config.series.len() {
        return Err(ChartError::PointLimit);
    }

    let mut label_bytes = limits.label_bytes;
    let mut numeric_bytes = limits.numeric_bytes;
    let mut charge_label = |bytes: usize| {
        label_bytes = label_bytes
            .checked_sub(bytes)
            .ok_or(ChartError::LabelLimit)?;
        Ok(())
    };
    charge_label(config.title.len())?;
    charge_label(config.x_axis_label.as_deref().unwrap_or("X").len())?;
    charge_label(config.y_axis_label.as_deref().unwrap_or("Y").len())?;

    let mut all_data = Vec::with_capacity(config.series.len());
    for (index, series) in config.series.iter().enumerate() {
        charge_label(series.name.len())?;
        let fallback = DEFAULT_COLORS[index % DEFAULT_COLORS.len()];
        let color = series.color.as_deref().unwrap_or(fallback);
        // Include colors before scanning or allocating in the sanitizer. Reserve
        // room for the default color if an invalid value is shorter than it.
        charge_label(color.len().max(fallback.len()))?;
        let color = sanitize_chart_color(color, fallback);

        let mut points = Vec::new();
        for row in config.data_start_row..=config.data_end_row {
            let Some(y_cell) = sheet.cell(row, series.y_column) else {
                continue;
            };
            numeric_bytes = numeric_bytes
                .checked_sub(y_cell.raw.len())
                .ok_or(ChartError::DataLimit)?;
            let Some(y_val) = y_cell.as_number().filter(|value| value.is_finite()) else {
                continue;
            };

            let label = sheet
                .cell(row, series.x_column)
                .filter(|cell| !cell.is_empty())
                .map_or("", |cell| cell.raw.as_str());
            charge_label(label.len())?;
            points.push((label.to_owned(), y_val));
        }

        if points.is_empty() {
            return Err(ChartError::NoNumericData(series.name.clone()));
        }
        all_data.push(ChartData {
            series_name: series.name.clone(),
            points,
            color,
        });
    }

    Ok(all_data)
}

/// Owned chart data extracted from a sheet within the chart preview limits.
pub struct PreparedChart {
    title: String,
    chart_type: ChartType,
    data: Vec<ChartData>,
    x_axis_label: String,
    y_axis_label: String,
    legend_position: LegendPosition,
    svg_bytes: usize,
}

pub fn prepare_chart(sheet: &Sheet, config: &ChartConfig) -> Result<PreparedChart, ChartError> {
    prepare_bounded_chart(sheet, config, CHART_LIMITS)
}

fn prepare_bounded_chart(
    sheet: &Sheet,
    config: &ChartConfig,
    limits: ChartLimits,
) -> Result<PreparedChart, ChartError> {
    let data = extract_bounded_data(sheet, config, limits)?;
    Ok(PreparedChart {
        title: config.title.clone(),
        chart_type: config.chart_type.clone(),
        data,
        x_axis_label: config.x_axis_label.as_deref().unwrap_or("X").to_owned(),
        y_axis_label: config.y_axis_label.as_deref().unwrap_or("Y").to_owned(),
        legend_position: config.legend_position.clone(),
        svg_bytes: limits.svg_bytes,
    })
}

impl PreparedChart {
    pub fn render(self) -> Result<ChartResult, ChartError> {
        let mut svg = SvgOutput::new(self.svg_bytes);
        let title = &self.title;
        let data = &self.data;
        let x_label = &self.x_axis_label;
        let y_label = &self.y_axis_label;
        let legend = &self.legend_position;
        let result = match self.chart_type {
            ChartType::Bar | ChartType::Column => {
                generate_bar_svg(&mut svg, title, data, x_label, y_label, legend)
            }
            ChartType::Line | ChartType::Area => generate_line_svg(
                &mut svg,
                title,
                data,
                x_label,
                y_label,
                legend,
                self.chart_type == ChartType::Area,
            ),
            ChartType::Pie | ChartType::Doughnut => generate_pie_svg(
                &mut svg,
                title,
                data,
                legend,
                self.chart_type == ChartType::Doughnut,
            ),
            ChartType::Scatter => {
                generate_scatter_svg(&mut svg, title, data, x_label, y_label, legend)
            }
        };
        result.map_err(|_| ChartError::SvgLimit)?;

        Ok(ChartResult {
            title: self.title,
            chart_type: self.chart_type,
            data: self.data,
            x_axis_label: self.x_axis_label,
            y_axis_label: self.y_axis_label,
            svg: svg.text,
        })
    }
}

pub fn build_chart(sheet: &Sheet, config: &ChartConfig) -> Result<ChartResult, ChartError> {
    prepare_chart(sheet, config)?.render()
}

const SVG_W: f64 = 800.0;
const SVG_H: f64 = 450.0;
const PAD: f64 = 50.0;
const LEGEND_W: f64 = 150.0;

struct SvgOutput {
    text: String,
    limit: usize,
}

impl SvgOutput {
    fn new(limit: usize) -> Self {
        Self {
            text: String::new(),
            limit,
        }
    }
}

impl Write for SvgOutput {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let needed = self.text.len().checked_add(value.len()).ok_or(fmt::Error)?;
        if needed > self.limit {
            return Err(fmt::Error);
        }
        if needed > self.text.capacity() {
            let capacity = (self.text.capacity() * 2).max(needed).min(self.limit);
            self.text.reserve_exact(capacity - self.text.len());
        }
        self.text.push_str(value);
        Ok(())
    }
}

struct EscapedSvgText<'a>(&'a str);

impl fmt::Display for EscapedSvgText<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut start = 0;
        for (index, ch) in self.0.char_indices() {
            let replacement = match ch {
                '&' => Some("&amp;"),
                '<' => Some("&lt;"),
                '>' => Some("&gt;"),
                // XML 1.0 permits tab, line feed, carriage return and the
                // remaining scalar values except U+FFFE and U+FFFF.
                '\u{0}'..='\u{8}'
                | '\u{b}'..='\u{c}'
                | '\u{e}'..='\u{1f}'
                | '\u{fffe}'
                | '\u{ffff}' => Some("\u{fffd}"),
                _ => None,
            };
            if let Some(replacement) = replacement {
                out.write_str(&self.0[start..index])?;
                out.write_str(replacement)?;
                start = index + ch.len_utf8();
            }
        }
        out.write_str(&self.0[start..])
    }
}

fn generate_bar_svg(
    svg: &mut SvgOutput,
    title: &str,
    data: &[ChartData],
    x_label: &str,
    y_label: &str,
    legend: &LegendPosition,
) -> fmt::Result {
    writeln!(svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">",
        SVG_W, SVG_H, SVG_W, SVG_H
    )?;

    writeln!(svg,
        "<text x=\"{}\" y=\"25\" text-anchor=\"middle\" font-size=\"18\" font-weight=\"bold\">{}</text>",
        SVG_W / 2.0,
        EscapedSvgText(title)
    )?;

    let max_val = data
        .iter()
        .flat_map(|d| d.points.iter().map(|p| p.1))
        .fold(0.0f64, f64::max);
    let max_val = if max_val == 0.0 { 1.0 } else { max_val * 1.1 };

    let categories = &data[0].points;

    let chart_w = SVG_W - PAD * 2.0 - LEGEND_W;
    let chart_h = SVG_H - PAD * 2.0 - 20.0;
    let chart_x = PAD;
    let chart_y = PAD + 10.0;

    let n_cats = categories.len();
    let n_series = data.len();
    let group_w = chart_w / n_cats as f64;
    let bar_w = (group_w * 0.8 / n_series as f64).max(2.0);

    writeln!(
        svg,
        "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#333\"/>",
        chart_x,
        chart_y + chart_h,
        chart_x + chart_w,
        chart_y + chart_h
    )?;
    writeln!(
        svg,
        "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#333\"/>",
        chart_x,
        chart_y,
        chart_x,
        chart_y + chart_h
    )?;

    for (ci, (cat, _)) in categories.iter().enumerate() {
        let group_center = chart_x + ci as f64 * group_w + group_w / 2.0;
        writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"11\">{}</text>",
            group_center,
            chart_y + chart_h + 15.0,
            EscapedSvgText(cat)
        )?;

        for (si, series) in data.iter().enumerate() {
            if ci >= series.points.len() {
                continue;
            }
            let val = series.points[ci].1;
            let bar_h = (val / max_val * chart_h).max(1.0);
            let bar_x = chart_x + ci as f64 * group_w + si as f64 * bar_w + group_w * 0.1;
            let bar_y = chart_y + chart_h - bar_h;

            writeln!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\" rx=\"2\"/>",
                bar_x,
                bar_y,
                bar_w * 0.9,
                bar_h,
                series.color
            )?;
        }
    }

    // Y axis labels
    for i in 0..=5 {
        let y = chart_y + chart_h - (i as f64 / 5.0) * chart_h;
        let val = (i as f64 / 5.0) * max_val;
        writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" font-size=\"10\">{:.0}</text>",
            chart_x - 5.0,
            y + 3.0,
            val
        )?;
    }

    // Axis labels
    writeln!(
        svg,
        "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"12\">{}</text>",
        chart_x + chart_w / 2.0,
        SVG_H - 5.0,
        EscapedSvgText(x_label)
    )?;
    writeln!(svg,
        "<text x=\"15\" y=\"{}\" text-anchor=\"middle\" font-size=\"12\" transform=\"rotate(-90 15 {})\" >{}</text>",
        chart_y + chart_h / 2.0,
        chart_y + chart_h / 2.0,
        EscapedSvgText(y_label)
    )?;

    // Legend
    if *legend != LegendPosition::None {
        let legend_x = SVG_W - LEGEND_W + 10.0;
        let legend_y = chart_y;
        for (si, series) in data.iter().enumerate() {
            let ly = legend_y + si as f64 * 20.0;
            writeln!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"12\" height=\"12\" fill=\"{}\"/>",
                legend_x, ly, series.color
            )?;
            writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" font-size=\"11\">{}</text>",
                legend_x + 16.0,
                ly + 10.0,
                EscapedSvgText(&series.series_name)
            )?;
        }
    }

    svg.write_str("</svg>")
}

fn generate_line_svg(
    svg: &mut SvgOutput,
    title: &str,
    data: &[ChartData],
    x_label: &str,
    y_label: &str,
    legend: &LegendPosition,
    area: bool,
) -> fmt::Result {
    writeln!(svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">",
        SVG_W, SVG_H, SVG_W, SVG_H
    )?;

    writeln!(svg,
        "<text x=\"{}\" y=\"25\" text-anchor=\"middle\" font-size=\"18\" font-weight=\"bold\">{}</text>",
        SVG_W / 2.0,
        EscapedSvgText(title)
    )?;

    let max_val = data
        .iter()
        .flat_map(|d| d.points.iter().map(|p| p.1))
        .fold(0.0f64, f64::max);
    let max_val = if max_val == 0.0 { 1.0 } else { max_val * 1.1 };

    let n_points = if !data.is_empty() {
        data[0].points.len()
    } else {
        0
    };

    let chart_w = SVG_W - PAD * 2.0 - LEGEND_W;
    let chart_h = SVG_H - PAD * 2.0 - 20.0;
    let chart_x = PAD;
    let chart_y = PAD + 10.0;

    // Axes
    writeln!(
        svg,
        "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#333\"/>",
        chart_x,
        chart_y + chart_h,
        chart_x + chart_w,
        chart_y + chart_h
    )?;
    writeln!(
        svg,
        "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#333\"/>",
        chart_x,
        chart_y,
        chart_x,
        chart_y + chart_h
    )?;

    // Grid lines
    for i in 0..=5 {
        let y = chart_y + chart_h - (i as f64 / 5.0) * chart_h;
        let val = (i as f64 / 5.0) * max_val;
        writeln!(
            svg,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#eee\"/>",
            chart_x,
            y,
            chart_x + chart_w,
            y
        )?;
        writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" font-size=\"10\">{:.0}</text>",
            chart_x - 5.0,
            y + 3.0,
            val
        )?;
    }

    // X labels
    if n_points > 0 {
        let step = (n_points / 10).max(1);
        for (i, (cat, _)) in data[0].points.iter().enumerate() {
            if i % step != 0 && i != n_points - 1 {
                continue;
            }
            let x = chart_x + (i as f64 / (n_points - 1).max(1) as f64) * chart_w;
            writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"10\">{}</text>",
                x,
                chart_y + chart_h + 15.0,
                EscapedSvgText(cat)
            )?;
        }
    }

    // Lines
    for series in data {
        if series.points.is_empty() {
            continue;
        }
        svg.write_str("<path d=\"")?;
        for (i, (_, val)) in series.points.iter().enumerate() {
            let x = chart_x + (i as f64 / (n_points - 1).max(1) as f64) * chart_w;
            let y = chart_y + chart_h - (val / max_val) * chart_h;
            if i == 0 {
                write!(svg, "M {} {}", x, y)?;
            } else {
                write!(svg, " L {} {}", x, y)?;
            }
        }
        writeln!(
            svg,
            "\" fill=\"none\" stroke=\"{}\" stroke-width=\"2\"/>",
            series.color
        )?;

        // Points
        for (i, (_, val)) in series.points.iter().enumerate() {
            let x = chart_x + (i as f64 / (n_points - 1).max(1) as f64) * chart_w;
            let y = chart_y + chart_h - (val / max_val) * chart_h;
            writeln!(
                svg,
                "<circle cx=\"{}\" cy=\"{}\" r=\"3\" fill=\"{}\"/>",
                x, y, series.color
            )?;
        }
    }

    // Axis labels
    writeln!(
        svg,
        "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"12\">{}</text>",
        chart_x + chart_w / 2.0,
        SVG_H - 5.0,
        EscapedSvgText(x_label)
    )?;
    writeln!(svg,
        "<text x=\"15\" y=\"{}\" text-anchor=\"middle\" font-size=\"12\" transform=\"rotate(-90 15 {})\" >{}</text>",
        chart_y + chart_h / 2.0,
        chart_y + chart_h / 2.0,
        EscapedSvgText(y_label)
    )?;

    // Legend
    if *legend != LegendPosition::None {
        let legend_x = SVG_W - LEGEND_W + 10.0;
        let legend_y = chart_y;
        for (si, series) in data.iter().enumerate() {
            let ly = legend_y + si as f64 * 20.0;
            writeln!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"12\" height=\"12\" fill=\"{}\"/>",
                legend_x, ly, series.color
            )?;
            writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" font-size=\"11\">{}</text>",
                legend_x + 16.0,
                ly + 10.0,
                EscapedSvgText(&series.series_name)
            )?;
        }
    }

    if area {
        for series in data {
            if series.points.is_empty() {
                continue;
            }
            let x0 = chart_x;
            let y0 = chart_y + chart_h;
            write!(svg, "<path d=\"M {} {}", x0, y0)?;

            for (i, (_, val)) in series.points.iter().enumerate() {
                let x = chart_x + (i as f64 / (n_points - 1).max(1) as f64) * chart_w;
                let y = chart_y + chart_h - (val / max_val) * chart_h;
                write!(svg, " L {} {}", x, y)?;
            }
            let x_end = chart_x + chart_w;
            write!(svg, " L {} {} Z", x_end, y0)?;

            let color = &series.color;
            writeln!(
                svg,
                "\" fill=\"{}\" fill-opacity=\"0.3\" stroke=\"none\"/>",
                color
            )?;
        }
    }

    svg.write_str("</svg>")
}

fn generate_pie_svg(
    svg: &mut SvgOutput,
    title: &str,
    data: &[ChartData],
    legend: &LegendPosition,
    doughnut: bool,
) -> fmt::Result {
    writeln!(svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">",
        SVG_W, SVG_H, SVG_W, SVG_H
    )?;

    writeln!(svg,
        "<text x=\"{}\" y=\"25\" text-anchor=\"middle\" font-size=\"18\" font-weight=\"bold\">{}</text>",
        SVG_W / 2.0,
        EscapedSvgText(title)
    )?;

    // For pie charts, use first series
    if data.is_empty() || data[0].points.is_empty() {
        return svg.write_str("</svg>");
    }

    let points = &data[0].points;
    let total: f64 = points.iter().map(|p| p.1).sum();
    if total == 0.0 {
        return svg.write_str("</svg>");
    }

    let cx = SVG_W / 2.0 - 50.0;
    let cy = SVG_H / 2.0 + 10.0;
    let r = 150.0;
    let inner_r = if doughnut { r * 0.5 } else { 0.0 };

    let mut start_angle = -90.0_f64;

    for (i, (_label, val)) in points.iter().enumerate() {
        let fraction = val / total;
        let sweep_angle = fraction * 360.0;
        let end_angle = start_angle + sweep_angle;

        let start_rad = start_angle.to_radians();
        let end_rad = end_angle.to_radians();

        let x1 = cx + r * start_rad.cos();
        let y1 = cy + r * start_rad.sin();
        let x2 = cx + r * end_rad.cos();
        let y2 = cy + r * end_rad.sin();

        let large_arc = if sweep_angle > 180.0 { 1 } else { 0 };

        let color = DEFAULT_COLORS[i % DEFAULT_COLORS.len()];

        if inner_r > 0.0 {
            let ix1 = cx + inner_r * start_rad.cos();
            let iy1 = cy + inner_r * start_rad.sin();
            let ix2 = cx + inner_r * end_rad.cos();
            let iy2 = cy + inner_r * end_rad.sin();
            writeln!(svg,
                "<path d=\"M {} {} A {} {} 0 {} 1 {} {} L {} {} A {} {} 0 {} 0 {} {} Z\" fill=\"{}\" stroke=\"#fff\" stroke-width=\"1\"/>",
                x1, y1, r, r, large_arc, x2, y2,
                ix2, iy2, inner_r, inner_r, large_arc, ix1, iy1,
                color
            )?;
        } else {
            writeln!(svg,
                "<path d=\"M {} {} A {} {} 0 {} 1 {} {} L {} {} Z\" fill=\"{}\" stroke=\"#fff\" stroke-width=\"1\"/>",
                x1, y1, r, r, large_arc, x2, y2, cx, cy, color
            )?;
        }

        // Percentage label
        let mid_angle = (start_angle + end_angle) / 2.0;
        let mid_rad = mid_angle.to_radians();
        let label_r = r * 0.65;
        let lx = cx + label_r * mid_rad.cos();
        let ly = cy + label_r * mid_rad.sin();
        if fraction > 0.05 {
            writeln!(svg,
                "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"11\" fill=\"#fff\" font-weight=\"bold\">{:.0}%</text>",
                lx, ly + 4.0, fraction * 100.0
            )?;
        }

        start_angle = end_angle;
    }

    // Legend
    if *legend != LegendPosition::None {
        let legend_x = SVG_W - LEGEND_W + 10.0;
        let legend_y = PAD + 20.0;
        for (i, (label, val)) in points.iter().enumerate() {
            let ly = legend_y + i as f64 * 20.0;
            let color = DEFAULT_COLORS[i % DEFAULT_COLORS.len()];
            writeln!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"12\" height=\"12\" fill=\"{}\"/>",
                legend_x, ly, color
            )?;
            writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" font-size=\"11\">{} ({:.0})</text>",
                legend_x + 16.0,
                ly + 10.0,
                EscapedSvgText(label),
                val
            )?;
        }
    }

    svg.write_str("</svg>")
}

fn generate_scatter_svg(
    svg: &mut SvgOutput,
    title: &str,
    data: &[ChartData],
    x_label: &str,
    y_label: &str,
    legend: &LegendPosition,
) -> fmt::Result {
    writeln!(svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">",
        SVG_W, SVG_H, SVG_W, SVG_H
    )?;

    writeln!(svg,
        "<text x=\"{}\" y=\"25\" text-anchor=\"middle\" font-size=\"18\" font-weight=\"bold\">{}</text>",
        SVG_W / 2.0,
        EscapedSvgText(title)
    )?;

    let max_val = data
        .iter()
        .flat_map(|d| d.points.iter().map(|p| p.1))
        .fold(0.0f64, f64::max);
    let max_val = if max_val == 0.0 { 1.0 } else { max_val * 1.1 };

    let n_points = if !data.is_empty() {
        data[0].points.len()
    } else {
        0
    };

    let chart_w = SVG_W - PAD * 2.0 - LEGEND_W;
    let chart_h = SVG_H - PAD * 2.0 - 20.0;
    let chart_x = PAD;
    let chart_y = PAD + 10.0;

    // Axes
    writeln!(
        svg,
        "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#333\"/>",
        chart_x,
        chart_y + chart_h,
        chart_x + chart_w,
        chart_y + chart_h
    )?;
    writeln!(
        svg,
        "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#333\"/>",
        chart_x,
        chart_y,
        chart_x,
        chart_y + chart_h
    )?;

    // Grid lines
    for i in 0..=5 {
        let y = chart_y + chart_h - (i as f64 / 5.0) * chart_h;
        writeln!(
            svg,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#eee\"/>",
            chart_x,
            y,
            chart_x + chart_w,
            y
        )?;
        let val = (i as f64 / 5.0) * max_val;
        writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" font-size=\"10\">{:.0}</text>",
            chart_x - 5.0,
            y + 3.0,
            val
        )?;
    }

    // Scatter points
    for series in data {
        for (i, (_, val)) in series.points.iter().enumerate() {
            let x = chart_x + (i as f64 / (n_points - 1).max(1) as f64) * chart_w;
            let y = chart_y + chart_h - (val / max_val) * chart_h;
            writeln!(
                svg,
                "<circle cx=\"{}\" cy=\"{}\" r=\"4\" fill=\"{}\" fill-opacity=\"0.7\"/>",
                x, y, series.color
            )?;
        }
    }

    // Axis labels
    writeln!(
        svg,
        "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"12\">{}</text>",
        chart_x + chart_w / 2.0,
        SVG_H - 5.0,
        EscapedSvgText(x_label)
    )?;
    writeln!(svg,
        "<text x=\"15\" y=\"{}\" text-anchor=\"middle\" font-size=\"12\" transform=\"rotate(-90 15 {})\" >{}</text>",
        chart_y + chart_h / 2.0,
        chart_y + chart_h / 2.0,
        EscapedSvgText(y_label)
    )?;

    // Legend
    if *legend != LegendPosition::None {
        let legend_x = SVG_W - LEGEND_W + 10.0;
        let legend_y = chart_y;
        for (si, series) in data.iter().enumerate() {
            let ly = legend_y + si as f64 * 20.0;
            writeln!(
                svg,
                "<circle cx=\"{}\" cy=\"{}\" r=\"5\" fill=\"{}\"/>",
                legend_x + 6.0,
                ly + 6.0,
                series.color
            )?;
            writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" font-size=\"11\">{}</text>",
                legend_x + 16.0,
                ly + 10.0,
                EscapedSvgText(&series.series_name)
            )?;
        }
    }

    svg.write_str("</svg>")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheets_core::sheet::Sheet;

    fn make_test_sheet() -> Sheet {
        let mut sheet = Sheet::new("Data");
        sheet.set_cell_value(0, 0, "Month".into());
        sheet.set_cell_value(0, 1, "Sales".into());
        sheet.set_cell_value(0, 2, "Costs".into());

        sheet.set_cell_value(1, 0, "Jan".into());
        sheet.set_cell_value(1, 1, "100".into());
        sheet.set_cell_value(1, 2, "60".into());

        sheet.set_cell_value(2, 0, "Feb".into());
        sheet.set_cell_value(2, 1, "150".into());
        sheet.set_cell_value(2, 2, "80".into());

        sheet.set_cell_value(3, 0, "Mar".into());
        sheet.set_cell_value(3, 1, "200".into());
        sheet.set_cell_value(3, 2, "90".into());

        sheet
    }

    fn budget_test_config() -> ChartConfig {
        ChartConfig {
            title: "Sales & Costs".into(),
            chart_type: ChartType::Column,
            series: vec![ChartSeries {
                name: "Sales".into(),
                x_column: 0,
                y_column: 1,
                color: None,
            }],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::Right,
        }
    }

    #[test]
    fn checks_shape_and_work_before_reading_sparse_data() {
        let sheet = Sheet::new("Sparse");
        let mut config = budget_test_config();
        assert!(matches!(
            prepare_bounded_chart(
                &sheet,
                &config,
                ChartLimits {
                    rows: 2,
                    ..CHART_LIMITS
                }
            ),
            Err(ChartError::RangeLimit)
        ));
        assert!(matches!(
            prepare_bounded_chart(
                &sheet,
                &config,
                ChartLimits {
                    series: 0,
                    ..CHART_LIMITS
                }
            ),
            Err(ChartError::RangeLimit)
        ));
        assert!(matches!(
            prepare_bounded_chart(
                &sheet,
                &config,
                ChartLimits {
                    points: 2,
                    ..CHART_LIMITS
                }
            ),
            Err(ChartError::PointLimit)
        ));

        config.series[0].y_column = sheet.max_cols();
        assert!(matches!(
            prepare_chart(&sheet, &config),
            Err(ChartError::InvalidRange)
        ));
        config.series[0].y_column = 1;
        config.data_end_row = sheet.max_rows();
        assert!(matches!(
            prepare_chart(&sheet, &config),
            Err(ChartError::InvalidRange)
        ));
        config.data_end_row = 0;
        assert!(matches!(
            prepare_chart(&sheet, &config),
            Err(ChartError::InvalidRange)
        ));
    }

    #[test]
    fn bounds_cumulative_cell_and_config_text_before_extraction() {
        let sheet = make_test_sheet();
        let config = budget_test_config();
        let label_bytes = config.title.len()
            + 2
            + config.series[0].name.len()
            + DEFAULT_COLORS[0].len()
            + "JanFebMar".len();
        let limits = ChartLimits {
            label_bytes,
            ..CHART_LIMITS
        };
        let chart = prepare_bounded_chart(&sheet, &config, limits).unwrap();
        assert_eq!(chart.data[0].points.len(), 3);
        assert!(matches!(
            prepare_bounded_chart(
                &sheet,
                &config,
                ChartLimits {
                    label_bytes: label_bytes - 1,
                    ..limits
                }
            ),
            Err(ChartError::LabelLimit)
        ));
        assert!(matches!(
            prepare_bounded_chart(
                &sheet,
                &config,
                ChartLimits {
                    numeric_bytes: "100150200".len() - 1,
                    ..limits
                }
            ),
            Err(ChartError::DataLimit)
        ));
    }

    #[test]
    fn svg_text_normalizes_xml_invalid_characters_in_every_chart_family() {
        let mut sheet = make_test_sheet();
        let sample = "Å😀\t\n\r &<>\u{c}\u{0}\u{fffe}\u{ffff}";
        sheet.set_cell_value(1, 0, sample.into());
        let mut config = budget_test_config();
        config.title = sample.into();
        config.series[0].name = sample.into();
        config.x_axis_label = Some(sample.into());
        config.y_axis_label = Some(sample.into());
        for chart_type in [
            ChartType::Bar,
            ChartType::Column,
            ChartType::Line,
            ChartType::Area,
            ChartType::Pie,
            ChartType::Doughnut,
            ChartType::Scatter,
        ] {
            config.chart_type = chart_type;
            let svg = build_chart(&sheet, &config).unwrap().svg;
            assert!(svg.contains("Å😀\t\n\r &amp;&lt;&gt;\u{fffd}\u{fffd}\u{fffd}\u{fffd}"));
            assert!(!svg.contains(['\u{c}', '\u{0}', '\u{fffe}', '\u{ffff}']));
        }
    }

    #[test]
    fn svg_budget_counts_escaped_text_and_every_chart_family() {
        let sheet = make_test_sheet();
        let mut config = budget_test_config();
        for chart_type in [
            ChartType::Bar,
            ChartType::Column,
            ChartType::Line,
            ChartType::Area,
            ChartType::Pie,
            ChartType::Doughnut,
            ChartType::Scatter,
        ] {
            config.chart_type = chart_type;
            let ordinary = build_chart(&sheet, &config).unwrap();
            assert!(ordinary.svg.contains("Sales &amp; Costs"));
            assert!(ordinary.svg.ends_with("</svg>"));

            let exact = ChartLimits {
                svg_bytes: ordinary.svg.len(),
                ..CHART_LIMITS
            };
            let prepared = prepare_bounded_chart(&sheet, &config, exact).unwrap();
            assert_eq!(prepared.render().unwrap().svg, ordinary.svg);

            // The input title fits this budget when counted before escaping.
            let smaller = ChartLimits {
                svg_bytes: exact.svg_bytes - 4,
                ..exact
            };
            let prepared = prepare_bounded_chart(&sheet, &config, smaller).unwrap();
            assert!(matches!(prepared.render(), Err(ChartError::SvgLimit)));

            let mut plain = config.clone();
            plain.title = config.title.replace('&', "+");
            let prepared = prepare_bounded_chart(&sheet, &plain, smaller).unwrap();
            assert_eq!(prepared.render().unwrap().svg.len(), smaller.svg_bytes);
        }
    }

    #[test]
    fn test_extract_chart_data() {
        let sheet = make_test_sheet();
        let config = ChartConfig {
            title: "Sales vs Costs".into(),
            chart_type: ChartType::Bar,
            series: vec![
                ChartSeries {
                    name: "Sales".into(),
                    x_column: 0,
                    y_column: 1,
                    color: None,
                },
                ChartSeries {
                    name: "Costs".into(),
                    x_column: 0,
                    y_column: 2,
                    color: None,
                },
            ],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: Some("Month".into()),
            y_axis_label: Some("Amount".into()),
            legend_position: LegendPosition::Right,
        };

        let data = extract_chart_data(&sheet, &config).unwrap();
        assert_eq!(data.len(), 2);
        assert_eq!(data[0].points.len(), 3);
        assert_eq!(data[0].points[0], ("Jan".to_string(), 100.0));
    }

    #[test]
    fn test_build_bar_chart() {
        let sheet = make_test_sheet();
        let config = ChartConfig {
            title: "Sales".into(),
            chart_type: ChartType::Bar,
            series: vec![ChartSeries {
                name: "Sales".into(),
                x_column: 0,
                y_column: 1,
                color: None,
            }],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::Right,
        };

        let result = build_chart(&sheet, &config).unwrap();
        assert!(result.svg.contains("<svg"));
        assert!(result.svg.contains("</svg>"));
    }

    #[test]
    fn test_build_line_chart() {
        let sheet = make_test_sheet();
        let config = ChartConfig {
            title: "Trend".into(),
            chart_type: ChartType::Line,
            series: vec![ChartSeries {
                name: "Sales".into(),
                x_column: 0,
                y_column: 1,
                color: None,
            }],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::None,
        };

        let result = build_chart(&sheet, &config).unwrap();
        assert!(result.svg.contains("<path"));
    }

    #[test]
    fn test_build_pie_chart() {
        let sheet = make_test_sheet();
        let config = ChartConfig {
            title: "Sales Distribution".into(),
            chart_type: ChartType::Pie,
            series: vec![ChartSeries {
                name: "Sales".into(),
                x_column: 0,
                y_column: 1,
                color: None,
            }],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::Right,
        };

        let result = build_chart(&sheet, &config).unwrap();
        assert!(result.svg.contains("<path"));
    }

    #[test]
    fn test_build_scatter_chart() {
        let sheet = make_test_sheet();
        let config = ChartConfig {
            title: "Scatter".into(),
            chart_type: ChartType::Scatter,
            series: vec![ChartSeries {
                name: "Sales".into(),
                x_column: 0,
                y_column: 1,
                color: None,
            }],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::None,
        };

        let result = build_chart(&sheet, &config).unwrap();
        assert!(result.svg.contains("circle"));
    }

    #[test]
    fn test_build_area_chart() {
        let sheet = make_test_sheet();
        let config = ChartConfig {
            title: "Area".into(),
            chart_type: ChartType::Area,
            series: vec![ChartSeries {
                name: "Sales".into(),
                x_column: 0,
                y_column: 1,
                color: None,
            }],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::None,
        };

        let result = build_chart(&sheet, &config).unwrap();
        assert!(result.svg.contains("fill-opacity"));
    }

    #[test]
    fn test_build_doughnut_chart() {
        let sheet = make_test_sheet();
        let config = ChartConfig {
            title: "Doughnut".into(),
            chart_type: ChartType::Doughnut,
            series: vec![ChartSeries {
                name: "Sales".into(),
                x_column: 0,
                y_column: 1,
                color: None,
            }],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::Right,
        };

        let result = build_chart(&sheet, &config).unwrap();
        assert!(result.svg.contains("<path"));
    }

    #[test]
    fn test_no_series_error() {
        let sheet = make_test_sheet();
        let config = ChartConfig {
            title: "Empty".into(),
            chart_type: ChartType::Bar,
            series: vec![],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::None,
        };

        let result = build_chart(&sheet, &config);
        assert!(result.is_err());
    }

    #[test]
    fn test_no_numeric_data_error() {
        let mut sheet = Sheet::new("Data");
        sheet.set_cell_value(0, 0, "Label".into());
        sheet.set_cell_value(0, 1, "Value".into());
        sheet.set_cell_value(1, 0, "A".into());
        sheet.set_cell_value(1, 1, "not_a_number".into());

        let config = ChartConfig {
            title: "Test".into(),
            chart_type: ChartType::Bar,
            series: vec![ChartSeries {
                name: "Value".into(),
                x_column: 0,
                y_column: 1,
                color: None,
            }],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 1,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::None,
        };

        let result = build_chart(&sheet, &config);
        assert!(result.is_err());
    }

    fn sample_chart_object(chart_type: ChartType) -> ChartObject {
        ChartObject {
            title: Some("Sales".into()),
            chart_type,
            anchor: ChartAnchor::new(0, 0, 14, 7),
            series: vec![ChartObjectSeries {
                name_ref: Some("Sheet1!$B$1".into()),
                category_ref: Some("Sheet1!$A$2:$A$4".into()),
                value_ref: Some("Sheet1!$B$2:$B$4".into()),
            }],
            legend_position: LegendPosition::Right,
        }
    }

    #[test]
    fn validate_accepts_a_supported_chart_with_a_series() {
        for chart_type in [
            ChartType::Bar,
            ChartType::Column,
            ChartType::Line,
            ChartType::Pie,
            ChartType::Area,
            ChartType::Doughnut,
        ] {
            let label = format!("{chart_type:?}");
            assert!(
                sample_chart_object(chart_type)
                    .validate(1_000_000, 16_384)
                    .is_ok(),
                "{label} should validate"
            );
        }
    }

    #[test]
    fn validate_rejects_a_chart_without_series() {
        let mut chart = sample_chart_object(ChartType::Line);
        chart.series.clear();
        assert_eq!(
            chart.validate(1_000_000, 16_384),
            Err(ChartObjectError::NoSeries)
        );
    }

    #[test]
    fn validate_rejects_unsupported_scatter_type() {
        let chart = sample_chart_object(ChartType::Scatter);
        assert_eq!(
            chart.validate(1_000_000, 16_384),
            Err(ChartObjectError::UnsupportedType)
        );
    }

    #[test]
    fn validate_rejects_an_anchor_outside_workbook_bounds() {
        let mut chart = sample_chart_object(ChartType::Column);
        chart.anchor.to_col = 16_384;
        assert_eq!(
            chart.validate(1_000_000, 16_384),
            Err(ChartObjectError::AnchorOutOfRange)
        );
    }

    #[test]
    fn chart_object_round_trips_through_json() {
        let chart = sample_chart_object(ChartType::Column);
        let json = serde_json::to_string(&chart).unwrap();
        let restored: ChartObject = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, chart);
    }

    #[test]
    fn one_cell_and_absolute_anchor_constructors_record_their_kind() {
        let one = ChartAnchor::one_cell(3, 2, 1_828_800, 1_371_600);
        assert_eq!(one.kind, ChartAnchorKind::OneCell);
        assert_eq!((one.from_row, one.from_col), (3, 2));
        assert_eq!((one.ext_cx, one.ext_cy), (1_828_800, 1_371_600));

        let abs = ChartAnchor::absolute(0, 0, 914_400, 914_400);
        assert_eq!(abs.kind, ChartAnchorKind::Absolute);
        // Absolute anchors are pinned by EMU coordinates, not cells, so they
        // validate regardless of the marker fields.
        assert!(abs.validate(1_000_000, 16_384).is_ok());
    }

    #[test]
    fn sanitize_chart_color_accepts_safe_values_and_rejects_breakout() {
        assert_eq!(sanitize_chart_color("#4285F4", "#000000"), "#4285F4");
        assert_eq!(sanitize_chart_color("#fff", "#000000"), "#fff");
        assert_eq!(
            sanitize_chart_color("rgb(1, 2, 3)", "#000000"),
            "rgb(1, 2, 3)"
        );
        assert_eq!(
            sanitize_chart_color("rgba(1,2,3,0.5)", "#000000"),
            "rgba(1,2,3,0.5)"
        );
        assert_eq!(sanitize_chart_color("red", "#000000"), "red");

        // Attribute breakout attempts must fall back, never reach the SVG.
        let breakout = "red\" onload=\"alert(1)";
        assert_eq!(sanitize_chart_color(breakout, "#000000"), "#000000");
        assert_eq!(
            sanitize_chart_color("<script>alert(1)</script>", "#000000"),
            "#000000"
        );
        assert_eq!(sanitize_chart_color("", "#EA4335"), "#EA4335");
    }

    #[test]
    fn build_chart_falls_back_when_a_series_color_is_unsafe() {
        let sheet = make_test_sheet();
        let config = ChartConfig {
            title: "Tainted".into(),
            chart_type: ChartType::Bar,
            series: vec![ChartSeries {
                name: "Sales".into(),
                x_column: 0,
                y_column: 1,
                color: Some("blue\" onclick=\"x".into()),
            }],
            header_row: 0,
            data_start_row: 1,
            data_end_row: 3,
            x_axis_label: None,
            y_axis_label: None,
            legend_position: LegendPosition::None,
        };

        let result = build_chart(&sheet, &config).unwrap();
        assert!(!result.svg.contains("onclick"));
        assert!(result.svg.contains("#4285F4"));
    }
}
