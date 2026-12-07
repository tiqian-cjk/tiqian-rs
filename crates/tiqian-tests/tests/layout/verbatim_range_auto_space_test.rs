use crate::support::DeterministicStubFontBackend;
use tiqian::api::ParagraphLayoutEngineBuilder;
use tiqian::clreq::clreq_profile::{
    AutoSpaceMode, AutoSpacePolicy, ClreqProfile, ClreqProfileResolver,
};
use tiqian::core::geometry::{LayoutConstraints, TextRange, text_range};
use tiqian::core::text::Text;
use tiqian::core::text_model::{LayoutInput, LayoutProfileId, ParagraphStyle, TiqianTextContent};
use tiqian::core::units::Ic;

struct AutoSpaceProfile(AutoSpaceMode);

impl ClreqProfileResolver for AutoSpaceProfile {
    fn resolve(&self, _: &LayoutProfileId) -> ClreqProfile {
        let mut profile = ClreqProfile::mainland_horizontal();
        profile.auto_space = AutoSpacePolicy {
            cjk_latin: self.0,
            cjk_digit: self.0,
            ..AutoSpacePolicy::default()
        };
        profile
    }
}

fn layout_input(text: &str, suppressed: Vec<TextRange>) -> LayoutInput {
    LayoutInput::builder(
        TiqianTextContent::builder(Text::from(text))
            .auto_space_suppressed_ranges(suppressed)
            .build(),
        LayoutConstraints::with_defaults(640.0),
    )
    .paragraph_style(
        ParagraphStyle::builder()
            .first_line_indent(Some(Ic::ZERO))
            .build(),
    )
    .build()
}

fn layout(
    text: &str,
    suppressed: Vec<TextRange>,
    mode: AutoSpaceMode,
) -> tiqian::core::layout_model::LayoutResult {
    ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
        .clreq_profile_resolver(Box::new(AutoSpaceProfile(mode)))
        .build()
        .layout(layout_input(text, suppressed))
}

#[test]
fn relayout_same_text_updates_auto_space_when_suppression_changes() {
    use tiqian::core::layout_model::AutoSpaceSide;

    let text = "跑print你好print跑";
    let plain = layout_input(text, Vec::new());
    let suppressed = layout_input(text, vec![text_range(1, 13)]);
    let cases = [(&plain, &[1, 6, 8, 13][..]), (&suppressed, &[1, 13][..])];

    for order in [[0, 1, 0], [1, 0, 1]] {
        let mut engine =
            ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default()))
                .clreq_profile_resolver(Box::new(AutoSpaceProfile(AutoSpaceMode::Insert)))
                .build();

        for case in order {
            let (input, expected) = cases[case];
            let result = engine.layout(input.clone());
            let mut inserted = Vec::new();
            let mut suppressed = Vec::new();
            for decision in &result.layout.white_space.auto_space {
                match decision.reason {
                    "TextAutoSpaceInsert:east-asian-spacing-W-N" => {
                        let boundary = match decision.side {
                            AutoSpaceSide::Leading => decision.cluster_range.start(),
                            AutoSpaceSide::Trailing => decision.cluster_range.end(),
                            side => panic!("预期间距位于簇的首端或尾端，实际为 {side:?}"),
                        };
                        inserted.push(boundary);
                    }
                    "VerbatimRangeAutoSpace:east-asian-spacing-W-N-suppressed" => {
                        suppressed.push(decision.cluster_range.start());
                    }
                    _ => {}
                }
            }
            inserted.sort_unstable();
            suppressed.sort_unstable();
            let expected_inserted: Vec<_> = expected
                .iter()
                .map(|&offset| text_range(offset, offset).start())
                .collect();
            let expected_suppressed = if case == 0 {
                &[][..]
            } else {
                &[text_range(6, 6).start(), text_range(8, 8).start()][..]
            };
            assert_eq!(
                inserted, expected_inserted,
                "排版顺序 {order:?}，用例 {case}"
            );
            assert_eq!(
                suppressed, expected_suppressed,
                "排版顺序 {order:?}，用例 {case}"
            );
        }
    }
}

#[test]
fn verbatim_internal_boundaries_are_suppressed_while_outer_edges_keep_autospace() {
    let text = "跑print你好print跑";
    let control = layout(text, Vec::new(), AutoSpaceMode::Insert);
    assert_eq!(
        4,
        control
            .debug
            .auto_space_decisions
            .iter()
            .filter(|decision| decision.reason == "TextAutoSpaceInsert:east-asian-spacing-W-N")
            .count()
    );

    let result = layout(text, vec![text_range(1, 13)], AutoSpaceMode::Insert);
    assert_eq!(
        2,
        result
            .debug
            .auto_space_decisions
            .iter()
            .filter(|decision| decision.reason == "TextAutoSpaceInsert:east-asian-spacing-W-N")
            .count()
    );
    assert_eq!(
        2,
        result
            .debug
            .auto_space_decisions
            .iter()
            .filter(|decision| decision.reason
                == "VerbatimRangeAutoSpace:east-asian-spacing-W-N-suppressed")
            .count()
    );
}

#[test]
fn authored_space_inside_verbatim_range_is_not_normalized() {
    let text = "跑a 你b跑";
    let control = layout(text, Vec::new(), AutoSpaceMode::Replace);
    assert_eq!(
        1,
        control
            .debug
            .auto_space_decisions
            .iter()
            .filter(
                |decision| decision.reason == "TextAutoSpaceReplace:east-asian-spacing-W-space-N"
            )
            .count()
    );

    let result = layout(text, vec![text_range(1, 5)], AutoSpaceMode::Replace);
    assert_eq!(
        0,
        result
            .debug
            .auto_space_decisions
            .iter()
            .filter(
                |decision| decision.reason == "TextAutoSpaceReplace:east-asian-spacing-W-space-N"
            )
            .count()
    );
}
