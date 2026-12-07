use crate::support::DeterministicStubFontBackend;
use tiqian::api::ParagraphLayoutEngineBuilder;
use tiqian::core::geometry::{LayoutConstraints, text_range};
use tiqian::core::layout_model::BopomofoGlyphRole;
use tiqian::core::text::Text;
use tiqian::core::text_model::{
    LayoutInput, ParagraphStyle, RubyKind, RubySpan, TextSpan, TextStyle, TiqianTextContent,
};
use tiqian::core::units::Ic;

fn layout(
    ruby_spans: Vec<RubySpan>,
    spans: Vec<TextSpan>,
) -> tiqian::core::layout_model::LayoutResult {
    ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
        .build()
        .layout(
            LayoutInput::builder(
                TiqianTextContent::builder(Text::from("中文"))
                    .spans(spans)
                    .build(),
                LayoutConstraints::with_defaults(4000.0),
            )
            .paragraph_style(
                ParagraphStyle::builder()
                    .first_line_indent(Some(Ic::ZERO))
                    .build(),
            )
            .ruby_spans(ruby_spans)
            .build(),
        )
}

#[test]
fn bopomofo_symbols_and_tones_occupy_right_side_annotation_zone() {
    let result = layout(
        vec![
            RubySpan::with_kind(text_range(0, 1), Text::from("ㄓㄨㄥ"), RubyKind::Bopomofo),
            RubySpan::with_kind(text_range(1, 2), Text::from("ㄔㄤˊ"), RubyKind::Bopomofo),
        ],
        Vec::new(),
    );
    let zhong = result
        .debug
        .bopomofo_decisions
        .iter()
        .find(|decision| decision.base_range.start().value() == 0)
        .unwrap();
    let chang = result
        .debug
        .bopomofo_decisions
        .iter()
        .find(|decision| decision.base_range.start().value() == 1)
        .unwrap();

    assert_eq!(700, zhong.font_weight);
    assert_eq!(
        3,
        zhong
            .placements
            .iter()
            .filter(|placement| placement.role == BopomofoGlyphRole::Symbol)
            .count()
    );
    assert!(
        zhong
            .placements
            .iter()
            .all(|placement| placement.left >= 15.9)
    );
    assert_eq!(
        2,
        chang
            .placements
            .iter()
            .filter(|placement| placement.role == BopomofoGlyphRole::Symbol)
            .count()
    );
    assert_eq!(
        1,
        chang
            .placements
            .iter()
            .filter(|placement| placement.role == BopomofoGlyphRole::Tone)
            .count()
    );
}

#[test]
fn bopomofo_reserves_annotated_base_without_changing_unannotated_neighbor() {
    let plain = layout(Vec::new(), Vec::new());
    let annotated = layout(
        vec![RubySpan::with_kind(
            text_range(0, 1),
            Text::from("ㄓㄨㄥ"),
            RubyKind::Bopomofo,
        )],
        Vec::new(),
    );

    assert!(annotated.clusters[0].advance > plain.clusters[0].advance);
    assert_eq!(plain.clusters[1].advance, annotated.clusters[1].advance);
}

#[test]
fn bopomofo_font_weight_follows_annotated_base_plus_three_steps() {
    let weighted = layout(
        vec![
            RubySpan::with_kind(text_range(0, 1), Text::from("ㄓㄨㄥ"), RubyKind::Bopomofo),
            RubySpan::with_kind(text_range(1, 2), Text::from("ㄨㄣˊ"), RubyKind::Bopomofo),
        ],
        vec![
            TextSpan {
                range: text_range(0, 1),
                style: TextStyle::builder().font_weight(500).build(),
            },
            TextSpan {
                range: text_range(1, 2),
                style: TextStyle::builder().font_weight(700).build(),
            },
        ],
    );
    assert_eq!(
        800,
        weighted
            .debug
            .bopomofo_decisions
            .iter()
            .find(|decision| decision.base_range == text_range(0, 1))
            .unwrap()
            .font_weight
    );
    assert_eq!(
        900,
        weighted
            .debug
            .bopomofo_decisions
            .iter()
            .find(|decision| decision.base_range == text_range(1, 2))
            .unwrap()
            .font_weight
    );
}

#[test]
fn bopomofo_decision_keeps_source_reading_for_copy() {
    let neutral = layout(
        vec![RubySpan::with_kind(
            text_range(0, 1),
            Text::from("˙ㄉㄜ"),
            RubyKind::Bopomofo,
        )],
        Vec::new(),
    );
    let decision = &neutral.debug.bopomofo_decisions[0];
    assert_eq!("˙ㄉㄜ", decision.text);
    assert_eq!(
        vec!["˙", "ㄉ", "ㄜ"],
        decision
            .placements
            .iter()
            .map(|placement| placement.text.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(BopomofoGlyphRole::Neutral, decision.placements[0].role);
}

#[test]
fn bopomofo_annotation_locale_does_not_replace_simplified_base_locale() {
    let neutral = layout(
        vec![RubySpan::with_kind(
            text_range(0, 1),
            Text::from("˙ㄉㄜ"),
            RubyKind::Bopomofo,
        )],
        Vec::new(),
    );
    let decision = &neutral.debug.bopomofo_decisions[0];
    assert_eq!("zh-Hans", neutral.input.text_style.locale);
    assert_eq!("zh-TW", decision.locale);
}

#[test]
fn relayout_reuses_visible_bopomofo_shapes_and_refreshes_metrics() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    };
    use tiqian::core::font_face::FontFaceId;
    use tiqian::font::{font_metrics::FontMetricsRequest, font_policy::RawFontMetrics};
    use tiqian::shaping::font_backend::{
        FontBackend, FontBackendRequest, FontBackendShapingResult,
    };
    use tiqian::shaping::replayable_font_backend::{
        FontBackendCapabilityReport, ReplayableFontCatalog, ReplayableFontFaceDescriptor,
    };

    #[derive(Clone, Default)]
    struct CountingBackend {
        stub: DeterministicStubFontBackend,
        bopomofo_calls: Arc<AtomicUsize>,
        added_ascent: Arc<AtomicUsize>,
    }

    impl ReplayableFontCatalog for CountingBackend {
        fn faces(&self) -> &[ReplayableFontFaceDescriptor] {
            self.stub.faces()
        }

        fn capability_report(&self) -> &FontBackendCapabilityReport {
            self.stub.capability_report()
        }

        fn face(&self, id: &FontFaceId) -> Option<&ReplayableFontFaceDescriptor> {
            self.stub.face(id)
        }
    }

    impl FontBackend for CountingBackend {
        fn shape(&self, request: &FontBackendRequest) -> FontBackendShapingResult {
            if request
                .open_type_features
                .iter()
                .any(|feature| feature == "vert=1")
            {
                self.bopomofo_calls.fetch_add(1, Relaxed);
            }
            self.stub.shape(request)
        }

        fn metrics(&self, request: &FontMetricsRequest) -> RawFontMetrics {
            let mut metrics = self.stub.metrics(request);
            metrics.ascent += self.added_ascent.load(Relaxed) as f32;
            metrics
        }
    }

    let backend = CountingBackend::default();
    let new_engine = || ParagraphLayoutEngineBuilder::new(Box::new(backend.clone())).build();
    let input = |constraints, weight| {
        LayoutInput::builder(
            TiqianTextContent::builder(Text::from("甲乙中，丁。")).build(),
            constraints,
        )
        .text_style(TextStyle::builder().font_weight(weight).build())
        .paragraph_style(
            ParagraphStyle::builder()
                .first_line_indent(Some(Ic::ZERO))
                .build(),
        )
        .ruby_spans(vec![RubySpan::with_kind(
            text_range(2, 3),
            Text::from("ㄓㄨㄥˋ"),
            RubyKind::Bopomofo,
        )])
        .build()
    };

    let mut engine = new_engine();
    let hidden = engine.layout(input(LayoutConstraints::with_max_lines(45.0, 1), 400));
    assert!(hidden.layout.annotations.bopomofo.is_empty());
    assert_eq!(0, backend.bopomofo_calls.load(Relaxed));

    let narrow_input = input(LayoutConstraints::with_defaults(45.0), 400);
    let narrow = engine.layout(narrow_input.clone());
    assert_eq!(4, backend.bopomofo_calls.swap(0, Relaxed));

    backend.added_ascent.store(5, Relaxed);
    let wide_input = input(LayoutConstraints::with_defaults(300.0), 400);
    let wide = engine.layout(wide_input.clone());
    assert_eq!(0, backend.bopomofo_calls.load(Relaxed));
    assert_ne!(narrow.lines.len(), wide.lines.len());
    assert_ne!(
        narrow.layout.annotations.bopomofo[0].line_index,
        wide.layout.annotations.bopomofo[0].line_index,
    );
    assert_eq!(
        narrow.debug.metric_decisions[0].raw_ascent + 5.0,
        wide.debug.metric_decisions[0].raw_ascent,
    );
    assert_eq!(new_engine().layout(wide_input), wide);
    assert_eq!(4, backend.bopomofo_calls.swap(0, Relaxed));

    let weighted_input = input(LayoutConstraints::with_defaults(45.0), 500);
    let weighted = engine.layout(weighted_input.clone());
    assert_eq!(4, backend.bopomofo_calls.swap(0, Relaxed));
    assert_eq!(800, weighted.layout.annotations.bopomofo[0].font_weight);
    assert_eq!(new_engine().layout(weighted_input), weighted);

    backend.bopomofo_calls.store(0, Relaxed);
    backend.added_ascent.store(0, Relaxed);
    assert_eq!(narrow, engine.layout(narrow_input));
    assert_eq!(0, backend.bopomofo_calls.load(Relaxed));
}
