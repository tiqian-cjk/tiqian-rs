use tiqian::core::geometry::scalar_offset;
use tiqian::core::text::Text;
use tiqian::font::font_policy::{FontRole, FontRoleContext};
use tiqian::layout::quote_pair_analyzer::{
    QuotePair, QuotePairAnalyzer, QuoteType, is_digit_bound_closing_quote,
    is_non_cjk_in_word_apostrophe,
};

fn decisions(text: &str) -> Vec<tiqian::layout::quote_pair_analyzer::QuoteRoleDecision> {
    let analyzer = QuotePairAnalyzer;
    let text = Text::from(text);
    let pairs = analyzer.analyze(&text);
    analyzer.classify_quote_roles(&text, &pairs, &FontRoleContext::default())
}

#[test]
fn matches_simple_and_nested_quote_pairs() {
    let analyzer = QuotePairAnalyzer;
    assert_eq!(
        vec![QuotePair::new(
            scalar_offset(2),
            scalar_offset(5),
            QuoteType::Double
        )],
        analyzer.analyze(&Text::from("他说“你好”")),
    );
    let nested = analyzer.analyze(&Text::from("他说：“她说‘你好’。”"));
    assert_eq!(2, nested.len());
    assert!(nested.contains(&QuotePair::new(
        scalar_offset(6),
        scalar_offset(9),
        QuoteType::Single
    )));
    assert!(nested.contains(&QuotePair::new(
        scalar_offset(3),
        scalar_offset(11),
        QuoteType::Double
    )));
}

#[test]
fn in_word_apostrophe_does_not_consume_outer_single_quote_pair() {
    let analyzer = QuotePairAnalyzer;
    let text = "‘that’s’";
    assert_eq!(
        vec![QuotePair::new(
            scalar_offset(0),
            scalar_offset(7),
            QuoteType::Single
        )],
        analyzer.analyze(&Text::from(text))
    );

    for word in [
        "that’s",
        "l’été",
        "rock’n’roll",
        "version2’s",
        "α’β",
        "а’б",
        "e\u{0301}’s",
    ] {
        let word = Text::from(word);
        assert!(analyzer.analyze(&word).is_empty(), "{word}");
        let roles = analyzer.classify_quote_roles(&word, &[], &FontRoleContext::default());
        assert!(
            roles
                .iter()
                .all(|decision| decision.role == FontRole::WesternText)
        );
        assert!(
            roles
                .iter()
                .all(|decision| decision.debug.source == "NonCjkInWordApostrophe")
        );
    }
}

#[test]
fn digit_only_flanks_leave_single_quotes_pairable() {
    let analyzer = QuotePairAnalyzer;
    let text = Text::from("“1‘2’3”");
    assert!(!is_non_cjk_in_word_apostrophe(&text, scalar_offset(3)));
    assert_eq!(
        vec![
            QuotePair::new(scalar_offset(2), scalar_offset(4), QuoteType::Single),
            QuotePair::new(scalar_offset(0), scalar_offset(6), QuoteType::Double),
        ],
        analyzer.analyze(&text),
    );
}

#[test]
fn letter_flanked_decade_apostrophe_stays_in_word() {
    let analyzer = QuotePairAnalyzer;
    let text = Text::from("90’s");
    assert!(is_non_cjk_in_word_apostrophe(&text, scalar_offset(2)));
    assert!(analyzer.analyze(&text).is_empty());
    let roles = analyzer.classify_quote_roles(&text, &[], &FontRoleContext::default());
    assert_eq!(1, roles.len());
    assert_eq!(FontRole::WesternText, roles[0].role);
    assert_eq!("NonCjkInWordApostrophe", roles[0].debug.source);
}

#[test]
fn digit_bound_closing_quotes_are_detected_as_prime_candidates() {
    for (text, index) in [("1’30”", 1), ("1’30”", 4), ("6.1”", 3)] {
        let text = Text::from(text);
        assert!(is_digit_bound_closing_quote(&text, scalar_offset(index)));
    }
}

#[test]
fn cjk_outer_context_classifies_paired_quotes_as_cjk() {
    let text = "他说“hello”";
    let result = decisions(text);

    assert_eq!(
        vec![scalar_offset(2), scalar_offset(8)],
        result
            .iter()
            .map(|decision| decision.index)
            .collect::<Vec<_>>()
    );
    assert!(
        result
            .iter()
            .all(|decision| decision.role == FontRole::CjkPunctuation)
    );
    assert!(
        result
            .iter()
            .all(|decision| decision.debug.source == "PairedPunctuationOuterScriptContext")
    );
}

#[test]
fn latin_content_at_text_start_classifies_quotes_as_latin() {
    let result = decisions("“Hello” world");

    assert_eq!(
        vec![scalar_offset(0), scalar_offset(6)],
        result
            .iter()
            .map(|decision| decision.index)
            .collect::<Vec<_>>()
    );
    assert!(
        result
            .iter()
            .all(|decision| decision.role == FontRole::WesternText)
    );
}

#[test]
fn whitespace_delimited_western_quotation_overrides_cjk_outer_context() {
    let result = decisions("（如 ‘O’, ‘Q’）");

    assert_eq!(
        vec![
            scalar_offset(3),
            scalar_offset(5),
            scalar_offset(8),
            scalar_offset(10)
        ],
        result
            .iter()
            .map(|decision| decision.index)
            .collect::<Vec<_>>()
    );
    assert!(
        result
            .iter()
            .all(|decision| decision.role == FontRole::WesternText)
    );
    assert!(
        result
            .iter()
            .all(|decision| decision.debug.source == "DelimitedWesternQuotationRun")
    );
}

#[test]
fn paragraph_language_breaks_mixed_or_digit_only_quote_ties() {
    let analyzer = QuotePairAnalyzer;
    for text in ["“Json是谁？”", "“2024”"] {
        let text = Text::from(text);
        let pairs = analyzer.analyze(&text);
        let chinese = analyzer.classify_quote_roles(&text, &pairs, &FontRoleContext::default());
        assert!(
            chinese
                .iter()
                .all(|decision| decision.role == FontRole::CjkPunctuation)
        );
        assert!(
            chinese
                .iter()
                .all(|decision| decision.debug.source == "ParagraphLanguageQuoteContext")
        );
        let english = analyzer.classify_quote_roles(
            &text,
            &pairs,
            &FontRoleContext::with_locale("en".to_owned()),
        );
        assert!(
            english
                .iter()
                .all(|decision| decision.role == FontRole::WesternText)
        );
        assert!(
            english
                .iter()
                .all(|decision| decision.debug.source == "ParagraphLanguageQuoteContext")
        );
    }
}

#[test]
fn unmatched_quotes_use_directional_script_context() {
    let cases = [
        (
            "’90s",
            FontRole::WesternText,
            "UnmatchedQuoteSurroundingScriptContext",
        ),
        (
            "中文“Hello",
            FontRole::CjkPunctuation,
            "ParagraphLanguageQuoteContext",
        ),
        (
            "”",
            FontRole::CjkPunctuation,
            "ParagraphLanguageQuoteContext",
        ),
    ];
    for (text, role, source) in cases {
        let result = decisions(text);
        assert_eq!(1, result.len(), "{text}");
        assert_eq!(role, result[0].role, "{text}");
        assert_eq!(source, result[0].debug.source, "{text}");
    }
}
