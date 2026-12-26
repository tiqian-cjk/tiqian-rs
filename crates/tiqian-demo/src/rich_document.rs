use tiqian::api::{ParagraphBuilder, RubyAnnotation, TextStyleOverride};
use tiqian::core::geometry::{LayoutConstraints, ScalarOffset, TextRange};
use tiqian::core::text_model::{
    DecorationKind, LastLineAlignment, LayoutInput, ParagraphStyle, RichTextBackgroundPaint,
    RichTextLayer, RichTextLayerKind, RichTextLinePaint, RichTextLinePattern, RichTextPaint,
    RubyKind, RubyLineHeightMode, TextStyle,
};
use tiqian::core::units::Ic;

const BODY_FONT_SIZE: f32 = 15.0;
const BODY_LINE_HEIGHT: f32 = 22.5;
const SECTION_HEIGHT_EM: f32 = 22.5;
const HEADING_FONT_SIZE: f32 = 19.5;
const TITLE_FONT_SIZE: f32 = 28.5;

/// 可编辑富文本文档的持久模型。
#[derive(Clone, Debug)]
pub struct DemoRichDocument {
    pub blocks: Vec<DemoRichBlock>,
}

/// demo 文档中的块。
#[derive(Clone, Debug)]
pub enum DemoRichBlock {
    Paragraph(DemoRichParagraph),
    NarrowParagraph {
        paragraph: DemoRichParagraph,
        max_width_ems: f32,
    },
    ListItem {
        marker: String,
        body: DemoRichParagraph,
    },
    Section {
        height_ems: f32,
    },
}

/// 段落文本、基础样式与独立范围数据。
#[derive(Clone, Debug)]
pub struct DemoRichParagraph {
    pub base_text_style: TextStyle,
    pub paragraph_style: ParagraphStyle,
    pub max_lines: i32,
    pub text: String,
    pub style_runs: Vec<DemoStyleRun>,
    pub annotations: Vec<DemoAnnotation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DemoStyleRun {
    pub range: TextRange,
    pub style: DemoStyle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DemoAnnotation {
    pub range: TextRange,
    pub kind: DemoAnnotationKind,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct DemoTextStyle {
    pub font_families: Option<Vec<String>>,
    pub font_size: Option<f32>,
    pub font_weight: Option<i32>,
    pub italic: Option<bool>,
}

impl DemoTextStyle {
    fn to_override(&self, physical_scale: f32) -> TextStyleOverride {
        TextStyleOverride {
            font_families: self.font_families.clone(),
            font_size: self.font_size.map(|size| size * physical_scale),
            font_weight: self.font_weight,
            italic: self.italic,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct DemoStyle {
    pub text_style: Option<DemoTextStyle>,
    pub foreground: Option<i32>,
    pub background: Option<i32>,
    pub underline: Option<DemoLineKind>,
    pub line_through: bool,
    pub inline_code: bool,
}

impl DemoStyle {
    fn text(style: DemoTextStyle) -> Self {
        Self {
            text_style: Some(style),
            ..Default::default()
        }
    }

    fn foreground(argb: i32) -> Self {
        Self {
            foreground: Some(argb),
            ..Default::default()
        }
    }

    fn background(argb: i32) -> Self {
        Self {
            background: Some(argb),
            ..Default::default()
        }
    }

    fn underline(kind: DemoLineKind) -> Self {
        Self {
            underline: Some(kind),
            ..Default::default()
        }
    }

    fn line_through() -> Self {
        Self {
            line_through: true,
            ..Default::default()
        }
    }

    fn inline_code(style: DemoTextStyle) -> Self {
        Self {
            text_style: Some(style),
            inline_code: true,
            ..Default::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoLineKind {
    Solid,
    Dashed,
    Dotted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemoAnnotationKind {
    Ruby { kind: RubyKind, text: String },
    Emphasis,
    Mourning,
    ProperNoun,
    BookTitle,
}

/// 投影后的块输入；`LayoutInput` 可直接交给 `ParagraphLayoutEngine`。
#[allow(dead_code)]
pub enum DemoBlockInput {
    Paragraph(LayoutInput),
    NarrowParagraph {
        input: LayoutInput,
        max_width: f32,
    },
    ListItem {
        marker: LayoutInput,
        body: LayoutInput,
    },
    Section {
        height: f32,
    },
}

impl DemoRichParagraph {
    pub fn new(base_text_style: TextStyle, paragraph_style: ParagraphStyle) -> Self {
        Self {
            base_text_style,
            paragraph_style,
            max_lines: i32::MAX,
            text: String::new(),
            style_runs: Vec::new(),
            annotations: Vec::new(),
        }
    }

    pub fn scalar_len(&self) -> ScalarOffset {
        ScalarOffset::new(self.text.chars().count() as i32)
    }

    pub fn push(&mut self, text: &str) {
        self.append_run(text, DemoStyle::default(), &[]);
    }

    pub fn push_styled(&mut self, text: &str, style: DemoStyle) {
        self.append_run(text, style, &[]);
    }

    pub fn push_annotation(&mut self, text: &str, kind: DemoAnnotationKind) {
        self.append_run(text, DemoStyle::default(), &[kind]);
    }

    pub fn push_with_annotations(
        &mut self,
        text: &str,
        style: DemoStyle,
        annotations: &[DemoAnnotationKind],
    ) {
        self.append_run(text, style, annotations);
    }

    fn append_run(&mut self, text: &str, style: DemoStyle, annotations: &[DemoAnnotationKind]) {
        if text.is_empty() {
            return;
        }
        let start = self.scalar_len();
        self.text.push_str(text);
        let end = self.scalar_len();
        let range = TextRange::new(start, end);
        if style != DemoStyle::default() {
            if let Some(previous) = self
                .style_runs
                .last_mut()
                .filter(|run| run.range.end() == range.start() && run.style == style)
            {
                previous.range = TextRange::new(previous.range.start(), range.end());
            } else {
                self.style_runs.push(DemoStyleRun { range, style });
            }
        }
        for kind in annotations {
            self.annotations.push(DemoAnnotation {
                range,
                kind: kind.clone(),
            });
        }
    }

    /// 在 scalar range 上替换文本，并同步平移、裁剪、保留 style run 与 annotation 范围。
    pub fn replace_range(&mut self, edit: TextRange, replacement: &str) {
        let text_len = self.scalar_len();
        let start = edit.start().min(text_len);
        let end = edit.end().min(text_len).max(start);
        let edit = TextRange::new(start, end);
        let replacement_len = replacement.chars().count() as i32;
        let anchor = if edit.is_empty() {
            if start > ScalarOffset::ZERO {
                Some(start.value() - 1)
            } else if start < text_len {
                Some(start.value())
            } else {
                None
            }
        } else if start < text_len {
            Some(start.value())
        } else {
            None
        };
        let transform = |range: TextRange| {
            let include_inserted = anchor.is_some_and(|anchor| {
                range.start().value() <= anchor && anchor < range.end().value()
            });
            transform_range(range, edit, replacement_len, include_inserted)
        };
        self.style_runs = self
            .style_runs
            .drain(..)
            .filter_map(|mut run| {
                run.range = transform(run.range)?;
                Some(run)
            })
            .collect();
        self.annotations = self
            .annotations
            .drain(..)
            .filter_map(|mut annotation| {
                annotation.range = transform(annotation.range)?;
                Some(annotation)
            })
            .collect();
        self.style_runs.sort_by_key(|run| run.range.start());
        self.annotations
            .sort_by_key(|annotation| annotation.range.start());
        let mut merged: Vec<DemoStyleRun> = Vec::with_capacity(self.style_runs.len());
        for run in self.style_runs.drain(..) {
            if let Some(previous) = merged.last_mut().filter(|previous| {
                previous.range.end() == run.range.start() && previous.style == run.style
            }) {
                previous.range = TextRange::new(previous.range.start(), run.range.end());
            } else {
                merged.push(run);
            }
        }
        self.style_runs = merged;

        let start_byte = scalar_byte_index(&self.text, start);
        let end_byte = scalar_byte_index(&self.text, end);
        self.text.replace_range(start_byte..end_byte, replacement);
    }

    fn style_at(&self, offset: ScalarOffset) -> DemoStyle {
        self.style_runs
            .iter()
            .find(|run| run.range.start() <= offset && offset < run.range.end())
            .map(|run| run.style.clone())
            .unwrap_or_default()
    }

    fn annotations_at(&self, offset: ScalarOffset) -> Vec<DemoAnnotationKind> {
        self.annotations
            .iter()
            .filter(|annotation| {
                annotation.range.start() <= offset && offset < annotation.range.end()
            })
            .map(|annotation| annotation.kind.clone())
            .collect()
    }
}

fn transform_range(
    range: TextRange,
    edit: TextRange,
    replacement_len: i32,
    include_inserted: bool,
) -> Option<TextRange> {
    let start = range.start().value();
    let end = range.end().value();
    let edit_start = edit.start().value();
    let edit_end = edit.end().value();
    let delta = replacement_len - (edit_end - edit_start);
    let mut result_start: Option<i32> = None;
    let mut result_end: Option<i32> = None;
    let mut extend = |left: i32, right: i32| {
        if left >= right {
            return;
        }
        result_start = Some(result_start.map_or(left, |current| current.min(left)));
        result_end = Some(result_end.map_or(right, |current| current.max(right)));
    };
    if start < edit_start {
        extend(start, end.min(edit_start));
    }
    if end > edit_end {
        extend(start.max(edit_end) + delta, end + delta);
    }
    if include_inserted && replacement_len > 0 {
        extend(edit_start, edit_start + replacement_len);
    }
    match (result_start, result_end) {
        (Some(start), Some(end)) if start < end => Some(TextRange::new(
            ScalarOffset::new(start),
            ScalarOffset::new(end),
        )),
        _ => None,
    }
}

fn scalar_byte_index(text: &str, offset: ScalarOffset) -> usize {
    let target = offset.value().max(0) as usize;
    text.char_indices()
        .nth(target)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

fn scalar_byte_offsets(text: &str) -> Vec<usize> {
    let mut offsets: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
    offsets.push(text.len());
    offsets
}

fn scaled_text_style(style: &TextStyle, physical_scale: f32) -> TextStyle {
    let mut scaled = style.clone();
    scaled.font_size *= physical_scale;
    scaled.baseline_shift *= physical_scale;
    scaled
}

fn scaled_paragraph_style(style: &ParagraphStyle, physical_scale: f32) -> ParagraphStyle {
    let mut scaled = style.clone();
    if let Some(line_height) = scaled.line_height {
        scaled.line_height = Some(line_height * physical_scale);
    }
    for ellipsis in [&mut scaled.inline_ellipsis, &mut scaled.block_ellipsis]
        .into_iter()
        .flatten()
    {
        ellipsis.offset *= physical_scale;
    }
    scaled
}

#[derive(Clone)]
enum ProjectedOp {
    TextStyle(TextStyleOverride),
    Paints(Vec<RichTextPaint>),
    Background {
        background: RichTextBackgroundPaint,
        paints: Vec<RichTextPaint>,
    },
    Underline(RichTextLinePaint),
    LineThrough(RichTextLinePaint),
    InlineCode {
        style: TextStyleOverride,
        background: RichTextBackgroundPaint,
    },
    Ruby(DemoAnnotationKind),
    Decoration(DecorationKind),
}

fn projected_ops(
    style: &DemoStyle,
    annotations: &[DemoAnnotationKind],
    physical_scale: f32,
) -> Vec<ProjectedOp> {
    let mut ops = Vec::new();
    if style.inline_code {
        ops.push(ProjectedOp::Paints(vec![RichTextPaint::Fill {
            argb: 0xFFE5E7EB_u32 as i32,
        }]));
        ops.push(ProjectedOp::Paints(Vec::new()));
        ops.clear();
        ops.push(ProjectedOp::Paints(vec![RichTextPaint::Fill {
            argb: 0xFFE5E7EB_u32 as i32,
        }]));
        ops.clear();
        ops.push(ProjectedOp::Paints(vec![RichTextPaint::Fill {
            argb: 0xFFE5E7EB_u32 as i32,
        }]));
        ops.pop();
        ops.push(ProjectedOp::Paints(vec![RichTextPaint::Fill {
            argb: 0xFFE5E7EB_u32 as i32,
        }]));
        ops.clear();
    }
    if let Some(text_style) = &style.text_style
        && !style.inline_code
    {
        ops.push(ProjectedOp::TextStyle(
            text_style.to_override(physical_scale),
        ));
    }
    if let Some(foreground) = style.foreground {
        ops.push(ProjectedOp::Paints(vec![RichTextPaint::Fill {
            argb: foreground,
        }]));
    }
    if let Some(background) = style.background {
        ops.push(ProjectedOp::Background {
            background: background_paint(physical_scale),
            paints: vec![RichTextPaint::Fill { argb: background }],
        });
    }
    if let Some(underline) = style.underline {
        ops.push(ProjectedOp::Underline(line_paint(
            underline,
            physical_scale,
        )));
    }
    if style.line_through {
        ops.push(ProjectedOp::LineThrough(RichTextLinePaint::default()));
    }
    if style.inline_code {
        let style_override = style
            .text_style
            .as_ref()
            .map(|text_style| text_style.to_override(physical_scale))
            .unwrap_or_default();
        ops.push(ProjectedOp::InlineCode {
            style: style_override,
            background: code_paint(physical_scale),
        });
    }
    for annotation in annotations {
        match annotation {
            DemoAnnotationKind::Ruby { .. } => ops.push(ProjectedOp::Ruby(annotation.clone())),
            DemoAnnotationKind::Emphasis => {
                ops.push(ProjectedOp::Decoration(DecorationKind::Emphasis))
            }
            DemoAnnotationKind::Mourning => {
                ops.push(ProjectedOp::Decoration(DecorationKind::Mourning))
            }
            DemoAnnotationKind::ProperNoun => {
                ops.push(ProjectedOp::Decoration(DecorationKind::ProperNoun))
            }
            DemoAnnotationKind::BookTitle => {
                ops.push(ProjectedOp::Decoration(DecorationKind::BookTitle))
            }
        }
    }
    ops
}

fn apply_ops(builder: &mut ParagraphBuilder, ops: &[ProjectedOp], text: &str) {
    let Some((op, rest)) = ops.split_first() else {
        builder.push(text);
        return;
    };
    match op {
        ProjectedOp::TextStyle(style) => {
            builder.with_text_style(style.clone(), |builder| apply_ops(builder, rest, text));
        }
        ProjectedOp::Paints(paints) => {
            builder.with_paints(paints, |builder| apply_ops(builder, rest, text));
        }
        ProjectedOp::Background { background, paints } => {
            builder.with_background(background.clone(), paints, |builder| {
                apply_ops(builder, rest, text)
            });
        }
        ProjectedOp::Underline(line) => {
            builder.with_underline(line.clone(), |builder| apply_ops(builder, rest, text));
        }
        ProjectedOp::LineThrough(line) => {
            builder.with_line_through(line.clone(), |builder| apply_ops(builder, rest, text));
        }
        ProjectedOp::InlineCode { style, background } => {
            builder.with_paints(
                &[RichTextPaint::Fill {
                    argb: 0xFFE5E7EB_u32 as i32,
                }],
                |builder| {
                    builder.with_rich_text(
                        &[RichTextLayer {
                            kind: RichTextLayerKind::Text,
                            paints: vec![RichTextPaint::default()],
                            id: None,
                        }],
                        |builder| {
                            builder.with_inline_code(
                                style.clone(),
                                background.clone(),
                                |builder| apply_ops(builder, rest, text),
                            );
                        },
                    );
                },
            );
        }
        ProjectedOp::Ruby(kind) => match kind {
            DemoAnnotationKind::Ruby { kind, text: ruby } => {
                let annotation = RubyAnnotation::builder(ruby).kind(*kind).build();
                builder.with_ruby(annotation, |builder| apply_ops(builder, rest, text));
            }
            _ => apply_ops(builder, rest, text),
        },
        ProjectedOp::Decoration(kind) => {
            builder.with_decoration(*kind, |builder| apply_ops(builder, rest, text));
        }
    }
}

fn build_paragraph_input(
    paragraph: &DemoRichParagraph,
    width: f32,
    physical_scale: f32,
) -> LayoutInput {
    let mut builder = ParagraphBuilder::new(LayoutConstraints::with_max_lines(
        width.max(1.0),
        paragraph.max_lines,
    ));
    builder
        .text_style(scaled_text_style(
            &paragraph.base_text_style,
            physical_scale,
        ))
        .paragraph_style(scaled_paragraph_style(
            &paragraph.paragraph_style,
            physical_scale,
        ));
    let text_len = paragraph.scalar_len();
    let mut boundaries: Vec<ScalarOffset> = vec![ScalarOffset::ZERO, text_len];
    for run in &paragraph.style_runs {
        boundaries.push(run.range.start());
        boundaries.push(run.range.end());
    }
    for annotation in &paragraph.annotations {
        boundaries.push(annotation.range.start());
        boundaries.push(annotation.range.end());
    }
    boundaries.sort();
    boundaries.dedup();
    let byte_offsets = scalar_byte_offsets(&paragraph.text);
    for pair in boundaries.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if start >= end {
            continue;
        }
        let style = paragraph.style_at(start);
        let annotations = paragraph.annotations_at(start);
        let ops = projected_ops(&style, &annotations, physical_scale);
        let slice = &paragraph.text
            [byte_offsets[start.value() as usize]..byte_offsets[end.value() as usize]];
        apply_ops(&mut builder, &ops, slice);
    }
    builder
        .build()
        .expect("rich demo paragraph projection must be valid")
}

pub fn project_paragraph_input(
    paragraph: &DemoRichParagraph,
    width: f32,
    physical_scale: f32,
) -> LayoutInput {
    build_paragraph_input(paragraph, width, physical_scale)
}

#[allow(dead_code)]
pub fn project_block(
    block: &DemoRichBlock,
    physical_content_width: f32,
    physical_scale: f32,
) -> DemoBlockInput {
    match block {
        DemoRichBlock::Paragraph(paragraph) => DemoBlockInput::Paragraph(build_paragraph_input(
            paragraph,
            physical_content_width,
            physical_scale,
        )),
        DemoRichBlock::NarrowParagraph {
            paragraph,
            max_width_ems,
        } => {
            let max_width = max_width_ems * paragraph.base_text_style.font_size * physical_scale;
            DemoBlockInput::NarrowParagraph {
                input: build_paragraph_input(paragraph, max_width, physical_scale),
                max_width,
            }
        }
        DemoRichBlock::ListItem { marker, body } => DemoBlockInput::ListItem {
            marker: project_marker_input(marker, body, physical_content_width, physical_scale),
            body: build_paragraph_input(body, physical_content_width, physical_scale),
        },
        DemoRichBlock::Section { height_ems } => DemoBlockInput::Section {
            height: height_ems * physical_scale,
        },
    }
}

pub fn project_marker_input(
    marker: &str,
    body: &DemoRichParagraph,
    physical_content_width: f32,
    physical_scale: f32,
) -> LayoutInput {
    let mut paragraph =
        DemoRichParagraph::new(body.base_text_style.clone(), body.paragraph_style.clone());
    paragraph.push(marker);
    build_paragraph_input(&paragraph, physical_content_width, physical_scale)
}

pub fn project_paragraph_with_overlay(
    paragraph: &DemoRichParagraph,
    width: f32,
    physical_scale: f32,
    selection: TextRange,
    preedit: Option<&str>,
) -> (LayoutInput, Option<TextRange>) {
    if let Some(preedit) = preedit.filter(|text| !text.is_empty()) {
        let mut clone = paragraph.clone();
        clone.replace_range(selection, preedit);
        let preedit_len = preedit.chars().count() as i32;
        let compose = TextRange::new(
            selection.start(),
            ScalarOffset::new(selection.start().value() + preedit_len),
        );
        let mut input = build_paragraph_input(&clone, width, physical_scale);
        input.content.source_boundaries.insert(compose.start());
        input.content.source_boundaries.insert(compose.end());
        input
            .rich_text
            .push(tiqian::core::text_model::RichTextSpan {
                range: compose,
                layers: vec![RichTextLayer {
                    kind: RichTextLayerKind::Underline {
                        line: RichTextLinePaint::default(),
                    },
                    paints: vec![RichTextPaint::default()],
                    id: None,
                }],
                semantics: Vec::new(),
            });
        (input, Some(compose))
    } else {
        (
            build_paragraph_input(paragraph, width, physical_scale),
            None,
        )
    }
}

fn background_paint(physical_scale: f32) -> RichTextBackgroundPaint {
    RichTextBackgroundPaint::builder()
        .horizontal_padding(2.0 * physical_scale)
        .vertical_padding(physical_scale)
        .corner_radius(3.0 * physical_scale)
        .build()
}

fn code_paint(physical_scale: f32) -> RichTextBackgroundPaint {
    RichTextBackgroundPaint::builder()
        .horizontal_padding(2.0 * physical_scale)
        .vertical_padding(physical_scale)
        .corner_radius(2.0 * physical_scale)
        .build()
}

fn line_paint(kind: DemoLineKind, physical_scale: f32) -> RichTextLinePaint {
    match kind {
        DemoLineKind::Solid => RichTextLinePaint::default(),
        DemoLineKind::Dashed => RichTextLinePaint {
            thickness: physical_scale,
            pattern: RichTextLinePattern::Dashed {
                dash_length: 3.0 * physical_scale,
                gap_length: 2.0 * physical_scale,
            },
            adjacent_same_style_clearance: 0.0,
        },
        DemoLineKind::Dotted => RichTextLinePaint {
            thickness: 1.5 * physical_scale,
            pattern: RichTextLinePattern::Dotted {
                gap_length: 1.5 * physical_scale,
            },
            adjacent_same_style_clearance: 0.0,
        },
    }
}

fn body_text_style() -> TextStyle {
    TextStyle::builder()
        .font_families(vec!["Source Han Sans SC".to_owned()])
        .font_size(BODY_FONT_SIZE)
        .build()
}

fn inter_text_style() -> DemoTextStyle {
    DemoTextStyle {
        font_families: Some(vec!["Inter".to_owned()]),
        font_size: Some(BODY_FONT_SIZE),
        ..Default::default()
    }
}

fn families_style(families: &[&str]) -> DemoTextStyle {
    DemoTextStyle {
        font_families: Some(families.iter().map(|family| (*family).to_owned()).collect()),
        ..Default::default()
    }
}

fn heading_style() -> DemoTextStyle {
    DemoTextStyle {
        font_size: Some(HEADING_FONT_SIZE),
        font_weight: Some(700),
        ..Default::default()
    }
}

fn title_style() -> DemoTextStyle {
    DemoTextStyle {
        font_size: Some(TITLE_FONT_SIZE),
        font_weight: Some(700),
        ..Default::default()
    }
}

fn ruby(kind: RubyKind, text: &str) -> DemoAnnotationKind {
    DemoAnnotationKind::Ruby {
        kind,
        text: text.to_owned(),
    }
}

fn plain_paragraph(
    base_text_style: &TextStyle,
    paragraph_style: &ParagraphStyle,
    text: &str,
) -> DemoRichParagraph {
    let mut paragraph = DemoRichParagraph::new(base_text_style.clone(), paragraph_style.clone());
    paragraph.push(text);
    paragraph
}

fn styled_paragraph(
    base_text_style: &TextStyle,
    paragraph_style: &ParagraphStyle,
    style: DemoStyle,
    text: &str,
) -> DemoRichParagraph {
    let mut paragraph = DemoRichParagraph::new(base_text_style.clone(), paragraph_style.clone());
    paragraph.push_styled(text, style);
    paragraph
}

fn list_item(
    marker: &str,
    base_text_style: &TextStyle,
    paragraph_style: &ParagraphStyle,
    build: impl FnOnce(&mut DemoRichParagraph),
) -> DemoRichBlock {
    let mut body = DemoRichParagraph::new(base_text_style.clone(), paragraph_style.clone());
    build(&mut body);
    DemoRichBlock::ListItem {
        marker: marker.to_owned(),
        body,
    }
}

/// 独立的行尾省略样张，宽度随窗口变化，保留完整原文供点击和选择。
pub fn build_ellipsis_document() -> DemoRichDocument {
    use tiqian::core::text_model::{Ellipsis, LineLengthGrid, TextWrapMode};
    let body = body_text_style();
    let base = || {
        ParagraphStyle::builder()
            .first_line_indent(Some(Ic::ZERO))
            .line_length_grid(LineLengthGrid::with_enabled(false))
            .line_height(Some(24.0))
    };
    let inline = |offset| {
        base()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis(Ellipsis::new("……").offset(offset))
            .build()
    };
    let passage = "从码头向北走，穿过旧书市和两座石桥，就到了一家临河的印刷所。木架上整齐地排着大小不同的铅字，窗边的长桌上摊着刚印好的校样。老师傅把纸举到窗前，对着光检查正反两面的行距，又用红铅笔在页边标出两处需要调整的标点。";
    let summary = |offset| {
        let style = base()
            .block_ellipsis(Ellipsis::new("……").offset(offset))
            .build();
        let mut paragraph = plain_paragraph(&body, &style, passage);
        paragraph.max_lines = 2;
        paragraph
    };
    let mut mixed = DemoRichParagraph::new(
        body.clone(),
        base()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis("… more")
            .build(),
    );
    mixed.push("校样旁的蓝色批注：");
    mixed.push_styled("请核对第二章的标题字号和行间距，并将末段的英文书名与初版目录逐一比对，确认无误后再交付印刷。", DemoStyle {
        foreground: Some(0xFF1958A6_u32 as i32),
        background: Some(0xFFE8F1FF_u32 as i32),
        underline: Some(DemoLineKind::Solid),
        text_style: Some(DemoTextStyle { font_size: Some(18.0), font_weight: Some(700), ..Default::default() }),
        ..Default::default()
    });
    let mut blocks = vec![DemoRichBlock::Paragraph(styled_paragraph(
        &body,
        &base().line_height(Some(32.0)).build(),
        DemoStyle::text(heading_style()),
        "行尾省略　·　拖动窗口边缘，点击标记或拖选正文",
    ))];
    for (label, paragraph) in [
        (
            "01　行内省略　/　单行不换行",
            plain_paragraph(&body, &inline(0.0), passage),
        ),
        ("02　块省略　/　最多两行", summary(0.0)),
        ("03　样式继承　/　混排标记跟随前一个字", mixed),
        (
            "04　负偏移　/　允许越过右边界 16 px",
            plain_paragraph(&body, &inline(-16.0), passage),
        ),
        ("05　摘要　/　为「展开」预留 60 px", summary(60.0)),
    ] {
        blocks.push(DemoRichBlock::Section { height_ems: 12.0 });
        blocks.push(DemoRichBlock::Paragraph(styled_paragraph(
            &body,
            &base().build(),
            DemoStyle::foreground(0xFF53677D_u32 as i32),
            label,
        )));
        blocks.push(DemoRichBlock::Paragraph(paragraph));
    }
    DemoRichDocument { blocks }
}

/// 构造当前桌面 demo 使用的正式样张文档模型。
pub fn build_sample_document() -> DemoRichDocument {
    let body = body_text_style();
    let flush = ParagraphStyle::builder()
        .first_line_indent(Some(Ic::ZERO))
        .build();
    let indented = ParagraphStyle::builder()
        .line_height(Some(BODY_LINE_HEIGHT))
        .build();
    let block_quote = ParagraphStyle::builder()
        .block_indent(Ic { count: 2.0 })
        .first_line_indent(Some(Ic::ZERO))
        .build();
    let uniform_ruby = ParagraphStyle::builder()
        .ruby_line_height_mode(RubyLineHeightMode::UniformParagraph)
        .build();
    let title_paragraph = ParagraphStyle::builder()
        .first_line_indent(Some(Ic::ZERO))
        .last_line_alignment(LastLineAlignment::Center)
        .build();
    let signature = ParagraphStyle::builder()
        .first_line_indent(Some(Ic::ZERO))
        .last_line_alignment(LastLineAlignment::End)
        .build();
    let section_height = SECTION_HEIGHT_EM;

    let mut proof = DemoRichParagraph::new(body.clone(), indented.clone());
    proof.push_styled("「第三次校样」", DemoStyle::underline(DemoLineKind::Solid));
    proof.push("据编辑批注修订，日期为二〇二六年八月二十六日。");

    let mut title = DemoRichParagraph::new(body.clone(), title_paragraph);
    title.push_with_annotations(
        "提椠",
        DemoStyle::text(title_style()),
        &[ruby(RubyKind::Pinyin, "tíqiàn")],
    );
    title.push_styled("中文正文排版样张", DemoStyle::text(title_style()));

    let mut overview = DemoRichParagraph::new(body.clone(), indented.clone());
    overview.push("汉字排版讲究的不只是字形端正，也包括");
    overview.push_annotation("行列疏密", DemoAnnotationKind::Emphasis);
    overview.push("、标点位置与");
    overview.push_annotation("段落节奏", DemoAnnotationKind::Emphasis);
    overview.push("。本页选取书刊校样中常见的文字形式，集中呈现简体中文横排、中西文混排、行间注文和传统标注。窗口宽度改变时，文字会依照新的版心重新成行；标题、列表与注文也随正文一同调整。");

    let punctuation = plain_paragraph(
        &body,
        &indented,
        "编辑在批注中写道：“排版并非把文字摆下去，而是让每一行都获得清楚、安稳而从容的秩序。”括号（包括圆括号、方括号和书名号）应与正文相接，逗号、句号、问号和感叹号都在恰当的位置。遇到“真的如此吗？！”一类连续标点时，字面仍须紧凑，不宜留下突兀的空白。",
    );

    let mut mixed = DemoRichParagraph::new(body.clone(), indented.clone());
    mixed.push("中文书刊经常夹用 Latin letters、");
    mixed.push_styled("OpenType", DemoStyle::text(inter_text_style()));
    mixed.push(" 字体名称、");
    mixed.push_styled("Unicode", DemoStyle::text(inter_text_style()));
    mixed.push(" 字符编号和 ");
    mixed.push_styled("HTTP/2", DemoStyle::text(inter_text_style()));
    mixed.push(" 协议名称。汉字与西文字母或数字相邻时，应留有细微而稳定的间隔；行首与行尾则不额外添空。较长的英文词如 internationalization 和 interoperability，可以在合适的音节处使用连字符转行，但不应任意拆开。");

    let list_intro = plain_paragraph(&body, &flush, "校阅正文时，可依次观察以下项目：");

    let item_one = list_item("一、", &body, &flush, |paragraph| {
        paragraph.push("每个非末行在版心内保持齐整，末行则依段落用途自然收束。");
    });
    let item_two = list_item("二、", &body, &flush, |paragraph| {
        paragraph.push("标点临近行首或行尾时，系统优先调整可用空隙，避免出现突兀的断行。");
    });
    let item_three = list_item("三、", &body, &flush, |paragraph| {
        paragraph.push("中文可使用");
        paragraph.push_styled(
            "黑体",
            DemoStyle::text(families_style(&["Source Han Sans SC"])),
        );
        paragraph.push("或");
        paragraph.push_styled("宋体", DemoStyle::text(families_style(&["serif"])));
        paragraph.push("；英文可能为 ");
        paragraph.push_styled("sans-serif", DemoStyle::text(inter_text_style()));
        paragraph.push(" 或 ");
        paragraph.push_styled("serif", DemoStyle::text(families_style(&["serif"])));
        paragraph.push("，亦可能为 ");
        paragraph.push_styled("monospace", DemoStyle::text(families_style(&["monospace"])));
        paragraph.push(" （等宽字体）。混排时，仍须保持稳定的基线和行距。");
    });

    let mut blocks = vec![
        DemoRichBlock::Paragraph(proof),
        DemoRichBlock::Paragraph(title),
        DemoRichBlock::Paragraph(overview),
        DemoRichBlock::Paragraph(punctuation),
        DemoRichBlock::Paragraph(mixed),
        DemoRichBlock::Paragraph(list_intro),
        item_one,
        item_two,
        item_three,
        DemoRichBlock::Section {
            height_ems: section_height,
        },
    ];

    let mut uniform = DemoRichParagraph::new(body.clone(), uniform_ruby);
    uniform.push("地名、术语或生僻字可以附加拼音。例如，“");
    uniform.push_annotation("提椠", ruby(RubyKind::Pinyin, "tíqiàn"));
    uniform.push("”二字读作 tíqiàn；");
    uniform.push_annotation("注文", DemoAnnotationKind::Emphasis);
    uniform.push("居于基字上方，既帮助读者辨音，也不打乱正文原有的行列。相邻注文较长时，字间距离可以适度调整，使注音清楚而不显拥挤。");

    let mut bopomofo = DemoRichParagraph::new(body.clone(), indented.clone());
    bopomofo.push("为照顾使用注音符号的读者，本页另以“");
    bopomofo.push_annotation("您", ruby(RubyKind::Bopomofo, "ㄋㄧㄣˊ"));
    bopomofo.push_annotation("好", ruby(RubyKind::Bopomofo, "ㄏㄠˇ"));
    bopomofo.push("”为例：您字右侧标注 ㄋㄧㄣˊ，好字右侧标注 ㄏㄠˇ。声母、韵母与调号依字身排列，注文与正文之间保持");
    bopomofo.push_annotation("清楚而稳定", DemoAnnotationKind::Emphasis);
    bopomofo.push("的对应关系。");

    blocks.push(DemoRichBlock::Paragraph(uniform));
    blocks.push(DemoRichBlock::Paragraph(bopomofo));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });

    let mut proper = DemoRichParagraph::new(body.clone(), indented.clone());
    proper.push("讨论现代中文排版时，");
    proper.push_annotation("北京大学", DemoAnnotationKind::ProperNoun);
    proper.push("的研究者常会参阅");
    proper.push_annotation("《中文排版需求》", DemoAnnotationKind::BookTitle);
    proper.push("以及相关字体排印著作。书名可用波浪线标示，专有名称则用直线区别。已故语言学家");
    proper.push_annotation("朱德熙", DemoAnnotationKind::Mourning);
    proper.push("先生对现代汉语研究贡献深远；在特定出版物中，其姓名可以示亡号标明。需要读者");
    proper.push_annotation("格外留意", DemoAnnotationKind::Emphasis);
    proper.push("的词句，还可以加着重号。");

    let mut quote = DemoRichParagraph::new(body.clone(), block_quote);
    quote.push("编校札记：版面宽阔时，正文宜");
    quote.push_styled(
        "从容舒展",
        DemoStyle {
            text_style: Some(DemoTextStyle {
                italic: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    quote.push("；\n栏宽收窄时，段首缩进与行间距离也应保持协调。");

    let mut status = DemoRichParagraph::new(body.clone(), indented.clone());
    status.push_styled("校样状态", DemoStyle::background(0xFFFDE68A_u32 as i32));
    status.push("分为：");
    status.push_styled("已核", DemoStyle::foreground(0xFF1A6E3C_u32 as i32));
    status.push("、");
    status.push_styled("待校", DemoStyle::foreground(0xFF2563EB_u32 as i32));
    status.push("、");
    status.push_styled("旁注", DemoStyle::foreground(0xFFB00020_u32 as i32));
    status.push("与撤销。已核内容可以绿色标示；待校内容使用蓝色；旁注使用红色。");
    status.push_styled("新增词句", DemoStyle::underline(DemoLineKind::Solid));
    status.push("加实线下划线，");
    status.push_styled("存疑内容", DemoStyle::underline(DemoLineKind::Dashed));
    status.push("加虚线下划线，");
    status.push_styled("补充说明", DemoStyle::underline(DemoLineKind::Dotted));
    status.push("加点线下划线，");
    status.push_styled("已经撤销的文字", DemoStyle::line_through());
    status.push("则保留删除线，以便追溯修改过程。");

    let mut code = DemoRichParagraph::new(body.clone(), indented.clone());
    code.push("本次校样依据 ");
    code.push_styled(
        "editorial-notes.md",
        DemoStyle::inline_code(families_style(&["monospace"])),
    );
    code.push(" 整理，参考版本为 ");
    code.push_styled(
        "Review 3",
        DemoStyle {
            foreground: Some(0xFF7E22CE_u32 as i32),
            background: Some(0xFFFDE68A_u32 as i32),
            ..Default::default()
        },
    );
    code.push("。文件名采用等宽字体，版本名称加浅色背景；两者夹在中文正文中时，前后仍应保留舒适的阅读间隔。");

    blocks.push(DemoRichBlock::Paragraph(proper));
    blocks.push(DemoRichBlock::Paragraph(quote));
    blocks.push(DemoRichBlock::Paragraph(status));
    blocks.push(DemoRichBlock::Paragraph(code));
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &body,
        &flush,
        "本页适合在以下情形中检查：",
    )));
    blocks.push(list_item("•", &body, &flush, |paragraph| {
        paragraph.push("调整窗口宽度，比较宽栏与窄栏中的断行、缩进和标点位置；");
    }));
    blocks.push(list_item("•", &body, &flush, |paragraph| {
        paragraph.push("改变系统缩放比例，检查正文、注文、线条与留白是否同步变化；");
    }));
    blocks.push(list_item("•", &body, &flush, |paragraph| {
        paragraph.push("对照标题、列表、引文和校样标记，确认不同层级仍保持清楚的视觉秩序。");
    }));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });

    let mut closing = DemoRichParagraph::new(body.clone(), indented.clone());
    closing.push("好的中文排版不会抢在文字之前引人注意，却能让阅读更加");
    closing.push_styled(
        "连贯、安静而从容",
        DemoStyle {
            foreground: Some(0xFF1A6E3C_u32 as i32),
            text_style: Some(DemoTextStyle {
                font_size: Some(HEADING_FONT_SIZE),
                font_weight: Some(700),
                italic: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    closing.push("。字形、标点、注文和段落彼此协调，长篇正文才能在不同版面中保持稳定的节奏。");

    blocks.push(DemoRichBlock::Paragraph(closing));
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &body,
        &signature,
        "——《提椠中文正文排版样张》",
    )));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });
    blocks.push(DemoRichBlock::Paragraph(styled_paragraph(
        &body,
        &flush,
        DemoStyle::text(heading_style()),
        "附录：窄栏断词与行尾标点",
    )));
    blocks.push(DemoRichBlock::NarrowParagraph {
        paragraph: plain_paragraph(&body, &flush, "校样排印，宜留呼吸。"),
        max_width_ems: 4.0,
    });
    let mut narrow_terms = DemoRichParagraph::new(body.clone(), flush.clone());
    narrow_terms.push("术语 ");
    narrow_terms.push_styled("internationalization", DemoStyle::text(inter_text_style()));
    narrow_terms.push(" 可按音节转行。");
    blocks.push(DemoRichBlock::NarrowParagraph {
        paragraph: narrow_terms,
        max_width_ems: 8.0,
    });
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });
    blocks.push(DemoRichBlock::Paragraph(styled_paragraph(
        &body,
        &flush,
        DemoStyle::text(heading_style()),
        "附录：Emoji 组合字形",
    )));
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &body,
        &indented,
        "本附录列出可用于核对的组合字形：👩🏽‍💻、👨‍👩‍👧‍👦、🇨🇳、1️⃣ 与 ✈️。每一项都应作为完整字形参与排版，在换行、选择与绘制时保持一致。",
    )));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });
    blocks.push(DemoRichBlock::Paragraph(styled_paragraph(
        &body,
        &flush,
        DemoStyle::text(heading_style()),
        "附录：连字字形",
    )));
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &TextStyle::builder()
            .font_families(vec!["EB Garamond".to_owned()])
            .font_size(17.0)
            .build(),
        &flush,
        "EB Garamond: office affinity waffle",
    )));
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &TextStyle::builder()
            .font_families(vec!["FiraCode Nerd Font".to_owned()])
            .font_size(15.0)
            .build(),
        &flush,
        "FiraCode: -> <= := != === //",
    )));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });
    blocks.push(DemoRichBlock::Paragraph(styled_paragraph(
        &body,
        &flush,
        DemoStyle::text(heading_style()),
        "附录：其他语言示例文本",
    )));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &body,
        &flush,
        "このマークアップ構文は JSX と呼ばれます。React が普及させた JavaScript の構文拡張です。JSX マークアップは関連するレンダリングロジックのすぐそばに配置できるので、React コンポーネントは簡単に作成、保守、削除ができます。",
    )));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &body,
        &flush,
        "이 마크업 구문을 JSX라 부릅니다. 이것은 React에 의해서 대중화된 자바스크립트 구문의 확장입니다. JSX 마크업을 관련된 렌더링 로직과 가까이 두면, React 컴포넌트를 쉽게 만들고 관리하고 삭제할 수 있습니다.",
    )));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &body,
        &flush,
        "Cras maximus rutrum magna in gravida. Suspendisse et varius lectus. Ut ac metus id est vehicula euismod ac a sapien. Curabitur pulvinar ornare neque. Proin mattis magna vel massa eleifend cursus. Donec elementum sollicitudin venenatis. Aenean imperdiet consectetur diam, nec mollis leo. ",
    )));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &body,
        &flush,
        "Esta sintaxis de marcado se llama JSX. Es una extensión de la sintaxis de JavaScript popularizada por React. Al poner marcado JSX cerca de la lógica de renderizado relacionada hace que los componentes de React sean fáciles de crear, mantener y eliminar.",
    )));
    blocks.push(DemoRichBlock::Section {
        height_ems: section_height,
    });
    blocks.push(DemoRichBlock::Paragraph(plain_paragraph(
        &body,
        &flush,
        "Этот синтаксис разметки называется JSX. Это расширение синтаксиса JavaScript, которое стало популярным благодаря React. Размещение разметки JSX рядом с соответствующей логикой рендеринга упрощает создание, сопровождение и удаление компонентов React.",
    )));

    DemoRichDocument { blocks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiqian::core::geometry::{scalar_offset, text_range};

    fn sample_paragraph() -> DemoRichParagraph {
        let mut paragraph = DemoRichParagraph::new(body_text_style(), ParagraphStyle::default());
        paragraph.push_with_annotations(
            "提椠",
            DemoStyle::text(title_style()),
            &[ruby(RubyKind::Pinyin, "tíqiàn")],
        );
        paragraph.push("中文");
        paragraph
    }

    #[test]
    fn projection_scales_reserved_and_overflow_space_with_text() {
        use tiqian::core::text_model::Ellipsis;
        let mut paragraph = sample_paragraph();
        paragraph.paragraph_style = ParagraphStyle::builder()
            .inline_ellipsis(Ellipsis::new("…").offset(-4.0))
            .block_ellipsis(Ellipsis::new("……").offset(60.0))
            .build();
        let style = project_paragraph_input(&paragraph, 360.0, 1.5).paragraph_style;
        assert_eq!(-6.0, style.inline_ellipsis.unwrap().offset);
        assert_eq!(90.0, style.block_ellipsis.unwrap().offset);
    }

    #[test]
    fn editing_inside_ruby_preserves_style_and_annotation_ranges() {
        let mut paragraph = sample_paragraph();
        paragraph.replace_range(TextRange::new(scalar_offset(1), scalar_offset(2)), "X");
        assert_eq!("提X中文", paragraph.text);
        assert_eq!(
            1,
            paragraph
                .annotations
                .iter()
                .filter(|annotation| matches!(annotation.kind, DemoAnnotationKind::Ruby { .. }))
                .count()
        );
        assert_eq!(text_range(0, 2), paragraph.annotations[0].range);
        assert_eq!(text_range(0, 2), paragraph.style_runs[0].range);

        paragraph.replace_range(TextRange::new(scalar_offset(2), scalar_offset(2)), "Y");
        assert_eq!("提XY中文", paragraph.text);
        assert_eq!(text_range(0, 3), paragraph.annotations[0].range);
        assert_eq!(text_range(0, 3), paragraph.style_runs[0].range);

        paragraph.replace_range(TextRange::new(scalar_offset(0), scalar_offset(3)), "");
        assert_eq!("中文", paragraph.text);
        assert!(paragraph.annotations.is_empty());
        assert!(paragraph.style_runs.is_empty());
    }

    #[test]
    fn editing_spans_style_runs_with_selection_start_inheritance() {
        let mut paragraph = DemoRichParagraph::new(body_text_style(), ParagraphStyle::default());
        paragraph.push_styled("ab", DemoStyle::foreground(0xFF0000FF_u32 as i32));
        paragraph.push_styled("cd", DemoStyle::foreground(0xFF00FF00_u32 as i32));
        paragraph.replace_range(TextRange::new(scalar_offset(1), scalar_offset(3)), "X");
        assert_eq!("aXd", paragraph.text);
        assert_eq!(2, paragraph.style_runs.len());
        assert_eq!(text_range(0, 2), paragraph.style_runs[0].range);
        assert_eq!(
            Some(0xFF0000FF_u32 as i32),
            paragraph.style_runs[0].style.foreground
        );
        assert_eq!(text_range(2, 3), paragraph.style_runs[1].range);
        assert_eq!(
            Some(0xFF00FF00_u32 as i32),
            paragraph.style_runs[1].style.foreground
        );
    }

    #[test]
    fn editing_inside_decoration_preserves_annotation() {
        let mut paragraph = DemoRichParagraph::new(body_text_style(), ParagraphStyle::default());
        paragraph.push("前");
        paragraph.push_annotation("括号", DemoAnnotationKind::Emphasis);
        paragraph.push("后");
        paragraph.replace_range(TextRange::new(scalar_offset(2), scalar_offset(3)), "A");
        assert_eq!("前括A后", paragraph.text);
        assert_eq!(1, paragraph.annotations.len());
        assert_eq!(DemoAnnotationKind::Emphasis, paragraph.annotations[0].kind);
        assert_eq!(text_range(1, 3), paragraph.annotations[0].range);
        paragraph.push("尾");
        paragraph.replace_range(TextRange::new(scalar_offset(0), scalar_offset(0)), "首");
        assert_eq!("首前括A后尾", paragraph.text);
        assert_eq!(text_range(2, 4), paragraph.annotations[0].range);
    }

    #[test]
    fn preedit_overlay_projects_without_mutating_document() {
        let paragraph = sample_paragraph();
        let original = paragraph.text.clone();
        let (input, compose) = project_paragraph_with_overlay(
            &paragraph,
            200.0,
            1.0,
            TextRange::new(scalar_offset(1), scalar_offset(1)),
            Some("你"),
        );
        assert_eq!(original, paragraph.text);
        assert_eq!(Some(text_range(1, 2)), compose);
        assert_eq!("提你椠中文", input.content.text.as_str());
        assert!(input.rich_text.iter().any(|span| {
            span.range == text_range(1, 2)
                && span
                    .layers
                    .iter()
                    .any(|layer| matches!(layer.kind, RichTextLayerKind::Underline { .. }))
        }));
        assert!(input.content.source_boundaries.contains(&scalar_offset(1)));
        assert!(input.content.source_boundaries.contains(&scalar_offset(2)));
        let (clear_input, clear_compose) = project_paragraph_with_overlay(
            &paragraph,
            200.0,
            1.0,
            TextRange::new(scalar_offset(1), scalar_offset(1)),
            None,
        );
        assert_eq!(None, clear_compose);
        assert_eq!(original, clear_input.content.text.as_str());
    }
}
