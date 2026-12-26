use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use super::font_backend_test_support::stub_backend_with_transform;
use crate::support::DeterministicStubFontBackend;
use tiqian::api::{ParagraphBuilder, ParagraphLayoutEngineBuilder};
use tiqian::clreq::clreq_profile::BuiltInClreqProfileResolver;
use tiqian::common::HashMap;
use tiqian::core::font_face::FontFaceId;
use tiqian::core::geometry::{BlockContinuation, LayoutConstraints, scalar_offset, text_range};
use tiqian::core::int_range::IntRange;
use tiqian::core::layout_model::{Cluster, Glyph, LayoutResult, LineEndReason};
use tiqian::core::layout_queries::{
    get_bounding_boxes, get_cursor_rect, get_offset_for_position,
    get_selection_offset_for_position, get_selection_word_boundary_for_position, glyph_ink_bounds,
    get_text_for_copy, occupied_bounds, positioned_clusters,
};
use tiqian::core::layout_result_replay_index::to_replay_index;
use tiqian::core::text::Text;
use tiqian::core::text_model::{
    Ellipsis, InlineObjectSpan, LastLineAlignment, LayoutInput, LineLengthGrid, ParagraphStyle,
    ParagraphStyleBuilder, RubySpan, TabSize, TextSpan, TextStyle, TextWrapMode, TiqianTextContent,
    WhiteSpaceMode,
};
use tiqian::core::units::Ic;
use tiqian::font::font_metrics::ScriptAwareFontMetricsNormalizer;
use tiqian::font::font_policy::{CjkFontRoleClassifier, FontRole};
use tiqian::layout::ellipsis::{
    EllipsisDirection::{Block, Inline},
    EllipsisMeasurement,
};
use tiqian::layout::justifier::Justifier;
use tiqian::layout::line_break_planning_stage::{
    LineBreakPlanningRequest, ParagraphLayoutPrep, plan_paragraph_lines,
};
use tiqian::layout::line_breaker::{
    GreedyLineBreaker, LineBreaker, LineBreakerConfig, LineCandidate,
};
use tiqian::layout::line_optimization::LineSolution;
use tiqian::layout::punctuation_model::{PunctuationAtomBuilder, PunctuationSpacingCompressor};
use tiqian::layout::quote_pair_analyzer::QuotePairAnalyzer;
use tiqian::layout::width_independent_annotation_cache::{
    build_paragraph_layout_prep, prepare_width_independent_annotation,
    to_width_independent_annotation_key,
};
use tiqian::linebreak::english_hyphenation::english_hyphenation;
use tiqian::linebreak::hyphenation::NoHyphenator;
use tiqian::shaping::font_backend::{FontBackendRequest, FontBackendShapingResult};

fn input(text: &str) -> LayoutInput {
    LayoutInput::builder(
        TiqianTextContent::new(Text::from(text)),
        LayoutConstraints::with_defaults(1200.0),
    )
    .build()
}

// 通过正常断行入口取得禁则和软断点，避免测试自行重建一套规则。
#[derive(Default)]
struct CaptureConfig(Mutex<LineBreakerConfig>);

impl LineBreaker for CaptureConfig {
    fn break_lines(
        &self,
        natural: &[Cluster],
        adjusted: &[Cluster],
        width: f32,
        config: &LineBreakerConfig,
    ) -> LineSolution {
        *self.0.lock().unwrap() = config.clone();
        GreedyLineBreaker::default().break_lines(natural, adjusted, width, config)
    }
}

fn prepared(input: LayoutInput) -> (ParagraphLayoutPrep, LineCandidate, LineBreakerConfig) {
    let backend = DeterministicStubFontBackend::default();
    let rejected = HashMap::new();
    let annotation = prepare_width_independent_annotation(
        &input,
        &rejected,
        &BuiltInClreqProfileResolver,
        &CjkFontRoleClassifier,
        &backend,
        &QuotePairAnalyzer,
        &NoHyphenator,
    );
    let prep = build_paragraph_layout_prep(
        &input,
        &annotation,
        &rejected,
        &backend,
        &NoHyphenator,
        &PunctuationAtomBuilder::default(),
        &PunctuationSpacingCompressor,
    );
    let breaker = CaptureConfig::default();
    let plan = plan_paragraph_lines(LineBreakPlanningRequest::new(
        &prep,
        &backend,
        &ScriptAwareFontMetricsNormalizer,
        &Justifier::default(),
        &breaker,
    ));
    (
        prep,
        plan.line_solution.lines.into_iter().next().unwrap(),
        breaker.0.into_inner().unwrap(),
    )
}

#[test]
fn builder_overrides_one_direction_without_affecting_body_cache() {
    let mut builder = ParagraphBuilder::new(LayoutConstraints::with_defaults(80.0));
    let style = ParagraphStyle::builder()
        .inline_ellipsis("旧标记")
        .ellipsis(Ellipsis::new("...").offset(-8.0))
        .block_ellipsis(Ellipsis::new("……").offset(60.0))
        .build();
    builder.paragraph_style(style);
    builder.push("正文");
    let mut request = builder.build().unwrap();
    assert_eq!(
        request.paragraph_style.inline_ellipsis,
        Some(Ellipsis::new("...").offset(-8.0))
    );
    assert_eq!(
        request.paragraph_style.block_ellipsis,
        Some(Ellipsis::new("……").offset(60.0))
    );
    let key = to_width_independent_annotation_key(&request, HashMap::new());
    request.paragraph_style = ParagraphStyle::builder()
        .ellipsis("")
        .clear_inline_ellipsis()
        .build();
    assert_eq!(request.paragraph_style.inline_ellipsis, None);
    assert_eq!(
        request.paragraph_style.block_ellipsis,
        Some(Ellipsis::new(""))
    );
    assert_eq!(
        key,
        to_width_independent_annotation_key(&request, HashMap::new())
    );
    assert_eq!(
        ParagraphStyle::builder()
            .block_ellipsis("…")
            .clear_block_ellipsis()
            .build(),
        ParagraphStyle::default()
    );
}

#[test]
fn marker_reuses_same_style_and_remeasures_across_style_or_script_changes() {
    let mut request = input("甲乙ab中\n下行");
    let large = TextStyle::builder()
        .font_size(28.0)
        .font_weight(700)
        .italic(true)
        .baseline_shift(3.0)
        .build();
    request.content.spans.push(TextSpan {
        range: text_range(1, 4),
        style: large.clone(),
    });
    let (prep, line, config) = prepared(request);
    let calls = Mutex::new(Vec::new());
    let backend = stub_backend_with_transform(
        |req: &FontBackendRequest, result: FontBackendShapingResult| {
            calls.lock().unwrap().push((req.role, req.style.clone()));
            result
        },
    );
    let mut markers = EllipsisMeasurement::new(&prep, &backend, &Ellipsis::new("……"));
    let candidates = markers.candidates(&line, &config, Block);
    assert_eq!(candidates[0].end, scalar_offset(5));
    for (end, width) in [
        (5, 32.0),
        (4, 56.0),
        (3, 56.0),
        (2, 56.0),
        (1, 32.0),
        (0, 32.0),
    ] {
        let candidate = candidates
            .iter()
            .find(|c| c.end == scalar_offset(end))
            .unwrap();
        assert_eq!(candidate.style_source, candidate.end.checked_sub(1));
        assert_eq!(width, markers.measure(candidate).advance);
    }
    let calls = calls.lock().unwrap();
    assert_eq!(4, calls.len());
    assert_eq!(FontRole::CjkPunctuation, calls[0].0);
    assert_eq!((FontRole::WesternText, large.clone()), calls[1]);
    assert_eq!((FontRole::CjkPunctuation, large), calls[2]);
    assert_eq!(prep.input.text_style, calls[3].1);
}

#[test]
fn mixed_marker_uses_backend_advances_positions_and_fallback_faces() {
    let (prep, line, config) = prepared(input("标题"));
    let calls = AtomicUsize::new(0);
    let backend = stub_backend_with_transform(
        |req: &FontBackendRequest, mut result: FontBackendShapingResult| {
            calls.fetch_add(1, Ordering::Relaxed);
            if req.display_text == "..." {
                let face = FontFaceId::with_resource_id("fallback");
                result.face = face.clone();
                result.shaping.clusters = vec![
                    Cluster::new(text_range(1, 2), Text::from("."), face.clone(), 3.0),
                    Cluster::new(text_range(2, 4), Text::from(".."), face.clone(), 7.0),
                ];
                let run = &mut result.shaping.glyph_runs[0];
                run.font_face = face.clone();
                run.glyphs = vec![
                    Glyph::builder(11, text_range(1, 2), 3.0)
                        .render_font_face(Some(face.clone()))
                        .build(),
                    Glyph::builder(12, text_range(2, 4), 7.0)
                        .x(0.5)
                        .y(-1.0)
                        .render_font_face(Some(face))
                        .build(),
                ];
                run.advance = 10.0;
            }
            result
        },
    );
    let mut markers =
        EllipsisMeasurement::new(&prep, &backend, &Ellipsis::new("中...\r\nA\u{2028}🙂"));
    assert_eq!(markers.text(), "中... A 🙂");
    let candidates = markers.candidates(&line, &config, Block);
    let shape = markers.measure(&candidates[0]);
    assert_eq!(74.0, shape.advance);
    let dots = &shape.glyph_runs[1];
    assert_eq!(FontFaceId::with_resource_id("fallback"), dots.font_face);
    assert_eq!(16.0, dots.glyphs[0].x);
    assert_eq!(19.5, dots.glyphs[1].x);
    assert_eq!(-1.0, dots.glyphs[1].y);
    assert_eq!(58.0, shape.glyph_runs.last().unwrap().glyphs[0].x);
    let before = calls.load(Ordering::Relaxed);
    let mut empty = EllipsisMeasurement::new(&prep, &backend, &Ellipsis::new(""));
    assert_eq!(0.0, empty.measure(&candidates[0]).advance);
    assert_eq!(before, calls.load(Ordering::Relaxed));
}

#[test]
fn inline_can_shorten_a_single_western_cluster_without_splitting_graphemes() {
    let mut request = input("office");
    request.paragraph_style.text_wrap = TextWrapMode::NoWrap;
    let (prep, line, config) = prepared(request);
    assert_eq!(1, prep.clusters.len());
    let backend = DeterministicStubFontBackend::default();
    let markers = EllipsisMeasurement::new(&prep, &backend, &Ellipsis::new("…"));
    let candidates = markers.candidates(&line, &config, Inline);
    assert_eq!(5, candidates[0].end.value());
    assert_eq!(Some(0), candidates[0].partial_cluster);
    assert_eq!(None, candidates.last().unwrap().style_source);

    let mut request = input("e\u{301}👨‍👩‍👧‍👦甲乙丙丁末");
    request
        .ruby_spans
        .push(RubySpan::new(text_range(9, 11), Text::from("jiǎ yǐ")));
    request
        .inline_objects
        .push(InlineObjectSpan::with_fixed_boundaries(
            text_range(11, 13),
            18.0,
            10.0,
            3.0,
        ));
    let (prep, line, config) = prepared(request);
    let markers = EllipsisMeasurement::new(&prep, &backend, &Ellipsis::new("…"));
    for direction in [Inline, Block] {
        let candidates = markers.candidates(&line, &config, direction);
        let mut ends: Vec<_> = candidates.iter().map(|c| c.end.value()).collect();
        ends.sort_unstable();
        let mut expected = vec![0, 2, 9, 11, 13];
        if direction == Block {
            expected.push(14);
        }
        assert_eq!(expected, ends);
        assert_eq!(
            Some(scalar_offset(10)),
            candidates
                .iter()
                .find(|c| c.end.value() == 13)
                .unwrap()
                .style_source
        );
    }
}

#[test]
fn trimmed_tail_does_not_supply_style_and_marker_only_uses_paragraph_default() {
    let mut request = input("甲  \n乙");
    request.content.spans = vec![
        TextSpan {
            range: text_range(0, 3),
            style: TextStyle::builder().font_size(35.0).build(),
        },
        TextSpan {
            range: text_range(0, 1),
            style: TextStyle::builder().font_size(23.0).build(),
        },
    ];
    let (prep, line, config) = prepared(request);
    let backend = DeterministicStubFontBackend::default();
    let mut markers = EllipsisMeasurement::new(&prep, &backend, &Ellipsis::new("…"));
    let candidates = markers.candidates(&line, &config, Block);
    assert_eq!(Some(scalar_offset(0)), candidates[0].style_source);
    assert_eq!(23.0, markers.style(&candidates[0]).font_size);
    assert!(markers.measure_if_fits(&candidates[0], 22.0).is_none());
    let empty = candidates.last().unwrap();
    assert!(markers.measure_if_fits(empty, 15.0).is_none());
    assert_eq!(16.0, markers.measure_if_fits(empty, 16.0).unwrap().advance);
}

#[test]
fn emergency_split_inside_a_long_word_does_not_outrank_a_word_boundary() {
    let (prep, line, config) = prepared(input("one abcdefghijklmnopqrstuvwxyz"));
    assert!(prep.clusters.len() > 4);
    let backend = DeterministicStubFontBackend::default();
    let markers = EllipsisMeasurement::new(&prep, &backend, &Ellipsis::new("…"));
    let candidates = markers.candidates(&line, &config, Block);
    let preferred: Vec<_> = candidates
        .iter()
        .filter(|c| c.normal_break)
        .map(|c| c.end.value())
        .collect();
    assert_eq!(vec![30, 4], preferred);
}

#[test]
fn block_prefers_normal_opportunities_then_falls_back_to_graphemes() {
    let (prep, line, config) = prepared(input("one two"));
    let backend = DeterministicStubFontBackend::default();
    let markers = EllipsisMeasurement::new(&prep, &backend, &Ellipsis::new("…"));
    let block = markers.candidates(&line, &config, Block);
    assert_eq!(7, block[0].end.value());
    assert_eq!(4, block[1].end.value());
    assert!(block[1].normal_break);
    assert!(block.iter().position(|c| c.end.value() == 6).unwrap() > 1);
    let inline = markers.candidates(&line, &config, Inline);
    assert_eq!(6, inline[0].end.value());

    let (prep, line, config) = prepared(input("甲（乙）丙"));
    let markers = EllipsisMeasurement::new(&prep, &backend, &Ellipsis::new("…"));
    let block = markers.candidates(&line, &config, Block);
    assert!(block.iter().any(|c| c.end.value() == 4 && c.normal_break));
    assert!(
        block
            .iter()
            .all(|c| !matches!(c.end.value(), 2 | 3) || !c.normal_break)
    );
}

static NO_P3_HYPHENATOR: NoHyphenator = NoHyphenator;

fn p3_style() -> ParagraphStyleBuilder {
    ParagraphStyle::builder()
        .white_space(WhiteSpaceMode::PreserveBreaks)
        .first_line_indent(Some(Ic::ZERO))
        .line_length_grid(LineLengthGrid::with_enabled(false))
        .line_height(Some(24.0))
}

fn p3_layout(
    text: &str,
    width: f32,
    height: f32,
    max_lines: i32,
    font_size: f32,
    style: ParagraphStyle,
) -> LayoutResult {
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(&NO_P3_HYPHENATOR)
            .build();
    let mut style = style;
    style.first_line_indent = Some(Ic::ZERO);
    style.line_length_grid = LineLengthGrid::with_enabled(false);
    style.line_height = Some(24.0);
    engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from(text)),
            LayoutConstraints::new(width, height, max_lines),
        )
        .text_style(TextStyle::builder().font_size(font_size).build())
        .paragraph_style(style)
        .build(),
    )
}

fn body_advance(result: &LayoutResult, line_index: usize) -> f32 {
    result.lines[line_index]
        .cluster_range
        .into_iter()
        .map(|index| result.clusters[index as usize].advance)
        .sum()
}

#[test]
fn p3_wrap_overflow_truncates_visible_line() {
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(&NO_P3_HYPHENATOR)
            .build();
    let result = engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from("\u{fffc}")),
            LayoutConstraints::with_defaults(24.0),
        )
        .paragraph_style(p3_style().inline_ellipsis("…").build())
        .inline_objects(vec![InlineObjectSpan::with_fixed_boundaries(
            text_range(0, 1),
            32.0,
            10.0,
            3.0,
        )])
        .build(),
    );
    assert_eq!(1, result.lines.len());
    let line = &result.lines[0];
    assert_eq!(LineEndReason::ParagraphEnd, line.end_reason);
    assert_eq!(IntRange::EMPTY, line.cluster_range);
    assert_eq!(0.0, body_advance(&result, 0));
    assert_eq!(16.0, line.visual_width);
    assert_eq!(16.0, line.adjusted_width);
}

#[test]
fn p3_nowrap_truncates_only_overflowing_hard_break_lines() {
    let style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .inline_ellipsis("…")
        .build();
    let baseline = p3_layout(
        "office\nabc",
        48.0,
        f32::INFINITY,
        i32::MAX,
        16.0,
        p3_style().text_wrap(TextWrapMode::NoWrap).build(),
    );
    let result = p3_layout("office\nabc", 48.0, f32::INFINITY, i32::MAX, 16.0, style);
    assert_eq!(2, result.lines.len());
    assert_eq!("of", result.clusters[0].text.as_str());
    assert_eq!(48.0, result.lines[0].visual_width);
    assert_eq!(LineEndReason::MandatoryBreak, result.lines[0].end_reason);
    assert_eq!(baseline.lines[1], result.lines[1]);
    assert_eq!(48.0, result.lines[1].visual_width);
}

#[test]
fn p3_block_targets_last_visible_line_even_when_short_with_hidden_continuation() {
    let style = p3_style().block_ellipsis("…").build();
    let by_lines = p3_layout("甲\n乙\n丙", 200.0, f32::INFINITY, 2, 16.0, style.clone());
    assert_eq!(2, by_lines.lines.len());
    assert_eq!(16.0, by_lines.lines[0].visual_width);
    assert_eq!(32.0, by_lines.lines[1].visual_width);
    assert_eq!(16.0, body_advance(&by_lines, 1));
    let by_height = p3_layout("甲\n乙", 200.0, 30.0, i32::MAX, 16.0, style);
    assert_eq!(1, by_height.lines.len());
    assert_eq!(LineEndReason::MandatoryBreak, by_height.lines[0].end_reason);
    assert_eq!(32.0, by_height.lines[0].visual_width);
}

#[test]
fn block_continuation_distinguishes_external_and_local_overflow() {
    use BlockContinuation::{Following, Hidden, None};
    let body_calls = std::sync::Arc::new(AtomicUsize::new(0));
    let calls = body_calls.clone();
    let backend = stub_backend_with_transform(move |req: &FontBackendRequest, result| {
        if req.text == "甲乙" {
            calls.fetch_add(1, Ordering::Relaxed);
        }
        result
    });
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(backend)).build();
    let mut request = input("甲乙");
    assert_eq!(None, request.constraints.block_continuation());
    request.paragraph_style = p3_style().block_ellipsis("…").build();
    let key = to_width_independent_annotation_key(&request, HashMap::new());
    let mut result = engine.layout(request.clone());
    let cold_calls = body_calls.load(Ordering::Relaxed);
    assert!(cold_calls > 0);
    for (continuation, height, lines, marked) in [
        (None, 24.0, 1, false),
        (Following, 25.0, 2, false),
        (Following, 24.0, 2, true),
        (Following, f32::INFINITY, 1, true),
        (Hidden, 25.0, 2, true),
        (None, 25.0, 2, false),
    ] {
        request.constraints = LayoutConstraints::new(64.0, height, lines)
            .with_block_continuation(continuation);
        assert_eq!(key, to_width_independent_annotation_key(&request, HashMap::new()));
        engine.layout_into(request.clone(), &mut result);
        assert_eq!(result, engine.layout(request.clone()));
        assert!(!result.layout.has_hidden_lines);
        assert!(result.debug.max_lines_decision.is_none());
        let line = &result.lines[0];
        assert_eq!(marked, line.ellipsis.is_some(), "{:?}", request.constraints);
        if let Some(marker) = &line.ellipsis {
            assert_eq!(Block, marker.direction);
            assert_eq!(text_range(2, 2), marker.hidden_range);
            assert_eq!(text_range(0, 2), line.range);
            assert_eq!(scalar_offset(2), get_offset_for_position(&result, 40.0, line.baseline));
        }
    }
    assert_eq!(cold_calls, body_calls.load(Ordering::Relaxed));
    request = input("甲\n乙");
    request.constraints = LayoutConstraints::with_max_lines(32.0, 1);
    for (marker, marked) in [
        (Ellipsis::new("………"), false),
        (Ellipsis::new("…").offset(33.0), false),
        (Ellipsis::new(""), true),
    ] {
        request.paragraph_style = p3_style().block_ellipsis(marker).build();
        engine.layout_into(request.clone(), &mut result);
        assert!(result.layout.has_hidden_lines);
        assert_eq!(marked, result.lines[0].ellipsis.is_some());
    }
    engine.layout_into(input("甲"), &mut result);
    assert!(!result.layout.has_hidden_lines);
}

#[test]
fn block_continuation_replaces_inline_marker_from_original_input() {
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(&NO_P3_HYPHENATOR)
            .build();
    let mut request = input("office");
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .inline_ellipsis("…")
        .block_ellipsis("……")
        .build();
    request.constraints = LayoutConstraints::with_defaults(48.0)
        .with_block_continuation(BlockContinuation::Following);
    let mut result = engine.layout(request.clone());
    assert_eq!(Inline, result.lines[0].ellipsis.as_ref().unwrap().direction);
    assert_eq!(text_range(0, 2), result.lines[0].range);
    request.constraints = request.constraints.with_block_continuation(BlockContinuation::Hidden);
    engine.layout_into(request, &mut result);
    let line = &result.lines[0];
    let marker = line.ellipsis.as_ref().unwrap();
    assert_eq!(Block, marker.direction);
    assert_eq!(text_range(1, 6), marker.hidden_range);
    assert!(!result.layout.has_hidden_lines);
    assert_eq!(scalar_offset(1), get_offset_for_position(&result, 40.0, line.baseline));
    assert_eq!("office", get_text_for_copy(&result, text_range(0, 6)).as_str());
    let replay = to_replay_index(&result);
    assert_eq!(1, replay.glyphs_by_cluster_range.len());
    assert!(replay.glyphs_by_cluster_range.contains_key(&text_range(0, 1)));
}

#[test]
fn block_continuation_terminal_empty_line_uses_grid_and_block_indent() {
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let mut request = input("甲\n");
    request.constraints = LayoutConstraints::with_max_lines(71.0, 2)
        .with_block_continuation(BlockContinuation::Following);
    // 网格宽 64，整段缩进 16，末行宽 48。首行额外缩进不应扣第二次。
    for (offset, left) in [(17.0, None), (16.0, Some(23.0)), (-8.0, Some(47.0))] {
        request.paragraph_style = p3_style()
            .block_indent(Ic { count: 1.0 })
            .first_line_indent(Some(Ic { count: 1.0 }))
            .line_length_grid(LineLengthGrid::default())
            .last_line_alignment(LastLineAlignment::End)
            .block_ellipsis(Ellipsis::new("……").offset(offset))
            .build();
        let result = engine.layout(request.clone());
        assert!(!result.layout.has_hidden_lines);
        assert!(result.lines[0].ellipsis.is_none());
        let line = &result.lines[1];
        assert_eq!(text_range(2, 2), line.range);
        assert_eq!(left, line.ellipsis_bounds().map(|rect| rect.left));
        if let Some(marker) = &line.ellipsis {
            assert_eq!(None, marker.style_source);
            assert_eq!(text_range(2, 2), marker.hidden_range);
            assert_eq!(2, line.ellipsis_glyphs().count());
            assert_eq!(scalar_offset(2), get_offset_for_position(&result, line.indent + 1.0, line.baseline));
        }
    }
}

#[test]
fn block_continuation_empty_paragraph_reuses_only_the_empty_line_box() {
    use BlockContinuation::{Following, Hidden, None};
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let mut request = input("");
    request.text_style = TextStyle::builder().font_size(16.0).baseline_shift(2.0).build();
    let mut result = engine.layout(request.clone());
    // 网格宽 64，居中余量 3，扣除段首与整段缩进后可用 32。
    for (continuation, height, lines, offset, marked) in [
        (None, 24.0, 1, 0.0, false),
        (Following, 25.0, 2, 0.0, false),
        (Following, 25.0, 1, 16.0, true),
        (Following, 24.0, 2, -8.0, true),
        (Hidden, 25.0, 2, 0.0, true),
        (Hidden, 25.0, 2, 17.0, false),
        (Hidden, 23.0, 2, 0.0, false),
        (Hidden, 25.0, 0, 0.0, false),
    ] {
        request.constraints = LayoutConstraints::new(70.0, height, lines)
            .with_block_continuation(continuation);
        request.paragraph_style = p3_style()
            .block_indent(Ic { count: 1.0 })
            .first_line_indent(Some(Ic { count: 1.0 }))
            .line_length_grid(LineLengthGrid::default())
            .last_line_alignment(LastLineAlignment::Center)
            .block_ellipsis(Ellipsis::new("…").offset(offset))
            .build();
        engine.layout_into(request.clone(), &mut result);
        assert_eq!(result, engine.layout(request.clone()));
        assert!(result.lines.is_empty());
        assert!(!result.layout.has_hidden_lines);
        assert_eq!(0.0, result.size.height);
        let line = result.layout.empty_line.as_ref().unwrap();
        assert_eq!(24.0, line.bottom);
        assert_eq!(marked, line.ellipsis.is_some(), "{:?}", request.constraints);
        if let Some(marker) = &line.ellipsis {
            assert_eq!(text_range(0, 0), marker.hidden_range);
            assert_eq!(Option::None, marker.style_source);
            assert_eq!(Block, marker.direction);
            assert_eq!(16.0, line.visual_width);
            let left = 35.0 + (16.0 - offset) * 0.5;
            assert_eq!(left, line.ellipsis_bounds().unwrap().left);
            let (_, x, y) = line.ellipsis_glyphs().next().unwrap();
            assert_eq!((left, line.baseline + 2.0), (x, y));
            assert_eq!(left, get_cursor_rect(&result, scalar_offset(0)).left);
        } else {
            assert_eq!(51.0, line.indent);
            assert_eq!(0.0, line.visual_width);
        }
    }
}

#[test]
fn p3_inline_block_priority_and_independent_configurations() {
    let make = |style: ParagraphStyle| {
        p3_layout("office\ncontinuation", 48.0, f32::INFINITY, 1, 16.0, style)
    };
    let inline_only = make(
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis("…")
            .build(),
    );
    let block_only = make(
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .block_ellipsis("……")
            .build(),
    );
    let both = make(
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis("…")
            .block_ellipsis("……")
            .build(),
    );
    let disabled = make(
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .clear_inline_ellipsis()
            .clear_block_ellipsis()
            .build(),
    );
    assert_eq!("of", inline_only.clusters[0].text.as_str());
    assert_eq!(2, text_range(0, 2).length());
    assert_eq!(text_range(0, 1), block_only.clusters[0].range);
    assert_eq!("o", block_only.clusters[0].text.as_str());
    assert_eq!(block_only.clusters[0].range, both.clusters[0].range);
    assert_eq!(48.0, both.lines[0].visual_width);
    assert_eq!("of", disabled.clusters[0].text.as_str());
    assert_eq!(96.0, disabled.lines[0].visual_width);
}

#[test]
fn p3_offset_examples_from_d3_reserve_overflow_and_require_source_omission() {
    // D3：宽 300、正文 280、offset +50，未触发时保留全部正文。
    let fit = p3_layout(
        &"甲".repeat(28),
        300.0,
        f32::INFINITY,
        i32::MAX,
        10.0,
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis(Ellipsis::new("……").offset(50.0))
            .build(),
    );
    assert_eq!(1, fit.lines.len());
    assert_eq!(280.0, fit.lines[0].visual_width);
    assert_eq!(280.0, body_advance(&fit, 0));
    // D3：正文 320、offset +50、标记宽 20，正文含边界间距最多 230。
    let reserved = p3_layout(
        &"甲".repeat(32),
        300.0,
        f32::INFINITY,
        i32::MAX,
        10.0,
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis(Ellipsis::new("……").offset(50.0))
            .build(),
    );
    assert_eq!(230.0, body_advance(&reserved, 0));
    assert_eq!(250.0, reserved.lines[0].visual_width);
    assert!(occupied_bounds(&reserved).unwrap().right <= 250.0);
    // D3：offset −50，预算 350，仍须确有原文被省略。
    let negative = p3_layout(
        &"甲".repeat(32),
        300.0,
        f32::INFINITY,
        i32::MAX,
        10.0,
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis(Ellipsis::new("……").offset(-50.0))
            .build(),
    );
    assert_eq!(310.0, body_advance(&negative, 0));
    assert_eq!(330.0, negative.lines[0].visual_width);
    assert!(negative.lines[0].visual_width > 300.0);
    assert!(occupied_bounds(&negative).unwrap().right > 300.0);
    assert_eq!(300.0, negative.size.width);
    assert_eq!(text_range(0, 31), negative.lines[0].range);
}

#[test]
fn p3_marker_too_wide_is_rejected_without_truncation() {
    let marker = "…".repeat(20);
    let result = p3_layout(
        "office",
        48.0,
        f32::INFINITY,
        i32::MAX,
        16.0,
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis(marker)
            .build(),
    );
    assert_eq!("of", result.clusters[0].text.as_str());
    assert_eq!(text_range(0, 2), result.clusters[0].range);
    assert_eq!(96.0, result.lines[0].visual_width);
    assert_eq!(IntRange::new(0, 2), result.lines[0].cluster_range);
}

#[test]
fn p3_no_trigger_does_not_shape_marker_even_with_positive_offset() {
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let calls_for_backend = calls.clone();
    let backend = stub_backend_with_transform(
        move |request: &FontBackendRequest, result: FontBackendShapingResult| {
            if request.display_text.as_str().contains('…') {
                calls_for_backend.fetch_add(1, Ordering::Relaxed);
            }
            result
        },
    );
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(backend)).build();
    let result = engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from("甲")),
            LayoutConstraints::with_defaults(300.0),
        )
        .paragraph_style(
            ParagraphStyle::builder()
                .white_space(WhiteSpaceMode::PreserveBreaks)
                .text_wrap(TextWrapMode::NoWrap)
                .first_line_indent(Some(Ic::ZERO))
                .line_length_grid(LineLengthGrid::with_enabled(false))
                .inline_ellipsis(Ellipsis::new("……").offset(50.0))
                .block_ellipsis(Ellipsis::new("……").offset(50.0))
                .build(),
        )
        .build(),
    );
    assert_eq!(16.0, result.lines[0].visual_width);
    assert_eq!(0, calls.load(Ordering::Relaxed));
}

#[test]
fn p3_block_d3_summary_reservation_keeps_other_lines_unchanged() {
    let result = p3_layout(
        "甲\n乙\n丙\n丁",
        300.0,
        f32::INFINITY,
        3,
        10.0,
        p3_style()
            .block_ellipsis(Ellipsis::new("……").offset(60.0))
            .build(),
    );
    assert_eq!(3, result.lines.len());
    assert_eq!(10.0, result.lines[0].visual_width);
    assert_eq!(10.0, result.lines[1].visual_width);
    assert_eq!(30.0, result.lines[2].visual_width);
    assert_eq!(10.0, body_advance(&result, 2));
    assert!(result.lines[2].visual_width <= 240.0);
}

#[test]
fn p3_truncation_removes_synthetic_hyphen() {
    let mut baseline_engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(english_hyphenation::en_us())
            .build();
    let baseline = baseline_engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from("中文aa internationalization")),
            LayoutConstraints::with_max_lines(118.0, 2),
        )
        .paragraph_style(p3_style().build())
        .build(),
    );
    assert!(baseline.lines[0].hyphen_advance > 0.0);
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(english_hyphenation::en_us())
            .build();
    let result = engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from("中文aa internationalization")),
            LayoutConstraints::with_max_lines(118.0, 1),
        )
        .paragraph_style(p3_style().block_ellipsis("……").build())
        .build(),
    );
    assert_eq!(1, result.lines.len());
    let line = &result.lines[0];
    assert_eq!(0.0, line.hyphen_advance);
    assert!(line.hyphen_glyphs.is_empty());
    assert!(line.visual_width > body_advance(&result, 0));
}

#[test]
fn p3_legal_hanging_does_not_trigger_inline_ellipsis() {
    let mut hung_punctuation = false;
    for (text, width) in [
        ("a   b", 24.0),
        ("中文，中文。", 32.0),
        ("中文，中文。", 40.0),
    ] {
        let style = p3_style().white_space(WhiteSpaceMode::Preserve);
        let baseline = p3_layout(text, width, f32::INFINITY, i32::MAX, 16.0, style.build());
        let marked = p3_layout(
            text,
            width,
            f32::INFINITY,
            i32::MAX,
            16.0,
            p3_style()
                .white_space(WhiteSpaceMode::Preserve)
                .inline_ellipsis("…")
                .build(),
        );
        hung_punctuation |= baseline
            .lines
            .iter()
            .any(|line| line.hanging_punctuation_advance > 0.0);
        assert_eq!(marked.lines, baseline.lines, "{text} @ {width}");
        assert_eq!(marked.layout.white_space, baseline.layout.white_space);
    }
    assert!(hung_punctuation);
}

#[test]
fn p3_block_budget_counts_preserved_spaces_and_tab_stops_before_marker() {
    for (text, width, end, body) in [("a   b", 44.0, 2, 24.0), ("a\tbc", 52.0, 2, 32.0)] {
        let result = p3_layout(
            text,
            width,
            f32::INFINITY,
            1,
            16.0,
            p3_style()
                .white_space(WhiteSpaceMode::Preserve)
                .tab_size(TabSize::LayoutUnits(32.0))
                .block_ellipsis(Ellipsis::new("…").offset(4.0))
                .build(),
        );
        let line = &result.lines[0];
        assert_eq!(line.range, text_range(0, end), "{text}");
        assert_eq!(body_advance(&result, 0), body);
        assert_eq!(line.visual_width, width - 4.0);
        assert_eq!(line.alignment_width, line.visual_width);
        assert_eq!(
            result.layout.white_space.line_adjustments,
            result.debug.line_white_space_adjustments
        );
        assert!(
            result
                .layout
                .white_space
                .line_adjustments
                .iter()
                .all(|d| d.adjustment.hanging_advance == 0.0)
        );
    }
}

#[test]
fn p3_partial_punctuation_geometry_matches_final_clusters() {
    let result = p3_layout(
        "甲……乙丙\n丁。",
        48.0,
        f32::INFINITY,
        i32::MAX,
        16.0,
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis("…")
            .build(),
    );
    assert_eq!(result.lines[0].range, text_range(0, 2));
    assert_eq!(result.clusters[1].range, text_range(1, 2));
    let first = &result.layout.clusters[0];
    assert_eq!(first.range, text_range(1, 2));
    assert_eq!(first.base_advance, 16.0);
    assert_eq!(result.debug.geometry_decisions[0].debug.source_text, "…");
    for record in &result.layout.clusters {
        let cluster = result.clusters.iter().find(|c| c.range == record.range);
        assert_eq!(
            cluster.map(|c| c.advance),
            Some(record.resolved_advance),
            "{record:?}"
        );
    }
    for record in &result.debug.geometry_decisions {
        let cluster = result.clusters.iter().find(|c| c.range == record.range);
        assert_eq!(
            cluster.map(|c| c.advance),
            Some(record.resolved_advance),
            "{record:?}"
        );
    }
}

#[test]
fn p3_autowrap_target_line_justifies_body_but_not_marker() {
    let result = p3_layout(
        "中文中文中文中文中文",
        100.0,
        f32::INFINITY,
        1,
        16.0,
        p3_style().block_ellipsis("…").build(),
    );
    assert_eq!(1, result.lines.len());
    let line = &result.lines[0];
    assert_eq!(LineEndReason::AutoWrap, line.end_reason);
    let body = body_advance(&result, 0);
    assert_eq!(16.0, line.visual_width - body);
    assert!((line.visual_width - 100.0).abs() < 0.01, "{line:?}");
    assert!((body - 84.0).abs() < 0.01, "{body}");
    assert!(
        result
            .debug
            .justification_decisions
            .iter()
            .flat_map(|decision| &decision.allocations)
            .all(|allocation| allocation.cluster_range.end() <= line.range.end())
    );
}

#[test]
fn p3_justification_and_diagnostics_exclude_reserved_space_and_marker_gap() {
    let result = p3_layout(
        "中文中文中文中文中文",
        112.0,
        f32::INFINITY,
        1,
        16.0,
        p3_style()
            .block_ellipsis(Ellipsis::new("A").offset(12.0))
            .build(),
    );
    let line = &result.lines[0];
    assert_eq!(line.end_reason, LineEndReason::AutoWrap);
    assert_eq!(line.range, text_range(0, 5));
    assert!((body_advance(&result, 0) - 82.0).abs() < 0.01);
    assert!((line.visual_width - 100.0).abs() < 0.01);
    let decision = &result.debug.justification_decisions[0];
    assert_eq!(decision.line_range, line.range);
    assert_eq!(decision.deficit_before, 2.0);
    assert!(decision.deficit_after.abs() < 0.01);
}

#[test]
fn p3_marker_boundary_spacing_counts_toward_offset_and_alignment() {
    for (text, marker) in [("甲\n乙", "A"), ("A\n乙", "甲")] {
        for (budget, expected_end, width) in [(34.0, 1, 34.0), (33.0, 0, 16.0)] {
            let result = p3_layout(
                text,
                64.0,
                f32::INFINITY,
                1,
                16.0,
                p3_style()
                    .last_line_alignment(LastLineAlignment::End)
                    .block_ellipsis(Ellipsis::new(marker).offset(64.0 - budget))
                    .build(),
            );
            let line = &result.lines[0];
            assert_eq!(line.range, text_range(0, expected_end));
            assert_eq!(line.visual_width, width, "{text} + {marker}");
            assert_eq!(line.indent + line.alignment_width, budget);
        }
    }
}

#[test]
fn p3_partial_western_cluster_keeps_leading_auto_space() {
    let mut request = input("甲office");
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .first_line_indent(Some(Ic { count: 71.0 }))
        .inline_ellipsis("…")
        .build();
    let result =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(&NO_P3_HYPHENATOR)
            .build()
            .layout(request);
    assert_eq!(result.lines[0].range, text_range(0, 2));
    assert_eq!(result.clusters[1].advance, 18.0);
    let positioned = positioned_clusters(&result);
    assert_eq!(positioned[1].draw_x - positioned[1].left, 2.0);
    assert_eq!(result.lines[0].visual_width, 50.0);
}

#[test]
fn p3_mandatory_break_alignment_uses_offset_adjusted_budget() {
    for (alignment, expected_indent) in [
        (LastLineAlignment::Start, 0.0),
        (LastLineAlignment::Center, 125.0),
        (LastLineAlignment::End, 250.0),
    ] {
        let result = p3_layout(
            "甲\n乙",
            300.0,
            f32::INFINITY,
            1,
            10.0,
            p3_style()
                .last_line_alignment(alignment)
                .block_ellipsis(Ellipsis::new("……").offset(20.0))
                .build(),
        );
        assert_eq!(1, result.lines.len());
        let line = &result.lines[0];
        assert_eq!(LineEndReason::MandatoryBreak, line.end_reason);
        assert_eq!(30.0, line.visual_width);
        assert_eq!(expected_indent, line.indent);
        assert_eq!(
            expected_indent + 30.0,
            occupied_bounds(&result).unwrap().right
        );
    }
}

#[test]
fn p3_boundaries_offset_wider_than_line_marker_equal_budget_and_marker_only() {
    // offset 超过行宽时预算为负，整枚标记都放不下，不截断。
    let impossible = p3_layout(
        &"甲".repeat(12),
        100.0,
        f32::INFINITY,
        i32::MAX,
        10.0,
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis(Ellipsis::new("……").offset(150.0))
            .build(),
    );
    assert_eq!(120.0, body_advance(&impossible, 0));
    assert_eq!(120.0, impossible.lines[0].visual_width);
    // 标记宽度等于预算且仅剩标记：对象宽 30、行宽 20、标记宽 20。
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(&NO_P3_HYPHENATOR)
            .build();
    let marker_only = engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from("\u{fffc}")),
            LayoutConstraints::with_defaults(20.0),
        )
        .text_style(TextStyle::builder().font_size(10.0).build())
        .paragraph_style(p3_style().inline_ellipsis("……").build())
        .inline_objects(vec![InlineObjectSpan::with_fixed_boundaries(
            text_range(0, 1),
            30.0,
            10.0,
            3.0,
        )])
        .build(),
    );
    assert_eq!(IntRange::EMPTY, marker_only.lines[0].cluster_range);
    assert_eq!(20.0, marker_only.lines[0].visual_width);
}

#[test]
fn p3_two_directions_use_independent_offsets_and_markers() {
    let result = p3_layout(
        "甲甲甲\n乙\n丙",
        20.0,
        f32::INFINITY,
        2,
        10.0,
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis(Ellipsis::new("…").offset(10.0))
            .block_ellipsis("……")
            .build(),
    );
    assert_eq!(2, result.lines.len());
    assert_eq!(10.0, result.lines[0].visual_width);
    assert_eq!(IntRange::EMPTY, result.lines[0].cluster_range);
    assert_eq!(20.0, result.lines[1].visual_width);
    assert_eq!(IntRange::EMPTY, result.lines[1].cluster_range);
}

#[test]
fn p3_partial_cluster_preserves_fallback_face_and_subcluster_origins() {
    let backend = stub_backend_with_transform(
        |req: &FontBackendRequest, mut result: FontBackendShapingResult| {
            if req.display_text == "of" {
                let face = FontFaceId::with_resource_id("prefix-fallback");
                result.face = face.clone();
                result.shaping.clusters = vec![
                    Cluster::new(text_range(0, 1), Text::from("o"), face.clone(), 13.0),
                    Cluster::new(text_range(1, 2), Text::from("f"), face.clone(), 19.0),
                ];
                let run = &mut result.shaping.glyph_runs[0];
                run.font_face = face;
                run.glyphs = vec![
                    Glyph::builder(41, text_range(0, 1), 13.0).x(0.25).build(),
                    Glyph::builder(42, text_range(1, 2), 19.0)
                        .x(-0.5)
                        .y(1.0)
                        .build(),
                ];
            }
            result
        },
    );
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(backend))
        .hyphenator(&NO_P3_HYPHENATOR)
        .build();
    let mut request = input("office");
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .first_line_indent(Some(Ic { count: 72.0 }))
        .inline_ellipsis("…")
        .build();
    let result = engine.layout(request);
    let run = &result.glyph_runs[0];
    assert_eq!(run.range, text_range(0, 2));
    assert_eq!(
        run.font_face,
        FontFaceId::with_resource_id("prefix-fallback")
    );
    assert_eq!(run.glyphs.len(), 2);
    assert!(
        run.glyphs
            .iter()
            .all(|glyph| glyph.cluster_range == run.range)
    );
    assert_eq!((41, 0.25), (run.glyphs[0].id, run.glyphs[0].x));
    assert_eq!(
        (42, 12.5, 1.0),
        (run.glyphs[1].id, run.glyphs[1].x, run.glyphs[1].y)
    );
}

#[test]
fn p3_long_cluster_limits_reshaping_work_and_keeps_the_fitting_prefix() {
    for n in [64usize, 128, 256] {
        let work = std::sync::Arc::new(AtomicUsize::new(0));
        let counter = work.clone();
        let backend = stub_backend_with_transform(
            move |req: &FontBackendRequest, result: FontBackendShapingResult| {
                if req.display_text != "…" {
                    counter.fetch_add(
                        req.display_text.scalar_len().value() as usize,
                        Ordering::Relaxed,
                    );
                }
                result
            },
        );
        let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(backend))
            .hyphenator(&NO_P3_HYPHENATOR)
            .build();
        let mut request = input(&"α".repeat(n));
        request.constraints = LayoutConstraints::with_defaults((n + 4) as f32 * 16.0);
        request.paragraph_style = p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .first_line_indent(Some(Ic {
                count: (n + 1) as f32,
            }))
            .build();
        assert_eq!(1, engine.layout(request.clone()).clusters.len());
        work.store(0, Ordering::Relaxed);
        request.paragraph_style.inline_ellipsis = Some(Ellipsis::new("…"));
        let result = engine.layout(request);
        assert_eq!(text_range(0, 2), result.lines[0].range);
        assert_eq!(48.0, result.lines[0].visual_width);
        let total = work.load(Ordering::Relaxed);
        assert!(
            total <= n * (n.ilog2() as usize + 6),
            "n={n}, shaped={total}"
        );
    }
}

#[test]
fn p3_long_cluster_checks_nearby_non_monotone_prefixes() {
    let backend = stub_backend_with_transform(
        |req: &FontBackendRequest, mut result: FontBackendShapingResult| {
            if req.display_text == "αααα" {
                result.shaping.clusters[0].advance = 30.0;
            }
            result
        },
    );
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(backend)).build();
    let mut request = input(&"α".repeat(64));
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .first_line_indent(Some(Ic { count: 72.0 }))
        .inline_ellipsis("…")
        .build();
    let result = engine.layout(request);
    assert_eq!(text_range(0, 4), result.lines[0].range);
    assert_eq!(46.0, result.lines[0].visual_width);
}

#[test]
fn p5_over_budget_words_are_not_reshaped() {
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let backend = stub_backend_with_transform(
        move |req: &FontBackendRequest, result: FontBackendShapingResult| {
            if req.range.start() > scalar_offset(0) {
                counter.fetch_add(1, Ordering::Relaxed);
            }
            result
        },
    );
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(backend))
        .hyphenator(&NO_P3_HYPHENATOR)
        .build();
    let mut request = input("office layout rendering selection typography");
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .first_line_indent(Some(Ic { count: 72.0 }))
        .build();
    let original = engine.layout(request.clone());
    assert!(original.clusters.len() > 1);
    assert!(calls.swap(0, Ordering::Relaxed) > 0);
    request.paragraph_style.inline_ellipsis = Some(Ellipsis::new("…"));
    let result = engine.layout(request);
    assert_eq!(text_range(0, 2), result.lines[0].range);
    assert_eq!(48.0, result.lines[0].visual_width);
    assert_eq!(0, calls.load(Ordering::Relaxed));
}

#[test]
fn p5_zero_advance_prefix_can_fill_the_exact_budget_with_auto_space() {
    let backend = stub_backend_with_transform(
        |req: &FontBackendRequest, mut result: FontBackendShapingResult| {
            if req.display_text == "o" {
                result.shaping.clusters[0].advance = 0.0;
            }
            result
        },
    );
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(backend))
        .hyphenator(&NO_P3_HYPHENATOR)
        .build();
    let mut request = input("甲office");
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .first_line_indent(Some(Ic { count: 71.0 }))
        .inline_ellipsis(Ellipsis::new("").offset(46.0))
        .build();
    let result = engine.layout(request);
    assert_eq!(text_range(0, 2), result.lines[0].range);
    assert_eq!(18.0, result.lines[0].visual_width);
    assert_eq!(2.0, result.clusters[1].leading_layout_advance);
}

#[test]
fn p4_line_markers_keep_disjoint_source_ranges_and_local_glyphs() {
    let result = p3_layout(
        "甲乙丙丁\n戊己庚辛\n壬癸",
        30.0,
        f32::INFINITY,
        2,
        10.0,
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis("…")
            .block_ellipsis("……")
            .build(),
    );
    assert_eq!(
        "甲乙丙丁\n戊己庚辛\n壬癸",
        result.input.content.text.as_str()
    );
    for (index, direction, start, end, hidden_end) in [(0, Inline, 0, 2, 5), (1, Block, 5, 6, 12)] {
        let line = &result.lines[index];
        let ellipsis = line.ellipsis.as_ref().unwrap();
        assert_eq!(direction, ellipsis.direction);
        assert_eq!(text_range(start, end), line.range);
        assert_eq!(text_range(end, hidden_end), ellipsis.hidden_range);
        assert_eq!(Some(scalar_offset(end - 1)), ellipsis.style_source);
        assert_eq!(10.0, ellipsis.font_size);
        let bounds = line.ellipsis_bounds().unwrap();
        assert_eq!(body_advance(&result, index), bounds.left);
        assert_eq!(30.0, bounds.right);
        assert_eq!(
            scalar_offset(0),
            ellipsis.marker.glyph_runs[0].range.start()
        );
        assert_eq!(
            ellipsis.marker.text.scalar_len(),
            ellipsis.marker.glyph_runs.last().unwrap().range.end()
        );
    }
}

#[test]
fn p4_hit_selection_and_replay_exclude_multiple_hidden_ranges() {
    let result = p3_layout(
        "甲乙丙丁戊己\n庚辛壬癸",
        20.0,
        f32::INFINITY,
        3,
        10.0,
        p3_style()
            .text_wrap(TextWrapMode::NoWrap)
            .inline_ellipsis("…")
            .build(),
    );
    let replay = to_replay_index(&result);
    let index = &replay.interaction;
    assert_eq!(2, replay.glyphs_by_cluster_range.len());
    assert_eq!(2, replay.open_type_features_by_cluster_range.len());
    for (i, line) in result.lines.iter().enumerate() {
        let hidden = line.ellipsis.as_ref().unwrap().hidden_range;
        let end = hidden.start();
        let y = line.baseline;
        assert_eq!(end, get_offset_for_position(&result, 15.0, y));
        assert_eq!(end, get_selection_offset_for_position(&result, 15.0, y));
        assert_eq!(end, index.selection_offset_for_position(&result, 15.0, y));
        #[cfg(feature = "editing")]
        {
            let cursor = tiqian::editing::Cursor::from_point(&result, index, 15.0, y);
            assert_eq!(end, cursor.offset());
            assert_eq!(end, cursor.line_end(&result, index).offset());
        }
        assert_eq!(
            None,
            get_selection_word_boundary_for_position(&result, 15.0, y)
        );
        assert_eq!(
            None,
            index.selection_word_range_for_position(&result, 15.0, y)
        );
        assert_eq!(i as i32, index.line_for_offset(&result, hidden.end() - 1));
        assert_eq!(
            get_cursor_rect(&result, end),
            index.cursor_rect(&result, hidden.end() - 1, 1.0)
        );
        assert_eq!(10.0, get_cursor_rect(&result, end).left);
        assert!(get_bounding_boxes(&result, hidden).is_empty());
        assert!(index.selection_boxes(&result, hidden).is_empty());
        assert_eq!(10.0, index.selection_boxes(&result, line.range)[0].right);
    }
}

#[test]
fn p4_marker_ink_uses_its_own_origin_and_inherited_baseline() {
    use tiqian::core::geometry::Rect;
    use tiqian::core::layout_paint_bounds::visible_paint_overhang;
    let backend = stub_backend_with_transform(
        |req: &FontBackendRequest, mut result: FontBackendShapingResult| {
            if req.text == "…" {
                let glyph = &mut result.shaping.glyph_runs[0].glyphs[0];
                glyph.x = 1.0;
                glyph.y = -2.0;
                glyph.bounds = Some(Rect {
                    left: -1.0,
                    top: -8.0,
                    right: 21.0,
                    bottom: 2.0,
                });
            }
            result
        },
    );
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(backend)).build();
    let mut request = input("甲乙丙丁");
    request.content.spans.push(TextSpan {
        range: text_range(0, 1),
        style: TextStyle::builder()
            .font_size(20.0)
            .baseline_shift(3.0)
            .build(),
    });
    request.constraints = LayoutConstraints::with_defaults(36.0);
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .inline_ellipsis(Ellipsis::new("…").offset(-4.0))
        .build();
    let result = engine.layout(request);
    let line = &result.lines[0];
    let marker = line.ellipsis.as_ref().unwrap();
    assert_eq!((20.0, 3.0), (marker.font_size, marker.baseline_shift));
    assert_eq!(40.0, occupied_bounds(&result).unwrap().right);
    assert_eq!(
        Some(Rect {
            left: 20.0,
            top: line.baseline - 7.0,
            right: 42.0,
            bottom: line.baseline + 3.0,
        }),
        glyph_ink_bounds(&result)
    );
    assert_eq!(2.0, visible_paint_overhang(&result, 36.0, 24.0, None).right);

    let mut empty = input("");
    empty.constraints = LayoutConstraints::with_defaults(36.0)
        .with_block_continuation(BlockContinuation::Hidden);
    empty.paragraph_style = p3_style().block_ellipsis("…").build();
    let empty = engine.layout(empty);
    let line = empty.layout.empty_line.as_ref().unwrap();
    assert_eq!(line.ellipsis_bounds(), occupied_bounds(&empty));
    assert_eq!(22.0, glyph_ink_bounds(&empty).unwrap().right);
    assert_eq!(6.0, visible_paint_overhang(&empty, 36.0, 24.0, None).right);
}

#[test]
fn p4_only_paint_layers_extend_to_marker_not_link_or_selection() {
    use tiqian::core::text_model::{
        RichTextLayer, RichTextLayerKind, RichTextPaint, RichTextSemantic, RichTextSpan,
    };
    let mut request = input("甲乙丙丁戊");
    request.constraints = LayoutConstraints::with_defaults(64.0);
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .inline_ellipsis(Ellipsis::new("…").offset(16.0))
        .build();
    request.rich_text.push(RichTextSpan {
        range: text_range(1, 5),
        layers: [
            RichTextLayerKind::Text,
            RichTextLayerKind::Background {
                background: Default::default(),
            },
            RichTextLayerKind::Underline {
                line: Default::default(),
            },
            RichTextLayerKind::LineThrough {
                line: Default::default(),
            },
        ]
        .into_iter()
        .map(|kind| RichTextLayer {
            kind,
            paints: vec![RichTextPaint::default()],
            id: None,
        })
        .collect(),
        semantics: vec![RichTextSemantic::Link {
            id: None,
            target: "https://example.org".into(),
        }],
    });
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let result = engine.layout(request);
    let replay = to_replay_index(&result);
    assert_eq!(text_range(0, 2), result.lines[0].range);
    assert_eq!(
        32.0,
        replay
            .interaction
            .selection_boxes(&result, text_range(1, 5))[0]
            .right
    );
    assert_eq!(32.0, get_bounding_boxes(&result, text_range(1, 5))[0].right);
    assert!(replay.rich_text_segments.iter().all(|s| s.right == 32.0));
    assert_eq!(48.0, replay.rich_text_background_segments[0].right);
    assert_eq!(2, replay.rich_text_decoration_segments.len());
    assert!(
        replay
            .rich_text_decoration_segments
            .iter()
            .all(|s| s.right == 48.0)
    );
    assert_eq!(3, replay.rich_text_layer_cluster_segments.len());
    assert!(
        replay
            .rich_text_layer_cluster_segments
            .iter()
            .all(|s| s.right == 48.0)
    );
    assert_eq!(
        result.rich_text_background_segments(),
        replay.rich_text_background_segments
    );
    assert_eq!(
        result.rich_text_decoration_segments(),
        replay.rich_text_decoration_segments
    );
}

#[test]
fn p4_hidden_annotations_objects_and_dots_have_no_geometry() {
    use tiqian::core::text_model::{DecorationKind, DecorationSpan, RubyKind};
    let mut request = input("甲乙丙丁戊");
    request.constraints = LayoutConstraints::with_defaults(32.0);
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .inline_ellipsis("…")
        .build();
    request.ruby_spans = vec![
        RubySpan::new(text_range(1, 2), Text::from("yǐ")),
        RubySpan::with_kind(text_range(2, 3), Text::from("ㄅㄧㄥˇ"), RubyKind::Bopomofo),
    ];
    request
        .inline_objects
        .push(InlineObjectSpan::with_fixed_boundaries(
            text_range(3, 4),
            20.0,
            15.0,
            5.0,
        ));
    request.decorations.push(DecorationSpan {
        range: text_range(0, 5),
        kind: DecorationKind::Emphasis,
        id: None,
    });
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let result = engine.layout(request);
    assert_eq!(text_range(0, 1), result.lines[0].range);
    assert!(result.layout.annotations.ruby.is_empty());
    assert!(result.layout.annotations.bopomofo.is_empty());
    assert!(result.layout.inline_objects.is_empty());
    assert_eq!(1, result.layout.decorations.emphasis_dots.len());
    assert_eq!(
        text_range(0, 1),
        result.layout.decorations.emphasis_dots[0].cluster_range
    );
}

#[test]
fn p4_word_at_partial_cluster_does_not_select_hidden_suffix() {
    let mut request = input("office");
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .first_line_indent(Some(Ic { count: 72.0 }))
        .inline_ellipsis("…")
        .build();
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(&NO_P3_HYPHENATOR)
            .build();
    let result = engine.layout(request);
    let index = to_replay_index(&result).interaction;
    assert_eq!(
        Some(text_range(0, 2)),
        index.selection_word_range_for_position(&result, 1160.0, 10.0)
    );
    assert_eq!(
        None,
        index.selection_word_range_for_position(&result, 1190.0, 10.0)
    );
}

#[test]
fn p4_marker_only_uses_default_style_and_has_one_caret() {
    let mut request = input("甲乙丙");
    request.constraints = LayoutConstraints::with_defaults(16.0);
    request.content.spans.push(TextSpan {
        range: text_range(0, 3),
        style: TextStyle::builder()
            .font_size(32.0)
            .baseline_shift(5.0)
            .build(),
    });
    request.paragraph_style = p3_style()
        .text_wrap(TextWrapMode::NoWrap)
        .inline_ellipsis("…")
        .build();
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let result = engine.layout(request);
    let line = &result.lines[0];
    let ellipsis = line.ellipsis.as_ref().unwrap();
    assert_eq!(None, ellipsis.style_source);
    assert_eq!((16.0, 0.0), (ellipsis.font_size, ellipsis.baseline_shift));
    assert_eq!(text_range(0, 3), ellipsis.hidden_range);
    assert_eq!(1, line.ellipsis_glyphs().count());
    let replay = to_replay_index(&result);
    assert!(replay.glyphs_by_cluster_range.is_empty());
    assert!(replay.interaction.positioned_clusters.is_empty());
    assert_eq!(
        scalar_offset(0),
        get_offset_for_position(&result, 15.0, line.baseline)
    );
    assert_eq!(
        get_cursor_rect(&result, scalar_offset(0)),
        get_cursor_rect(&result, scalar_offset(3))
    );
    assert!(
        replay
            .interaction
            .selection_boxes(&result, ellipsis.hidden_range)
            .is_empty()
    );
}

#[test]
fn p4_technical_retry_reuses_only_the_final_block_marker() {
    use tiqian::core::layout_model::EmergencyTrackingReason;
    use tiqian::core::text_model::{LineBreakPolicy, LineBreakSpan};
    let mut request = input("中文中 aa bb 中文中文中文中文中文中文");
    request.content.line_break_spans.push(LineBreakSpan {
        range: text_range(0, request.content.text.scalar_len().value()),
        policy: LineBreakPolicy::ProgressiveTechnical,
    });
    request.constraints = LayoutConstraints::with_max_lines(96.0, 2);
    request.paragraph_style = p3_style().block_ellipsis("…").build();
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let first = engine.layout(request.clone());
    assert!(
        first
            .debug
            .emergency_tracking_eligibility_decisions
            .iter()
            .any(|d| matches!(
                d.reason,
                EmergencyTrackingReason::CurrentLineTechnicalTierRejection(_)
            ))
    );
    assert!(first.lines[0].ellipsis.is_none());
    assert_eq!(Block, first.lines[1].ellipsis.as_ref().unwrap().direction);
    let mut reused = engine.layout(input(""));
    engine.layout_into(request.clone(), &mut reused);
    assert_eq!(first, reused);
    request.constraints = LayoutConstraints::with_defaults(96.0)
        .with_block_continuation(BlockContinuation::Hidden);
    engine.layout_into(request.clone(), &mut reused);
    assert!(!reused.layout.has_hidden_lines);
    assert!(reused.debug.emergency_tracking_eligibility_decisions.iter().any(|d| matches!(
        d.reason,
        EmergencyTrackingReason::CurrentLineTechnicalTierRejection(_)
    )));
    assert_eq!(1, reused.lines.iter().filter(|line| line.ellipsis.is_some()).count());
    assert_eq!(Block, reused.lines.last().unwrap().ellipsis.as_ref().unwrap().direction);
    assert_eq!(engine.layout(request.clone()), reused);
    request.constraints = LayoutConstraints::with_max_height(96.0, first.lines[0].bottom - 1.0);
    engine.layout_into(request, &mut reused);
    assert!(reused.lines.is_empty());
    assert!(to_replay_index(&reused).glyphs_by_cluster_range.is_empty());
}

#[test]
fn p3_layout_into_clears_ellipsis_and_restores_original_clusters() {
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(&NO_P3_HYPHENATOR)
            .build();
    let mut request = input("office\noffice\noffice");
    request.paragraph_style = p3_style().text_wrap(TextWrapMode::NoWrap).build();
    let mut result = engine.layout(request.clone());
    let full = result.clone();
    request.paragraph_style.inline_ellipsis = Some(Ellipsis::new("…"));
    request.constraints = LayoutConstraints::with_defaults(48.0);
    engine.layout_into(request.clone(), &mut result);
    assert_eq!(3, result.lines.len());
    assert!(result.lines.iter().all(|line| line.range.length() == 2));
    let markers: Vec<_> = result
        .lines
        .iter()
        .map(|line| &line.ellipsis.as_ref().unwrap().marker)
        .collect();
    assert!(std::sync::Arc::ptr_eq(
        &markers[0].glyph_runs,
        &markers[2].glyph_runs
    ));
    request.constraints = LayoutConstraints::with_max_lines(1200.0, 1);
    request.paragraph_style.block_ellipsis = Some(Ellipsis::new("..."));
    engine.layout_into(request.clone(), &mut result);
    assert_eq!(1, result.lines.len());
    assert!(result.lines[0].visual_width > full.lines[0].visual_width);
    assert_eq!(
        "...",
        result.lines[0]
            .ellipsis
            .as_ref()
            .unwrap()
            .marker
            .text
            .as_str()
    );
    engine.layout_into(input(""), &mut result);
    assert!(result.lines.is_empty());
    engine.layout_into(full.input.clone(), &mut result);
    assert_eq!(full, result);
}

#[test]
fn p3_partial_cluster_truncation_reshapes_retained_prefix() {
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(&NO_P3_HYPHENATOR)
            .build();
    let result = engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from("office")),
            LayoutConstraints::with_defaults(1200.0),
        )
        .paragraph_style(
            ParagraphStyle::builder()
                .white_space(WhiteSpaceMode::PreserveBreaks)
                .text_wrap(TextWrapMode::NoWrap)
                .first_line_indent(Some(Ic { count: 72.0 }))
                .line_length_grid(LineLengthGrid::with_enabled(false))
                .line_height(Some(24.0))
                .inline_ellipsis("…")
                .build(),
        )
        .build(),
    );
    assert_eq!(1, result.lines.len());
    assert_eq!(IntRange::new(0, 0), result.lines[0].cluster_range);
    assert_eq!("of", result.clusters[0].text.as_str());
    assert_eq!(text_range(0, 2), result.clusters[0].range);
    assert_eq!(32.0, result.clusters[0].advance);
    assert_eq!(48.0, result.lines[0].visual_width);
    assert_eq!(1152.0, result.lines[0].indent);
    assert_eq!(1200.0, occupied_bounds(&result).unwrap().right);
    assert!(
        result
            .glyph_runs
            .iter()
            .any(|run| run.range == text_range(0, 2) && run.advance == 32.0)
    );
}
