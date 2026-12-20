use tiqian::api::ParagraphLayoutEngineBuilder;
use tiqian::core::geometry::{LayoutConstraints, scalar_offset, text_range};
use tiqian::core::layout_interaction_index::LayoutInteractionIndex;
use tiqian::core::layout_model::LayoutDebugInfo;
use tiqian::core::layout_queries::{
    get_cursor_rect, get_cursor_rect_with_width, get_line_for_offset, get_offset_for_position,
    get_selection_offset_for_position, get_selection_word_boundary,
    get_selection_word_boundary_for_position, positioned_clusters,
};
use tiqian::core::layout_result_replay_index::{
    cursor_rect, cursor_rect_with_width, selection_boxes, selection_offset_for_position,
    selection_word_range_for_position, to_replay_index,
};
use tiqian::core::source_interaction_boundaries::{SourceBoundaryBias, TextInteractionIndex};
use tiqian::core::text::Text;
use tiqian::core::text_model::{
    InlineObjectSpan, LayoutInput, LineLengthGrid, ParagraphStyle, TiqianTextContent,
};
use tiqian::core::units::Ic;

use super::layout_queries_test_support::{cluster, line, result};

#[test]
fn text_interaction_index_caches_boundaries_and_word_ranges_without_layout() {
    let text = Text::from("前 template 后");
    let index = TextInteractionIndex::new(&text);
    assert_eq!(text.scalar_len(), index.text_length());
    assert_eq!(scalar_offset(0), index.boundaries()[0]);
    assert_eq!(text.scalar_len(), *index.boundaries().last().unwrap());
    for offset in [0, 1, 2, 6, 10, 11, 12] {
        let offset = scalar_offset(offset);
        assert!(index.boundaries().binary_search(&offset).is_ok());
    }
    assert_eq!(text_range(0, 1), index.word_range(scalar_offset(0)));
    assert_eq!(text_range(1, 2), index.word_range(scalar_offset(1)));
    assert_eq!(text_range(2, 10), index.word_range(scalar_offset(6)));
    assert_eq!(text_range(10, 11), index.word_range(scalar_offset(10)));
    assert_eq!(text_range(11, 12), index.word_range(scalar_offset(12)));
    assert_eq!(text_range(11, 12), index.word_range(scalar_offset(99)));

    let emoji = Text::from("e\u{0301}👩‍👩");
    let emoji_index = TextInteractionIndex::new(&emoji);
    assert_eq!(
        vec![scalar_offset(0), scalar_offset(2), scalar_offset(5)],
        emoji_index.boundaries().to_vec()
    );
    assert_eq!(text_range(0, 2), emoji_index.word_range(scalar_offset(1)));
    assert_eq!(text_range(2, 5), emoji_index.word_range(scalar_offset(4)));
    assert_eq!(
        scalar_offset(0),
        emoji_index.coerce_offset(scalar_offset(1), SourceBoundaryBias::Backward)
    );
    assert_eq!(
        scalar_offset(5),
        emoji_index.coerce_offset(scalar_offset(4), SourceBoundaryBias::Forward)
    );

    let object = Text::from("abba");
    let object_index = TextInteractionIndex::with_inline_objects(&object, &[text_range(1, 3)]);
    assert_eq!(text_range(1, 3), object_index.word_range(scalar_offset(2)));
    assert_eq!(
        scalar_offset(1),
        object_index.coerce_offset(scalar_offset(2), SourceBoundaryBias::Backward)
    );
    assert_eq!(
        scalar_offset(3),
        object_index.coerce_offset(scalar_offset(2), SourceBoundaryBias::Forward)
    );
    assert_eq!(
        scalar_offset(3),
        object_index.coerce_offset(scalar_offset(2), SourceBoundaryBias::Nearest)
    );
    assert_eq!(
        vec![text_range(1, 3)],
        object_index.inline_objects().to_vec()
    );

    let empty = Text::new();
    let empty_index = TextInteractionIndex::new(&empty);
    assert_eq!(text_range(0, 0), empty_index.word_range(scalar_offset(0)));
    assert_eq!(
        scalar_offset(0),
        empty_index.coerce_offset(scalar_offset(5), SourceBoundaryBias::Nearest)
    );
}

fn layout_with_text(text: &str) -> tiqian::core::layout_model::LayoutResult {
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(
        crate::support::DeterministicStubFontBackend::default(),
    ))
    .build();
    engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from(text)),
            LayoutConstraints::with_defaults(500.0),
        )
        .paragraph_style(
            ParagraphStyle::builder()
                .first_line_indent(Some(Ic::ZERO))
                .line_length_grid(LineLengthGrid::with_enabled(false))
                .build(),
        )
        .build(),
    )
}

#[test]
fn layout_interaction_index_matches_stateless_and_replay_queries() {
    let result = layout_with_text("前 template 后\n第二行 😀e\u{0301}");
    let index = LayoutInteractionIndex::new(&result);
    let replay = to_replay_index(&result);

    assert_eq!(positioned_clusters(&result), index.positioned_clusters);
    assert_eq!(
        positioned_clusters(&result),
        replay.interaction.positioned_clusters
    );
    let text_length = result.input.content.text.scalar_len();
    assert_eq!(text_length, index.text.text_length());

    for offset in 0..=text_length.value() {
        let offset = scalar_offset(offset);
        assert_eq!(
            get_line_for_offset(&result, offset),
            index.line_for_offset(&result, offset)
        );
        assert_eq!(
            get_selection_word_boundary(&result, offset),
            index.text.word_range(offset)
        );
        for width in [1.0, 3.0] {
            let expected = get_cursor_rect_with_width(&result, offset, width);
            assert_eq!(expected, index.cursor_rect(&result, offset, width));
            assert_eq!(
                expected,
                cursor_rect_with_width(&replay, &result, offset, width)
            );
        }
        assert_eq!(
            get_cursor_rect(&result, offset),
            cursor_rect(&replay, &result, offset)
        );
    }

    let y_values = [
        -50.0,
        f32::NAN,
        result.lines.first().map_or(0.0, |line| line.top),
        result
            .lines
            .first()
            .map_or(10.0, |line| (line.top + line.bottom) * 0.5),
        result
            .lines
            .last()
            .map_or(20.0, |line| (line.top + line.bottom) * 0.5),
        result.lines.last().map_or(30.0, |line| line.bottom),
        1000.0,
    ];
    for y in y_values {
        for x in [-20.0, 0.0, 7.5, 20.0, 64.0, 180.0, 600.0] {
            assert_eq!(
                get_offset_for_position(&result, x, y),
                index.offset_for_position(&result, x, y)
            );
            assert_eq!(
                get_selection_offset_for_position(&result, x, y),
                index.selection_offset_for_position(&result, x, y)
            );
            assert_eq!(
                index.selection_offset_for_position(&result, x, y),
                selection_offset_for_position(&replay, &result, x, y)
            );
            assert_eq!(
                get_selection_word_boundary_for_position(&result, x, y),
                index.selection_word_range_for_position(&result, x, y)
            );
            assert_eq!(
                index.selection_word_range_for_position(&result, x, y),
                selection_word_range_for_position(&replay, &result, x, y)
            );
        }
    }

    for start in 0..=text_length.value() {
        for end in start..=text_length.value() {
            let range = text_range(start, end);
            assert_eq!(
                index.selection_boxes(&result, range),
                selection_boxes(&replay, &result, range)
            );
        }
    }
}

#[test]
fn layout_interaction_index_matches_inline_object_semantics() {
    let mut result = result(
        "abb",
        vec![cluster(text_range(0, 3), "abb", 30.0)],
        vec![line(
            text_range(0, 3),
            tiqian::core::int_range::IntRange::new(0, 0),
            15.0,
            0.0,
            20.0,
            30.0,
        )],
        Vec::new(),
        Vec::new(),
        LayoutDebugInfo::default(),
    );
    result.input.inline_objects = vec![InlineObjectSpan::with_fixed_boundaries(
        text_range(1, 3),
        8.0,
        4.0,
        4.0,
    )];
    let index = LayoutInteractionIndex::new(&result);
    for offset in 0..=3 {
        let offset = scalar_offset(offset);
        assert_eq!(
            get_selection_word_boundary(&result, offset),
            index.text.word_range(offset)
        );
        for bias in [
            SourceBoundaryBias::Backward,
            SourceBoundaryBias::Forward,
            SourceBoundaryBias::Nearest,
        ] {
            assert_eq!(
                tiqian::core::layout_queries::coerce_selection_offset(&result, offset, bias),
                index.text.coerce_offset(offset, bias)
            );
        }
    }
    for x in [0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0] {
        assert_eq!(
            get_selection_offset_for_position(&result, x, 10.0),
            index.selection_offset_for_position(&result, x, 10.0)
        );
        assert_eq!(
            get_selection_word_boundary_for_position(&result, x, 10.0),
            index.selection_word_range_for_position(&result, x, 10.0)
        );
    }
    assert_eq!(
        scalar_offset(1),
        index
            .text
            .coerce_offset(scalar_offset(2), SourceBoundaryBias::Backward)
    );
    assert_eq!(
        scalar_offset(3),
        index
            .text
            .coerce_offset(scalar_offset(2), SourceBoundaryBias::Forward)
    );
}
