use tiqian::common::HashSet;
use tiqian::core::east_asian_spacing::{EastAsianSpacingEdges, EastAsianSpacingValue};
use tiqian::core::font_face::FontFaceId;
use tiqian::core::geometry::{scalar_offset, text_range};
use tiqian::core::layout_model::Cluster;
use tiqian::core::layout_model::KinsokuForbiddenPosition;
use tiqian::core::layout_model::{ContextualKinsokuRule, Uax14BoundaryRule};
use tiqian::core::text::Text;
use tiqian::core::text_model::InlineAttachment;
use tiqian::font::font_policy::FontRole;
use tiqian::layout::quote_pair_analyzer::{QuotePair, QuoteType};
use tiqian::layout::unicode_punctuation_boundary_resolver::{
    resolve_attached_inline_inter_char_boundaries, resolve_attached_inline_virtual_boundaries,
    resolve_unicode_punctuation_boundaries,
};

fn clusters(text: &str, resource_id: &str, advance: f32) -> Vec<Cluster> {
    let mut offset = 0;
    text.chars()
        .map(|character| {
            let end = offset + 1;
            let cluster = Cluster::new(
                text_range(offset, end),
                Text::from(character.to_string()),
                FontFaceId::with_resource_id(resource_id),
                advance,
            );
            offset = end;
            cluster
        })
        .collect()
}

#[test]
fn resolve_attached_inline_virtual_boundaries_with_multiple_previous() {
    let result = resolve_attached_inline_virtual_boundaries(&[
        InlineAttachment::None,
        InlineAttachment::Previous,
        InlineAttachment::Previous,
        InlineAttachment::None,
    ]);
    assert_eq!(1, result.len());
    assert_eq!(0, result[0].previous_cluster_index);
    assert_eq!((1, 2), result[0].attached_cluster_range);
    assert_eq!(Some(3), result[0].next_cluster_index);
}

#[test]
fn resolve_attached_inline_virtual_boundaries_with_no_previous() {
    let result = resolve_attached_inline_virtual_boundaries(&[
        InlineAttachment::None,
        InlineAttachment::None,
    ]);
    assert!(result.is_empty());
}

#[test]
fn resolve_attached_inline_virtual_boundaries_at_start() {
    let result = resolve_attached_inline_virtual_boundaries(&[
        InlineAttachment::Previous,
        InlineAttachment::None,
    ]);
    assert!(result.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_paired_quotes() {
    let text = Text::from("中文“你好”中文");
    let cluster_roles = vec![FontRole::CjkText; 8];
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &cluster_roles,
        &[QuotePair::new(
            scalar_offset(2),
            scalar_offset(5),
            QuoteType::Double,
        )],
    );
    assert!(result.decisions.iter().any(|decision| {
        decision.reason
            == ContextualKinsokuRule::Uax14WesternPunctuationBoundary(
                Uax14BoundaryRule::PairedOpeningQuote,
            )
    }));
    assert!(result.decisions.iter().any(|decision| {
        decision.reason
            == ContextualKinsokuRule::Uax14WesternPunctuationBoundary(
                Uax14BoundaryRule::PairedClosingQuote,
            )
    }));
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_unmatched_closing_punctuation() {
    let text = Text::from("中。");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 2],
        &[],
    );
    assert!(!result.forbidden_line_start_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_cjk_closing_at_line_start() {
    let text = Text::from("。，");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 2],
        &[QuotePair::new(
            scalar_offset(0),
            scalar_offset(1),
            QuoteType::Single,
        )],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineEnd)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_exclamation_mark() {
    let text = Text::from("中!中");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("!"),
                FontFaceId::with_resource_id("latin"),
                16.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ],
        &[FontRole::CjkText; 3],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineStart)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_initial_quote_forbid_line_end() {
    let text = Text::from("中“中");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 3],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineEnd)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_unresolved_quote() {
    let text = Text::from("中’中");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 3],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineStart)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_multiple_clusters() {
    let text = Text::from("中文，中文");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 5],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineStart)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_empty_clusters() {
    let result = resolve_unicode_punctuation_boundaries(&Text::default(), &[], &[], &[]);
    assert!(result.forbidden_line_start_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_all_cjk_text() {
    let text = Text::from("中文文文");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 4],
        &[],
    );
    assert!(result.decisions.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_western_closing_forbid_line_start() {
    let text = Text::from("中)中");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from(")"),
                FontFaceId::with_resource_id("latin"),
                16.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ],
        &[FontRole::CjkText, FontRole::CjkText, FontRole::CjkText],
        &[],
    );
    assert!(!result.forbidden_line_start_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_open_punctuation_forbid_line_end() {
    let text = Text::from("（中文");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 3],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineEnd)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_rule_for_line_start_infix() {
    let text = Text::from("1,2");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("1"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from(","),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("2"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
        ],
        &[FontRole::WesternText; 3],
        &[],
    );
    let infix = result
        .decisions
        .iter()
        .find(|decision| decision.source_text == ",")
        .unwrap();
    assert_eq!(
        ContextualKinsokuRule::Uax14WesternPunctuationBoundary(Uax14BoundaryRule::Lb15d),
        infix.reason
    );
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_sino_western_only() {
    let text = Text::from("汉xa");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("汉"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("x"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("a"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
        ],
        &[
            FontRole::CjkText,
            FontRole::WesternText,
            FontRole::WesternText,
        ],
        &[
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Wide,
                trailing: EastAsianSpacingValue::Wide,
                contains_wide: false,
            },
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Other,
                trailing: EastAsianSpacingValue::Other,
                contains_wide: false,
            },
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Narrow,
                trailing: EastAsianSpacingValue::Other,
                contains_wide: false,
            },
        ],
        &HashSet::new(),
        &[
            InlineAttachment::None,
            InlineAttachment::Previous,
            InlineAttachment::None,
        ],
    );
    assert_eq!(Some(&0), result.virtual_boundary_after_clusters.get(&1));
    assert_eq!(
        HashSet::from([1]),
        result.virtual_sino_western_boundary_after_clusters
    );
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_uses_neutral_values_for_missing_virtual_context() {
    let text = Text::from("汉xa");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("汉"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("x"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("a"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
        ],
        &[FontRole::CjkText],
        &[EastAsianSpacingEdges {
            leading: EastAsianSpacingValue::Wide,
            trailing: EastAsianSpacingValue::Wide,
            contains_wide: false,
        }],
        &HashSet::new(),
        &[
            InlineAttachment::None,
            InlineAttachment::Previous,
            InlineAttachment::None,
        ],
    );
    assert!(result.virtual_boundary_after_clusters.is_empty());
    assert!(
        result
            .virtual_sino_western_boundary_after_clusters
            .is_empty()
    );
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_with_cjk_both_cjk() {
    let text = Text::from("中文");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText, FontRole::CjkText],
        &[
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Wide,
                trailing: EastAsianSpacingValue::Narrow,
                contains_wide: false,
            },
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Narrow,
                trailing: EastAsianSpacingValue::Wide,
                contains_wide: false,
            },
        ],
        &HashSet::new(),
        &[InlineAttachment::None, InlineAttachment::None],
    );
    assert!(result.virtual_boundary_after_clusters.is_empty());
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_with_western_bracket() {
    let text = Text::from("(中");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("("),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ],
        &[FontRole::WesternText, FontRole::CjkText],
        &[EastAsianSpacingEdges {
            leading: EastAsianSpacingValue::Wide,
            trailing: EastAsianSpacingValue::Wide,
            contains_wide: false,
        }; 2],
        &HashSet::new(),
        &[InlineAttachment::None, InlineAttachment::None],
    );
    assert!(result.virtual_boundary_after_clusters.is_empty());
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_with_cjk_body_western_bracket() {
    let text = Text::from("中)");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from(")"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
        ],
        &[FontRole::CjkText, FontRole::WesternText],
        &[EastAsianSpacingEdges {
            leading: EastAsianSpacingValue::Wide,
            trailing: EastAsianSpacingValue::Wide,
            contains_wide: false,
        }; 2],
        &HashSet::new(),
        &[InlineAttachment::None, InlineAttachment::None],
    );
    assert!(result.ordinary_western_boundary_after_clusters.is_empty());
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_ignores_extra_roles() {
    let text = Text::from("ab");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &[Cluster::new(
            text_range(0, 1),
            Text::from("a"),
            FontFaceId::with_resource_id("latin"),
            8.0,
        )],
        &[FontRole::WesternText, FontRole::WesternText],
        &[EastAsianSpacingEdges {
            leading: EastAsianSpacingValue::Wide,
            trailing: EastAsianSpacingValue::Wide,
            contains_wide: false,
        }],
        &HashSet::new(),
        &[InlineAttachment::None],
    );
    assert!(result.virtual_boundary_after_clusters.is_empty());
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_treats_missing_attachments_as_none() {
    let text = Text::from("ab");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &clusters(text.as_str(), "latin", 8.0),
        &[FontRole::WesternText, FontRole::WesternText],
        &[EastAsianSpacingEdges {
            leading: EastAsianSpacingValue::Wide,
            trailing: EastAsianSpacingValue::Wide,
            contains_wide: false,
        }; 2],
        &HashSet::new(),
        &[InlineAttachment::None],
    );
    assert!(result.virtual_boundary_after_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_punctuation_and_space() {
    let text = Text::from("中 。");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from(" "),
                FontFaceId::with_resource_id("latin"),
                16.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("。"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ],
        &[FontRole::CjkText; 3],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineStart)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_follows_authored_boundary() {
    let text = Text::from("\n（中文");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("\n"),
                FontFaceId::with_resource_id("latin"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("（"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(3, 4),
                Text::from("文"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ],
        &[FontRole::CjkText; 4],
        &[],
    );
    assert!(!result.decisions.iter().any(|decision| {
        decision.source_text == "（"
            && decision.forbidden_position == KinsokuForbiddenPosition::LineStart
    }));
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_close_punctuation_class() {
    let text = Text::from("中。");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 2],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineStart)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_infix_numeric_separator() {
    let text = Text::from("1，2");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("1"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("，"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("2"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
        ],
        &[
            FontRole::WesternText,
            FontRole::CjkPunctuation,
            FontRole::WesternText,
        ],
        &[],
    );
    assert!(result.forbidden_line_start_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_decimal_mark_after_space() {
    let text = Text::from("1 ，2");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("1"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from(" "),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("，"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(3, 4),
                Text::from("2"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
        ],
        &[
            FontRole::WesternText,
            FontRole::WesternText,
            FontRole::CjkPunctuation,
            FontRole::WesternText,
        ],
        &[],
    );
    assert!(result.forbidden_line_start_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_previous_content_cluster_returns_null() {
    let text = Text::from("  !");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "test", 8.0),
        &[FontRole::WesternText; 3],
        &[],
    );
    assert!(result.forbidden_line_start_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_infix_numeric_separator_not_decimal_mark() {
    let text = Text::from("1，");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("1"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("，"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ],
        &[FontRole::WesternText, FontRole::WesternText],
        &[],
    );
    assert!(!result.forbidden_line_start_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_decimal_mark_after_non_space() {
    let text = Text::from("1,，2");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("1"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from(","),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("，"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(3, 4),
                Text::from("2"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
        ],
        &[
            FontRole::WesternText,
            FontRole::WesternText,
            FontRole::CjkPunctuation,
            FontRole::WesternText,
        ],
        &[],
    );
    assert!(!result.forbidden_line_start_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_quote_direction_final() {
    let text = Text::from("中”中");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 3],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineStart)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_quote_direction_initial() {
    let text = Text::from("中“中");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 3],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineEnd)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_quote_direction_unresolved() {
    let text = Text::from("中«中");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "cjk", 16.0),
        &[FontRole::CjkText; 3],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineEnd)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_word_apostrophe_2019() {
    let text = Text::from("it’s");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "latin", 8.0),
        &[FontRole::WesternText; 4],
        &[],
    );
    assert!(result.forbidden_line_start_clusters.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_latin_word_code_point() {
    let text = Text::from("café");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "latin", 8.0),
        &[FontRole::WesternText; 4],
        &[],
    );
    assert!(result.decisions.is_empty());
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_first_significant_code_point() {
    let text = Text::from("  “");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "latin", 8.0),
        &[FontRole::WesternText; 3],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineEnd)
    );
}

#[test]
fn resolve_unicode_punctuation_boundaries_with_last_significant_code_point() {
    let text = Text::from("a”  ");
    let result = resolve_unicode_punctuation_boundaries(
        &text,
        &clusters(text.as_str(), "latin", 8.0),
        &[FontRole::WesternText; 4],
        &[],
    );
    assert!(
        result
            .decisions
            .iter()
            .any(|decision| decision.forbidden_position == KinsokuForbiddenPosition::LineStart)
    );
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_ignores_extra_edges() {
    let text = Text::from("a");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &[Cluster::new(
            text_range(0, 1),
            Text::from("a"),
            FontFaceId::with_resource_id("latin"),
            8.0,
        )],
        &[FontRole::WesternText],
        &[EastAsianSpacingEdges {
            leading: EastAsianSpacingValue::Wide,
            trailing: EastAsianSpacingValue::Wide,
            contains_wide: false,
        }; 2],
        &HashSet::new(),
        &[InlineAttachment::None],
    );
    assert!(result.virtual_boundary_after_clusters.is_empty());
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_punctuation_western_narrow_trailing() {
    let text = Text::from("a,。");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("a"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from(","),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("。"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ],
        &[
            FontRole::WesternText,
            FontRole::CjkPunctuation,
            FontRole::CjkPunctuation,
        ],
        &[
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Wide,
                trailing: EastAsianSpacingValue::Narrow,
                contains_wide: false,
            },
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Wide,
                trailing: EastAsianSpacingValue::Wide,
                contains_wide: false,
            },
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Wide,
                trailing: EastAsianSpacingValue::Wide,
                contains_wide: false,
            },
        ],
        &HashSet::new(),
        &[
            InlineAttachment::None,
            InlineAttachment::Previous,
            InlineAttachment::None,
        ],
    );
    assert!(!result.virtual_boundary_after_clusters.is_empty());
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_punctuation_western_trailing_not_narrow() {
    let text = Text::from("a,中");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("a"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from(","),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ],
        &[
            FontRole::CjkPunctuation,
            FontRole::CjkPunctuation,
            FontRole::CjkText,
        ],
        &[EastAsianSpacingEdges {
            leading: EastAsianSpacingValue::Wide,
            trailing: EastAsianSpacingValue::Wide,
            contains_wide: false,
        }; 3],
        &HashSet::new(),
        &[
            InlineAttachment::None,
            InlineAttachment::Previous,
            InlineAttachment::None,
        ],
    );
    assert!(!result.virtual_boundary_after_clusters.is_empty());
}

#[test]
fn resolve_attached_inline_inter_char_boundaries_punctuation_western_trailing_narrow_not_cjk_punct()
{
    let text = Text::from("a,中");
    let result = resolve_attached_inline_inter_char_boundaries(
        &text,
        &[
            Cluster::new(
                text_range(0, 1),
                Text::from("a"),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from(","),
                FontFaceId::with_resource_id("latin"),
                8.0,
            ),
            Cluster::new(
                text_range(2, 3),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ],
        &[
            FontRole::WesternText,
            FontRole::CjkPunctuation,
            FontRole::CjkText,
        ],
        &[
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Wide,
                trailing: EastAsianSpacingValue::Narrow,
                contains_wide: false,
            },
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Wide,
                trailing: EastAsianSpacingValue::Wide,
                contains_wide: false,
            },
            EastAsianSpacingEdges {
                leading: EastAsianSpacingValue::Wide,
                trailing: EastAsianSpacingValue::Wide,
                contains_wide: false,
            },
        ],
        &HashSet::new(),
        &[
            InlineAttachment::None,
            InlineAttachment::Previous,
            InlineAttachment::None,
        ],
    );
    assert!(!result.virtual_boundary_after_clusters.is_empty());
}
