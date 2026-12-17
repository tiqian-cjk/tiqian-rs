use tiqian::common::HashSet;

use tiqian::api::ParagraphLayoutEngineBuilder;
use tiqian::clreq::clreq_profile::{ClreqProfile, ClreqProfileResolver, KinsokuLevel, KinsokuMode};
use tiqian::core::font_face::FontFaceId;
use tiqian::core::geometry::{LayoutConstraints, text_range};
use tiqian::core::layout_model::Cluster;
use tiqian::core::text::Text;
use tiqian::core::text_model::{LayoutInput, ParagraphStyle, TiqianTextContent};
use tiqian::core::units::Ic;
use tiqian::font::font_policy::FontRole;
use tiqian::layout::line_breaker::{GreedyLineBreaker, LookaheadLineBreaker};
use tiqian::layout::unicode_punctuation_boundary_resolver::resolve_western_bracket_cjk_inter_char_boundaries;
use tiqian::linebreak::hyphenation::NoHyphenator;

use crate::support::DeterministicStubFontBackend;
use tiqian::core::layout_model::ContextualKinsokuRule;
use tiqian::core::layout_model::KinsokuForbiddenPosition;
use tiqian::core::layout_model::Uax14BoundaryRule;

struct KinsokuNoneProfile;

impl ClreqProfileResolver for KinsokuNoneProfile {
    fn resolve(&self, _: &tiqian::core::text_model::LayoutProfileId) -> ClreqProfile {
        let mut profile = ClreqProfile::mainland_horizontal();
        profile.kinsoku_mode = KinsokuMode::fixed(KinsokuLevel::None);
        profile
    }
}

fn layout_with_greedy(text: &str, max_width: f32) -> tiqian::core::layout_model::LayoutResult {
    let line_breaker = Box::new(GreedyLineBreaker::default());
    let hyphenator = &NoHyphenator;
    let clreq_profile_resolver = Box::new(KinsokuNoneProfile);
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .line_breaker(line_breaker)
            .hyphenator(hyphenator)
            .clreq_profile_resolver(clreq_profile_resolver)
            .build();
    engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from(text)),
            LayoutConstraints::with_defaults(max_width),
        )
        .paragraph_style(
            ParagraphStyle::builder()
                .first_line_indent(Some(Ic::ZERO))
                .build(),
        )
        .build(),
    )
}

fn layout_with_lookahead(text: &str, max_width: f32) -> tiqian::core::layout_model::LayoutResult {
    let line_breaker = Box::new(LookaheadLineBreaker::default());
    let hyphenator = &NoHyphenator;
    let clreq_profile_resolver = Box::new(KinsokuNoneProfile);
    let mut engine =
        ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
            .line_breaker(line_breaker)
            .hyphenator(hyphenator)
            .clreq_profile_resolver(clreq_profile_resolver)
            .build();
    engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from(text)),
            LayoutConstraints::with_defaults(max_width),
        )
        .paragraph_style(
            ParagraphStyle::builder()
                .first_line_indent(Some(Ic::ZERO))
                .build(),
        )
        .build(),
    )
}

fn line_texts<'a>(
    result: &tiqian::core::layout_model::LayoutResult,
    text: &'a str,
) -> Vec<&'a str> {
    let indexed = Text::from(text);
    result
        .lines
        .iter()
        .map(|line| {
            let start = indexed.utf8_byte_index_at(line.range.start()).unwrap();
            let end = indexed.utf8_byte_index_at(line.range.end()).unwrap();
            &text[start..end]
        })
        .collect()
}

#[test]
fn western_brackets_touching_cjk_expose_all_inter_char_boundaries() {
    let text = Text::from("育(中文)后");
    let clusters = text
        .chars()
        .enumerate()
        .map(|(index, character)| {
            Cluster::new(
                text_range(index as i32, index as i32 + 1),
                Text::from(character.to_string()),
                if matches!(character, '(' | ')') {
                    FontFaceId::with_resource_id("latin")
                } else {
                    FontFaceId::with_resource_id("cjk")
                },
                16.0,
            )
        })
        .collect::<Vec<_>>();
    let roles = text
        .chars()
        .map(|character| {
            if matches!(character, '(' | ')') {
                FontRole::WesternText
            } else {
                FontRole::CjkText
            }
        })
        .collect::<Vec<_>>();

    assert_eq!(
        HashSet::from([0, 1, 3, 4]),
        resolve_western_bracket_cjk_inter_char_boundaries(&text, &clusters, &roles)
    );
}

#[test]
fn western_closing_punctuation_is_forbidden_at_automatic_line_start() {
    for (name, result) in [
        ("greedy", layout_with_greedy("中文)文", 32.0)),
        ("lookahead", layout_with_lookahead("中文)文", 32.0)),
    ] {
        assert!(
            line_texts(&result, "中文)文")
                .iter()
                .all(|line| !line.starts_with(')')),
            "{name}"
        );
        let decision = result
            .debug
            .contextual_kinsoku_decisions
            .iter()
            .find(|decision| decision.source_text == ")")
            .unwrap();
        assert_eq!(
            KinsokuForbiddenPosition::LineStart,
            decision.forbidden_position
        );
        assert_eq!(
            ContextualKinsokuRule::Uax14WesternPunctuationBoundary(Uax14BoundaryRule::Lb13),
            decision.reason
        );
    }
}

#[test]
fn western_opening_bracket_is_forbidden_at_automatic_line_end() {
    for (name, result) in [
        ("greedy", layout_with_greedy("ABCD(E", 40.0)),
        ("lookahead", layout_with_lookahead("ABCD(E", 40.0)),
    ] {
        assert!(
            line_texts(&result, "ABCD(E")
                .iter()
                .all(|line| !line.ends_with('(')),
            "{name}"
        );
        let decision = result
            .debug
            .contextual_kinsoku_decisions
            .iter()
            .find(|decision| decision.source_text == "(")
            .unwrap();
        assert_eq!(
            KinsokuForbiddenPosition::LineEnd,
            decision.forbidden_position
        );
        assert_eq!(
            ContextualKinsokuRule::Uax14WesternPunctuationBoundary(Uax14BoundaryRule::Lb14),
            decision.reason
        );
    }
}

#[test]
fn attached_ascii_point_mark_remains_latin_and_cannot_start_wrapped_line() {
    for (name, result) in [
        ("greedy", layout_with_greedy("中文中文,中文", 64.0)),
        ("lookahead", layout_with_lookahead("中文中文,中文", 64.0)),
    ] {
        assert!(
            line_texts(&result, "中文中文,中文")
                .iter()
                .all(|line| !line.starts_with(',')),
            "{name}"
        );
        let comma = result
            .clusters
            .iter()
            .find(|cluster| cluster.text == ",")
            .unwrap();
        assert_eq!(
            "latin-primary",
            comma
                .font_face
                .as_ref()
                .expect("comma must have a final font face")
                .resource_id()
        );
        assert!(
            result
                .debug
                .punctuation_decisions
                .iter()
                .all(|decision| decision.range != comma.range)
        );
        let decision = result
            .debug
            .contextual_kinsoku_decisions
            .iter()
            .find(|decision| decision.range == comma.range)
            .unwrap();
        assert_eq!(
            KinsokuForbiddenPosition::LineStart,
            decision.forbidden_position
        );
        assert_eq!(
            ContextualKinsokuRule::Uax14WesternPunctuationBoundary(Uax14BoundaryRule::Lb15d),
            decision.reason
        );
    }
}

#[test]
fn paired_latin_curly_quotes_keep_content_across_both_line_edges() {
    for (name, result) in [
        ("greedy", layout_with_greedy("“ABCD”E", 40.0)),
        ("lookahead", layout_with_lookahead("“ABCD”E", 40.0)),
    ] {
        assert!(
            line_texts(&result, "“ABCD”E")
                .iter()
                .all(|line| !line.starts_with('”')),
            "{name}"
        );
        let decision = result
            .debug
            .contextual_kinsoku_decisions
            .iter()
            .find(|decision| decision.source_text == "”")
            .unwrap();
        assert_eq!(
            ContextualKinsokuRule::Uax14WesternPunctuationBoundary(
                Uax14BoundaryRule::PairedClosingQuote
            ),
            decision.reason
        );
    }
}
