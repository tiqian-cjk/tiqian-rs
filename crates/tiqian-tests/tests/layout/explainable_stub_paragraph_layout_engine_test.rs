use tiqian::common::HashSet;

use tiqian::api::ParagraphLayoutEngineBuilder;
use tiqian::core::geometry::{LayoutConstraints, Rect, scalar_offset, text_range};
use tiqian::core::layout_model::{Cluster, Glyph, GlyphRun, LineEndReason};
use tiqian::core::source_interaction_boundaries::source_grapheme_boundaries;
use tiqian::core::text::Text;
use tiqian::core::text_model::{
    LayoutInput, ParagraphStyle, TextSpan, TextStyle, TiqianTextContent,
};
use tiqian::core::units::Ic;
use tiqian::layout::line_breaker::LookaheadLineBreaker;
use tiqian::linebreak::hyphenation::NoHyphenator;
use tiqian::shaping::font_backend::{FontBackendRequest, FontBackendShapingResult};

use super::font_backend_test_support::stub_backend_with_transform;
use crate::support::DeterministicStubFontBackend;
use tiqian::font::font_policy::FontRole;

fn input(text: &str) -> LayoutInput {
    LayoutInput::builder(
        TiqianTextContent::new(Text::from(text)),
        LayoutConstraints::with_defaults(240.0),
    )
    .paragraph_style(
        ParagraphStyle::builder()
            .first_line_indent(Some(Ic::ZERO))
            .build(),
    )
    .build()
}

#[test]
fn script_changes_split_shaping_but_keep_words_together() {
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default())).build();
    let result = engine.layout(input("abcनमस्ते"));
    assert_eq!(result.clusters.len(), 2);
    assert_eq!(result.clusters[0].range, text_range(0, 3));
    assert_eq!(result.clusters[1].range, text_range(3, 9));
    let mut mixed = input("中abcΩ");
    let wide = engine.layout(mixed.clone());
    let word_width = wide.clusters[1].advance + wide.clusters[2].advance;
    mixed.constraints = LayoutConstraints::with_defaults(word_width + 1.0);
    let wrapped = engine.layout(mixed);
    assert_eq!(wrapped.lines.len(), 2);
    assert_eq!(wrapped.lines[1].range, text_range(1, 5));
}

#[test]
fn returns_debuggable_single_line_result() {
    let mut greedy =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let result = greedy.layout(input("提椠"));
    assert_eq!(2, result.clusters.len());
    assert_eq!(1, result.lines.len());
    assert_eq!("greedy", result.debug.line_decisions[0].kind);
}

#[test]
fn records_injected_line_breaker_strategy_in_debug_decisions() {
    let line_breaker = Box::new(LookaheadLineBreaker::default());
    let mut lookahead =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .line_breaker(line_breaker)
            .build();
    let result = lookahead.layout(input("提椠"));
    assert_eq!("lookahead", result.debug.line_decisions[0].kind);
}

#[test]
fn mandatory_line_break_clusters_are_zero_width_and_not_shaped() {
    let line_breaker = Box::new(LookaheadLineBreaker::default());
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .line_breaker(line_breaker)
            .build();
    let result = engine.layout(input("第一行\n第二行"));

    assert_eq!(2, result.lines.len());
    assert_eq!(LineEndReason::MandatoryBreak, result.lines[0].end_reason);
    assert_eq!(LineEndReason::ParagraphEnd, result.lines[1].end_reason);
    let break_cluster = result
        .clusters
        .iter()
        .find(|cluster| cluster.text == "\n")
        .unwrap();
    assert_eq!("", break_cluster.display_text);
    assert_eq!(0.0, break_cluster.advance);
    assert!(
        result
            .glyph_runs
            .iter()
            .flat_map(|run| &run.glyphs)
            .all(|glyph| glyph.cluster_range != break_cluster.range)
    );
    assert_eq!(
        vec![text_range(0, 3), text_range(4, 7)],
        result
            .glyph_runs
            .iter()
            .map(|run| run.range)
            .collect::<Vec<_>>(),
    );
    assert_eq!(
        break_cluster.range,
        result.debug.mandatory_break_decisions[0].range
    );
}

#[test]
fn consecutive_mandatory_line_breaks_create_one_empty_line_box() {
    let result =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build()
            .layout(input("第一行\n\n第二行"));

    assert_eq!(3, result.lines.len());
    assert_eq!(LineEndReason::MandatoryBreak, result.lines[0].end_reason);
    assert_eq!(LineEndReason::MandatoryBreak, result.lines[1].end_reason);
    assert_eq!(LineEndReason::ParagraphEnd, result.lines[2].end_reason);
    let empty_line_cluster = &result.clusters[result.lines[1].cluster_range.first() as usize];
    assert_eq!("\n", empty_line_cluster.text);
    assert_eq!("", empty_line_cluster.display_text);
    assert_eq!(0.0, empty_line_cluster.advance);
    let line_height = result
        .debug
        .line_spacing_decision
        .as_ref()
        .unwrap()
        .resolved_height;
    assert!((result.lines[1].bottom - result.lines[1].top - line_height).abs() < 0.001);
    assert!((result.lines[1].baseline - result.lines[0].baseline - line_height).abs() < 0.001);
    assert!((result.lines[2].baseline - result.lines[1].baseline - line_height).abs() < 0.001);
}

#[test]
fn single_mandatory_break_after_wrapped_line_does_not_create_empty_line() {
    let text = "很久以前，曾经有一个名叫小红帽的孩子，生活在大森林的边上，大森林里充满了濒临灭绝的猫头鹰和珍稀植物，如果有人愿意花时间研究它们，就会发现癌症的治疗方法。\n小红帽和一位称为母亲的养育者一起生活";
    let line_breaker = Box::new(LookaheadLineBreaker::default());
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .line_breaker(line_breaker)
            .build();
    let result = engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from(text)),
            LayoutConstraints::with_defaults(1200.0),
        )
        .text_style(TextStyle::builder().font_size(48.0).build())
        .paragraph_style(
            ParagraphStyle::builder()
                .first_line_indent(Some(Ic::ZERO))
                .build(),
        )
        .build(),
    );

    assert!(result.lines.len() >= 4, "{:?}", result.lines);
    assert!(
        result
            .lines
            .iter()
            .all(|line| Text::from(text).slice_text(line.range) != "\n")
    );
    let mandatory_end = scalar_offset(text[..text.find('\n').unwrap()].chars().count() as i32 + 1);
    assert_eq!(
        LineEndReason::MandatoryBreak,
        result
            .lines
            .iter()
            .find(|line| line.range.end() == mandatory_end)
            .unwrap()
            .end_reason
    );
    let line_height = result
        .debug
        .line_spacing_decision
        .as_ref()
        .unwrap()
        .resolved_height;
    for lines in result.lines.windows(2) {
        assert!((lines[1].baseline - lines[0].baseline - line_height).abs() < 0.001);
    }
}

#[test]
fn crlf_is_one_mandatory_break_cluster() {
    let line_breaker = Box::new(LookaheadLineBreaker::default());
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .line_breaker(line_breaker)
            .build();
    let result = engine.layout(input("甲\r\n乙"));

    assert_eq!(2, result.lines.len());
    let break_cluster = result
        .clusters
        .iter()
        .find(|cluster| cluster.text == "\r\n")
        .unwrap();
    assert_eq!(1, result.debug.mandatory_break_decisions.len());
    assert_eq!(scalar_offset(1), break_cluster.range.start());
    assert_eq!(scalar_offset(3), break_cluster.range.end());
}

#[test]
fn consecutive_and_trailing_mandatory_breaks_preserve_blank_lines() {
    let line_breaker = Box::new(LookaheadLineBreaker::default());
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .line_breaker(line_breaker)
            .build();
    let result = engine.layout(input("甲\n\n乙\n"));

    assert_eq!(4, result.lines.len());
    assert_eq!(LineEndReason::MandatoryBreak, result.lines[0].end_reason);
    assert_eq!(LineEndReason::MandatoryBreak, result.lines[1].end_reason);
    assert_eq!(LineEndReason::MandatoryBreak, result.lines[2].end_reason);
    assert_eq!(LineEndReason::ParagraphEnd, result.lines[3].end_reason);
    assert_eq!(0.0, result.lines[1].visual_width);
    assert_eq!(text_range(5, 5), result.lines[3].range);
}

#[test]
fn mandatory_break_line_is_not_justified() {
    let line_breaker = Box::new(LookaheadLineBreaker::default());
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .line_breaker(line_breaker)
            .build();
    let result = engine.layout(input("短\n中文中文中文中文中文"));

    let mandatory_line = &result.lines[0];
    assert_eq!(LineEndReason::MandatoryBreak, mandatory_line.end_reason);
    assert_eq!(mandatory_line.natural_width, mandatory_line.adjusted_width);
    assert!(
        result
            .debug
            .justification_decisions
            .iter()
            .all(|decision| decision.line_range != mandatory_line.range)
    );
}

fn bounds_backend() -> impl tiqian::shaping::font_backend::FontBackend {
    stub_backend_with_transform(
        |input: &FontBackendRequest, mut result: FontBackendShapingResult| {
            let face = result.face.clone();
            let bounds = Rect {
                left: 1.0,
                top: -10.0,
                right: 12.0,
                bottom: 2.0,
            };
            result.shaping.clusters = vec![Cluster::with_display_text(
                input.range,
                input.display_text.clone(),
                input.display_text.clone(),
                face.clone(),
                20.0,
            )];
            result.shaping.glyph_runs = vec![GlyphRun::new(
                input.range,
                face.clone(),
                vec![
                    Glyph::builder(42, input.range, 20.0)
                        .render_font_face(Some(face))
                        .bounds(Some(bounds))
                        .build(),
                ],
                20.0,
            )];
            result
        },
    )
}

#[test]
fn font_resolution_and_cluster_faces_remain_consistent() {
    let result =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build()
            .layout(input("提椠"));
    let mut checked_cluster = false;

    for cluster in result
        .clusters
        .iter()
        .filter(|cluster| cluster.synthetic_kind.is_none())
    {
        let decision = result
            .debug
            .font_decisions
            .iter()
            .find(|decision| {
                decision.range.start() <= cluster.range.start()
                    && decision.range.end() >= cluster.range.end()
            })
            .expect("every non-synthetic cluster must have a covering font decision");
        assert_eq!(decision.resolved_face.as_ref(), cluster.font_face.as_ref());
        checked_cluster = true;
    }

    assert!(checked_cluster);
}

#[test]
fn preserves_shaper_glyph_bounds_in_layout_glyph_runs() {
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(bounds_backend())).build();
    let result = engine.layout(input("A"));

    let glyph = &result.glyph_runs[0].glyphs[0];
    assert_eq!(42, glyph.id);
    assert_eq!(20.0, glyph.advance);
    assert_eq!(
        Some(Rect {
            left: 1.0,
            top: -10.0,
            right: 12.0,
            bottom: 2.0
        }),
        glyph.bounds
    );
}

#[test]
fn records_fallback_decisions_per_cluster() {
    let hyphenator = &NoHyphenator;
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(hyphenator)
            .build();
    let result = engine.layout(input("提椠……English——世界。"));

    assert!(result.debug.font_decisions.iter().any(|decision| {
        decision.source_text == "……"
            && decision.display_text == "⋯⋯"
            && decision.role == FontRole::CjkPunctuation
            && decision.candidate_key == "cjk-primary"
    }));
    assert!(result.debug.font_decisions.iter().any(|decision| {
        decision.source_text == "English"
            && decision.role == FontRole::WesternText
            && decision.candidate_key == "latin-primary"
    }));
    assert!(result.debug.shaping_decisions.iter().any(|decision| {
        decision.debug.source_text == "——"
            && decision.debug.display_text == "⸺"
            && decision.debug.advance == 32.0
            && decision.debug.source == "Stub"
    }));
    assert!(result.debug.font_decisions.iter().any(|decision| {
        decision.source_text == "English"
            && decision.role == FontRole::WesternText
            && decision.candidate_key == "latin-primary"
    }));
    assert_eq!(
        "English",
        result
            .clusters
            .iter()
            .find(|cluster| cluster.text == "English")
            .unwrap()
            .text
    );
}

#[test]
fn combining_marks_stay_in_their_base_shaping_runs() {
    let hyphenator = &NoHyphenator;
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .hyphenator(hyphenator)
            .build();
    let result = engine.layout(input("༎ຶ Ỏ̷"));

    assert!(
        result
            .debug
            .shaping_decisions
            .iter()
            .any(|decision| decision.debug.source_text == "༎ຶ")
    );
    assert!(
        result
            .debug
            .shaping_decisions
            .iter()
            .any(|decision| decision.debug.source_text == "Ỏ̷")
    );
    assert!(result.debug.shaping_decisions.iter().all(|decision| {
        decision.debug.source_text != "ຶ" && decision.debug.source_text != "̷"
    }));
}

#[test]
fn complex_emoji_graphemes_stay_atomic_across_geometry_only_boundaries() {
    let text = "👩🏽‍💻";
    let length = text.chars().count() as i32;
    let atomic_content = TiqianTextContent::builder(Text::from(text))
        .source_boundaries(HashSet::from([scalar_offset(2)]))
        .build();
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let atomic = engine.layout(
        LayoutInput::builder(atomic_content, LayoutConstraints::with_defaults(320.0))
            .paragraph_style(
                ParagraphStyle::builder()
                    .first_line_indent(Some(Ic::ZERO))
                    .build(),
            )
            .build(),
    );
    assert_eq!(
        vec![text_range(0, length)],
        atomic
            .debug
            .font_decisions
            .iter()
            .filter(|decision| decision.role == FontRole::Emoji)
            .map(|decision| decision.range)
            .collect::<Vec<_>>(),
    );
    assert_eq!(
        vec![text],
        atomic
            .debug
            .shaping_decisions
            .iter()
            .map(|decision| decision.debug.source_text.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn complex_emoji_sequences_reach_the_shaper_as_complete_emoji_ranges() {
    let text = "前👩🏽‍💻后🇨🇳与1️⃣和❤️。";
    let result =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build()
            .layout(input(text));

    assert_eq!(
        vec!["👩🏽‍💻", "🇨🇳", "1️⃣", "❤️"],
        result
            .debug
            .font_decisions
            .iter()
            .filter(|decision| decision.role == FontRole::Emoji)
            .map(|decision| decision.source_text.as_str())
            .collect::<Vec<_>>(),
    );
    assert_eq!(
        vec!["👩🏽‍💻", "🇨🇳", "1️⃣", "❤️"],
        result
            .debug
            .shaping_decisions
            .iter()
            .filter(|decision| {
                decision
                    .debug
                    .font_face
                    .as_ref()
                    .expect("shaping decision must have a font face")
                    .resource_id()
                    == "symbol-fallback"
            })
            .map(|decision| decision.debug.source_text.as_str())
            .collect::<Vec<_>>(),
    );
}

#[test]
fn complex_emoji_graphemes_honor_text_span_style_boundaries() {
    let text = "👩🏽‍💻";
    let length = text.chars().count() as i32;
    let styled_content = TiqianTextContent::builder(Text::from(text))
        .spans(vec![TextSpan {
            range: text_range(2, length),
            style: TextStyle::builder().font_weight(700).build(),
        }])
        .source_boundaries(HashSet::from([scalar_offset(2)]))
        .build();
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let styled = engine.layout(
        LayoutInput::builder(styled_content, LayoutConstraints::with_defaults(320.0))
            .paragraph_style(
                ParagraphStyle::builder()
                    .first_line_indent(Some(Ic::ZERO))
                    .build(),
            )
            .build(),
    );
    assert_eq!(
        vec![text_range(0, 2), text_range(2, 3), text_range(3, length)],
        styled
            .debug
            .shaping_decisions
            .iter()
            .map(|decision| decision.range)
            .collect::<Vec<_>>()
    );
}

#[test]
fn source_grapheme_boundaries_do_not_join_zwj_with_ordinary_text() {
    let left = Text::from("👩‍中");
    assert_eq!(
        vec![scalar_offset(0), scalar_offset(2), scalar_offset(3)],
        source_grapheme_boundaries(&left, text_range(0, left.scalar_len().value()))
    );
    let right = Text::from("中‍👩");
    assert_eq!(
        vec![scalar_offset(0), scalar_offset(2), scalar_offset(3)],
        source_grapheme_boundaries(&right, text_range(0, right.scalar_len().value()))
    );
}

#[test]
fn records_unicode_emoji_sequence_role_promotions() {
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .build();
    let result = engine.layout(input("❤️与1️⃣"));

    assert_eq!(
        vec![
            (
                text_range(0, 2),
                FontRole::Symbol,
                FontRole::Emoji,
                "EmojiStyleVariationSequence"
            ),
            (
                text_range(3, 6),
                FontRole::WesternText,
                FontRole::Emoji,
                "KeycapSequence"
            ),
        ],
        result
            .debug
            .role_overrides
            .iter()
            .map(|info| (
                info.range,
                info.original_role,
                info.overridden_role,
                info.reason.as_str(),
            ))
            .collect::<Vec<_>>(),
    );
}

#[test]
fn emoji_role_matrix_separates_supported_sequences_from_adjacent_and_unrelated_text() {
    let tag_flag = "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}";
    let tag_flag_case = format!("a{tag_flag}中");
    let cases = vec![
        (
            "a1️⃣",
            vec![("a", FontRole::WesternText), ("1️⃣", FontRole::Emoji)],
        ),
        (
            "1️⃣a",
            vec![("1️⃣", FontRole::Emoji), ("a", FontRole::WesternText)],
        ),
        (
            "a😀中",
            vec![
                ("a", FontRole::WesternText),
                ("😀", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "a❤️中",
            vec![
                ("a", FontRole::WesternText),
                ("❤️", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "a©️中",
            vec![
                ("a", FontRole::WesternText),
                ("©️", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "a⌚︎中",
            vec![
                ("a", FontRole::WesternText),
                ("⌚︎", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "a1⃣中",
            vec![
                ("a", FontRole::WesternText),
                ("1⃣", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "a👍🏽中",
            vec![
                ("a", FontRole::WesternText),
                ("👍🏽", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "a👩🏽‍💻中",
            vec![
                ("a", FontRole::WesternText),
                ("👩🏽‍💻", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "a🏳️‍⚧️中",
            vec![
                ("a", FontRole::WesternText),
                ("🏳️‍⚧️", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "a🇨🇳中",
            vec![
                ("a", FontRole::WesternText),
                ("🇨🇳", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            tag_flag_case.as_str(),
            vec![
                ("a", FontRole::WesternText),
                (tag_flag, FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        ("中\u{FE0F}", vec![("中\u{FE0F}", FontRole::CjkText)]),
        ("a\u{FE0F}", vec![("a\u{FE0F}", FontRole::WesternText)]),
        (
            "a⃣中",
            vec![("a⃣", FontRole::WesternText), ("中", FontRole::CjkText)],
        ),
        (
            "a1\u{FE0F}中",
            vec![
                ("a1\u{FE0F}", FontRole::WesternText),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "中🏽",
            vec![("中🏽", FontRole::CjkText)],
        ),
        (
            "a👩‍中",
            vec![
                ("a", FontRole::WesternText),
                ("👩‍", FontRole::Emoji),
                ("中", FontRole::CjkText),
            ],
        ),
        (
            "中‍👩a",
            vec![
                ("中‍", FontRole::CjkText),
                ("👩", FontRole::Emoji),
                ("a", FontRole::WesternText),
            ],
        ),
    ];

    for (text, expected) in cases {
        let mut engine =
            ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
                .build();
        let result = engine.layout(input(text));
        let actual = result
            .debug
            .font_decisions
            .iter()
            .map(|decision| (decision.source_text.as_str(), decision.role))
            .collect::<Vec<_>>();

        assert_eq!(expected, actual, "emoji role mismatch for {text:?}");
    }
}
