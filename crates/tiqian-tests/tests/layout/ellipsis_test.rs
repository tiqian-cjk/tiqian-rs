use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use super::font_backend_test_support::stub_backend_with_transform;
use crate::support::DeterministicStubFontBackend;
use tiqian::api::ParagraphBuilder;
use tiqian::clreq::clreq_profile::BuiltInClreqProfileResolver;
use tiqian::common::HashMap;
use tiqian::core::font_face::FontFaceId;
use tiqian::core::geometry::{LayoutConstraints, scalar_offset, text_range};
use tiqian::core::layout_model::{Cluster, Glyph};
use tiqian::core::text::Text;
use tiqian::core::text_model::{
    Ellipsis, InlineObjectSpan, LayoutInput, ParagraphStyle, RubySpan, TextSpan, TextStyle,
    TextWrapMode, TiqianTextContent,
};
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
