use tiqian::clreq::clreq_profile::AutoSpaceMode;
use tiqian::core::font_face::FontFaceId;
use tiqian::core::geometry::{LayoutConstraints, Size, TextRange, text_range};
use tiqian::core::int_range::IntRange;
use tiqian::core::layout_model::{
    AnnotationGeometry, AutoSpaceBoundaryRole, AutoSpaceDecisionInfo, AutoSpaceSide, Cluster,
    ClusterGeometryDebugInfo, ClusterGeometryDecisionInfo, DecorationGeometry, EmphasisDotGeometry,
    GlueSpan, Glyph, GlyphRun, InlineObjectGeometry, LayoutDebugInfo, LayoutOutput, LayoutResult,
    LineBox, MetricDecisionInfo, ResolvedClusterGeometry, ResolvedFontMetrics, ResolvedFontRole,
    RubyGeometry, WhiteSpaceGeometry,
};
use tiqian::core::text::Text;
use tiqian::core::text_model::{LayoutInput, RichTextSpan, TextSpan, TextStyle, TiqianTextContent};
use tiqian::font::font_metrics::{BaselineClass, FontMetricSource, MetricBox};
use tiqian::font::font_policy::FontRole;
use tiqian::layout::punctuation_model::PunctuationGeometrySource;

pub fn input_with_rich_text(
    text: &str,
    max_width: f32,
    rich_text: Vec<RichTextSpan>,
) -> LayoutInput {
    LayoutInput::builder(
        TiqianTextContent::new(Text::from(text)),
        LayoutConstraints::with_defaults(max_width),
    )
    .text_style(TextStyle::builder().font_size(10.0).build())
    .rich_text(rich_text)
    .build()
}

pub fn line(
    range: TextRange,
    cluster_range: IntRange,
    baseline: f32,
    top: f32,
    bottom: f32,
    width: f32,
) -> LineBox {
    LineBox::builder(
        range,
        cluster_range,
        baseline,
        top,
        bottom,
        width,
        width,
        width,
    )
    .build()
}

pub fn cluster(range: TextRange, text: &str, advance: f32) -> Cluster {
    Cluster::new(
        range,
        Text::from(text),
        FontFaceId::with_resource_id("test"),
        advance,
    )
}

pub fn result(
    text: &str,
    clusters: Vec<Cluster>,
    lines: Vec<LineBox>,
    glyph_runs: Vec<GlyphRun>,
    spans: Vec<TextSpan>,
    debug: LayoutDebugInfo,
) -> LayoutResult {
    result_with_rich_text(text, clusters, lines, glyph_runs, spans, Vec::new(), debug)
}

pub fn result_with_rich_text(
    text: &str,
    clusters: Vec<Cluster>,
    lines: Vec<LineBox>,
    glyph_runs: Vec<GlyphRun>,
    spans: Vec<TextSpan>,
    rich_text: Vec<RichTextSpan>,
    debug: LayoutDebugInfo,
) -> LayoutResult {
    let content = TiqianTextContent::builder(Text::from(text))
        .spans(spans)
        .build();
    let layout = layout_from_debug(&debug);
    LayoutResult::with_layout_and_debug(
        LayoutInput::builder(content, LayoutConstraints::with_defaults(100.0))
            .text_style(TextStyle::builder().font_size(10.0).build())
            .rich_text(rich_text)
            .build(),
        Size {
            width: 120.0,
            height: 40.0,
        },
        clusters,
        glyph_runs,
        lines,
        layout,
        debug,
    )
}

/// 测试辅助：从 `LayoutDebugInfo` 投影出 `LayoutOutput`。
///
/// 生产路径两者各自从上游值产生；测试里只构造一份，避免每个用例写两遍。
pub fn layout_from_debug(debug: &LayoutDebugInfo) -> LayoutOutput {
    LayoutOutput {
        font_roles: debug
            .font_decisions
            .iter()
            .map(|decision| ResolvedFontRole {
                range: decision.range,
                role: decision.role,
                face: decision
                    .resolved_face
                    .clone()
                    .unwrap_or_else(|| FontFaceId::with_resource_id("test")),
            })
            .collect(),
        font_metrics: debug
            .metric_decisions
            .iter()
            .map(|decision| ResolvedFontMetrics {
                range: decision.range,
                face: decision.font_face.clone(),
                role: decision.role,
                ascent: decision.layout_ascent,
                descent: decision.layout_descent,
                baseline_class: decision.baseline_class,
                metric_box: decision.metric_box,
                source: decision.layout_source,
            })
            .collect(),
        clusters: debug
            .geometry_decisions
            .iter()
            .map(|decision| ResolvedClusterGeometry {
                range: decision.range,
                base_advance: decision.base_advance,
                body_width: decision.body_width,
                leading_glue: GlueSpan {
                    natural: decision.leading_glue_natural,
                    consumed: decision.leading_glue_consumed,
                },
                trailing_glue: GlueSpan {
                    natural: decision.trailing_glue_natural,
                    consumed: decision.trailing_glue_consumed,
                },
                justification_delta: decision.justification_delta,
                ruby_spread: decision.ruby_spread,
                glyph_inline_shift: decision.glyph_inline_shift,
                resolved_advance: decision.resolved_advance,
            })
            .collect(),
        punctuation: Vec::new(),
        spacing: Vec::new(),
        line_edge_trims: debug.line_edge_trim_decisions.clone(),
        annotations: AnnotationGeometry {
            ruby: debug.ruby_decisions.clone(),
            bopomofo: debug.bopomofo_decisions.clone(),
        },
        decorations: DecorationGeometry {
            emphasis_dots: debug
                .decoration_decisions
                .iter()
                .map(|decision| EmphasisDotGeometry {
                    cluster_range: decision.cluster_range,
                    kind: decision.kind,
                    id: decision.id,
                    applied: decision.applied,
                    anchor_x: decision.anchor_x,
                    anchor_y: decision.anchor_y,
                    dot_diameter: decision.dot_diameter,
                })
                .collect(),
            segments: debug.decoration_segments.clone(),
        },
        inline_objects: debug
            .inline_object_decisions
            .iter()
            .map(|decision| InlineObjectGeometry {
                range: decision.range,
                cluster_index: decision.cluster_index,
                line_index: decision.line_index,
                advance: decision.advance,
                ascent: decision.ascent,
                descent: decision.descent,
            })
            .collect(),
        white_space: WhiteSpaceGeometry {
            units: Vec::new(),
            line_adjustments: debug.line_white_space_adjustments.clone(),
            auto_space: debug.auto_space_decisions.clone(),
        },
        has_hidden_lines: debug.max_lines_decision.is_some(),
        empty_line: None,
    }
}

pub fn metric(range: TextRange, ascent: f32, descent: f32, metric_box: &str) -> MetricDecisionInfo {
    MetricDecisionInfo {
        range,
        source_text: Text::from("test"),
        role: FontRole::Unknown,
        font_face: FontFaceId::with_resource_id("test"),
        raw_ascent: ascent,
        raw_descent: descent,
        raw_leading: 0.0,
        raw_source: FontMetricSource::RawTables,
        layout_ascent: ascent,
        layout_descent: descent,
        baseline_class: BaselineClass::Roman,
        metric_box: match metric_box {
            "IdeographicEmBox" => MetricBox::IdeographicEmBox,
            "LatinBox" => MetricBox::RawFontBox,
            _ => MetricBox::RawFontBox,
        },
        layout_source: FontMetricSource::RawTables,
        reason: "test".to_owned(),
    }
}

pub fn punctuation_geometry(
    range: TextRange,
    text: &str,
    leading_glue: f32,
    trailing_glue: f32,
    leading_consumed: f32,
) -> ClusterGeometryDecisionInfo {
    ClusterGeometryDecisionInfo::builder(
        range,
        10.0,
        10.0 - leading_glue - trailing_glue,
        leading_glue,
        leading_consumed,
        trailing_glue,
        0.0,
        0.0,
        10.0,
        "test",
        PunctuationGeometrySource::PolicyDerived,
    )
    .debug_info(ClusterGeometryDebugInfo {
        source_text: Text::from(text),
        display_text: Text::from(text),
        ..Default::default()
    })
    .build()
}

pub fn sample_result() -> LayoutResult {
    sample_result_with_rich_text(Vec::new())
}

pub fn sample_result_with_rich_text(rich_text: Vec<RichTextSpan>) -> LayoutResult {
    LayoutResult::new(
        input_with_rich_text("甲——乙", 40.0, rich_text),
        Size {
            width: 34.0,
            height: 40.0,
        },
        vec![
            cluster(text_range(0, 1), "甲", 10.0),
            Cluster::with_display_text(
                text_range(1, 3),
                Text::from("——"),
                Text::from("⸺"),
                FontFaceId::with_resource_id("cjk"),
                20.0,
            ),
            cluster(text_range(3, 4), "乙", 10.0),
        ],
        Vec::new(),
        vec![
            LineBox::builder(
                text_range(0, 3),
                IntRange::new(0, 1),
                15.0,
                0.0,
                20.0,
                30.0,
                30.0,
                30.0,
            )
            .indent(4.0)
            .build(),
            line(
                text_range(3, 4),
                IntRange::new(2, 2),
                35.0,
                20.0,
                40.0,
                10.0,
            ),
        ],
    )
}

pub fn punctuation_glue_result(leading_consumed: f32) -> LayoutResult {
    punctuation_glue_result_with_rich_text(leading_consumed, Vec::new())
}

pub fn punctuation_glue_result_with_rich_text(
    leading_consumed: f32,
    rich_text: Vec<RichTextSpan>,
) -> LayoutResult {
    result_with_rich_text(
        "（，中）",
        vec![
            cluster(text_range(0, 1), "（", 10.0),
            cluster(text_range(1, 2), "，", 10.0),
            cluster(text_range(2, 3), "中", 10.0),
            cluster(text_range(3, 4), "）", 10.0),
        ],
        vec![line(
            text_range(0, 4),
            IntRange::new(0, 3),
            15.0,
            0.0,
            20.0,
            40.0,
        )],
        Vec::new(),
        Vec::new(),
        rich_text,
        LayoutDebugInfo::builder()
            .geometry_decisions(vec![
                punctuation_geometry(text_range(0, 1), "（", 5.0, 0.0, leading_consumed),
                punctuation_geometry(text_range(1, 2), "，", 0.0, 5.0, 0.0),
                punctuation_geometry(text_range(2, 3), "中", 0.0, 0.0, 0.0),
                punctuation_geometry(text_range(3, 4), "）", 0.0, 5.0, 0.0),
            ])
            .build(),
    )
}

pub fn background_geometry_result_with_rich_text(
    metrics: Vec<MetricDecisionInfo>,
    rich_text: Vec<RichTextSpan>,
) -> LayoutResult {
    result_with_rich_text(
        "A B",
        vec![
            cluster(text_range(0, 1), "A", 12.0),
            cluster(text_range(1, 2), " ", 5.0),
            cluster(text_range(2, 3), "B", 14.0),
        ],
        vec![line(
            text_range(0, 3),
            IntRange::new(0, 2),
            20.0,
            0.0,
            30.0,
            31.0,
        )],
        vec![
            GlyphRun::new(
                text_range(0, 1),
                FontFaceId::with_resource_id("latin"),
                vec![Glyph::builder(1, text_range(0, 1), 10.0).build()],
                10.0,
            ),
            GlyphRun::new(
                text_range(2, 3),
                FontFaceId::with_resource_id("latin"),
                vec![Glyph::builder(2, text_range(2, 3), 10.0).build()],
                10.0,
            ),
        ],
        Vec::new(),
        rich_text,
        LayoutDebugInfo::builder()
            .auto_space_decisions(vec![AutoSpaceDecisionInfo {
                cluster_range: text_range(2, 3),
                side: AutoSpaceSide::Leading,
                boundary_role: AutoSpaceBoundaryRole::EastAsianSpacingWide,
                mode: AutoSpaceMode::Insert,
                characters_affected: 1,
                reduction_per_char: -2.0,
                total_reduction: -2.0,
                reason: "test-leading-gap",
            }])
            .metric_decisions(metrics)
            .build(),
    )
}

pub fn interaction_boundary_result() -> LayoutResult {
    result(
        "😀é👩‍👩",
        vec![
            cluster(text_range(0, 1), "😀", 20.0),
            cluster(text_range(1, 3), "é", 20.0),
            cluster(text_range(3, 6), "👩‍👩", 50.0),
        ],
        vec![line(
            text_range(0, 6),
            IntRange::new(0, 2),
            15.0,
            0.0,
            20.0,
            90.0,
        )],
        Vec::new(),
        Vec::new(),
        LayoutDebugInfo::default(),
    )
}

pub fn word_boundary_result() -> LayoutResult {
    result(
        "前 template 后",
        vec![
            cluster(text_range(0, 1), "前", 10.0),
            cluster(text_range(1, 2), " ", 10.0),
            cluster(text_range(2, 10), "template", 80.0),
            cluster(text_range(10, 11), " ", 10.0),
            cluster(text_range(11, 12), "后", 10.0),
        ],
        vec![line(
            text_range(0, 12),
            IntRange::new(0, 4),
            15.0,
            0.0,
            20.0,
            120.0,
        )],
        Vec::new(),
        Vec::new(),
        LayoutDebugInfo::default(),
    )
}

pub fn ruby_selection_result() -> LayoutResult {
    result(
        "张王李",
        vec![
            cluster(text_range(0, 1), "张", 35.0),
            cluster(text_range(1, 2), "王", 35.0),
            cluster(text_range(2, 3), "李", 20.0),
        ],
        vec![line(
            text_range(0, 3),
            IntRange::new(0, 2),
            15.0,
            0.0,
            20.0,
            90.0,
        )],
        vec![GlyphRun::new(
            text_range(0, 3),
            FontFaceId::with_resource_id("cjk"),
            vec![
                Glyph::builder(1, text_range(0, 1), 20.0).build(),
                Glyph::builder(2, text_range(1, 2), 20.0).build(),
                Glyph::builder(3, text_range(2, 3), 20.0).build(),
            ],
            60.0,
        )],
        Vec::new(),
        LayoutDebugInfo::builder()
            .geometry_decisions(vec![
                ClusterGeometryDecisionInfo::builder(
                    text_range(0, 1),
                    20.0,
                    20.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    35.0,
                    "test",
                    PunctuationGeometrySource::PolicyDerived,
                )
                .debug_info(ClusterGeometryDebugInfo {
                    source_text: Text::from("张"),
                    display_text: Text::from("张"),
                    ..Default::default()
                })
                .ruby_spread(15.0)
                .build(),
                ClusterGeometryDecisionInfo::builder(
                    text_range(1, 2),
                    20.0,
                    20.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    35.0,
                    "test",
                    PunctuationGeometrySource::PolicyDerived,
                )
                .debug_info(ClusterGeometryDebugInfo {
                    source_text: Text::from("王"),
                    display_text: Text::from("王"),
                    ..Default::default()
                })
                .ruby_spread(15.0)
                .build(),
                ClusterGeometryDecisionInfo::builder(
                    text_range(2, 3),
                    20.0,
                    20.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    20.0,
                    "test",
                    PunctuationGeometrySource::PolicyDerived,
                )
                .debug_info(ClusterGeometryDebugInfo {
                    source_text: Text::from("李"),
                    display_text: Text::from("李"),
                    ..Default::default()
                })
                .build(),
            ])
            .ruby_decisions(vec![
                RubyGeometry::builder(
                    text_range(0, 1),
                    Text::from("zhuāng"),
                    0,
                    10.0,
                    0.0,
                    10.0,
                    6.0,
                )
                .width(32.0)
                .build(),
                RubyGeometry::builder(
                    text_range(1, 2),
                    Text::from("chuáng"),
                    0,
                    45.0,
                    0.0,
                    10.0,
                    6.0,
                )
                .width(32.0)
                .build(),
                RubyGeometry::builder(
                    text_range(2, 3),
                    Text::from("shuāng"),
                    0,
                    80.0,
                    0.0,
                    10.0,
                    6.0,
                )
                .width(32.0)
                .build(),
            ])
            .build(),
    )
}
