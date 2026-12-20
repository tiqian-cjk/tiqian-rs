use tiqian::api::ParagraphLayoutEngineBuilder;
use tiqian::core::font_face::FontFaceId;
use tiqian::core::geometry::{LayoutConstraints, Rect, Size, scalar_offset, text_range};
use tiqian::core::int_range::IntRange;
use tiqian::core::layout_interaction_index::LayoutInteractionIndex;
use tiqian::core::layout_model::{Cluster, Glyph, GlyphRun, LayoutResult, LineBox, LineEndReason};
use tiqian::core::layout_queries::{empty_line_box, get_cursor_rect_with_width};
use tiqian::core::text::Text;
use tiqian::core::text_model::{
    InlineObjectSpan, LastLineAlignment, LayoutInput, LineLengthGrid, ParagraphStyle,
    TiqianTextContent,
};
use tiqian::core::units::Ic;
use tiqian::editing::{Affinity, Cursor, Selection, SelectionGranularity};

fn layout_with_width(text: &str, width: f32) -> LayoutResult {
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(
        crate::support::DeterministicStubFontBackend::default(),
    ))
    .build();
    engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from(text)),
            LayoutConstraints::with_defaults(width),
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
fn cursor_visual_movement_steps_source_interaction_units() {
    let result = layout_with_width("e\u{0301}😀👩‍💻", 500.0);
    let index = LayoutInteractionIndex::new(&result);
    assert_eq!(
        vec![
            scalar_offset(0),
            scalar_offset(2),
            scalar_offset(3),
            scalar_offset(6)
        ],
        index.text.unit_boundaries().to_vec()
    );
    let mut cursor = Cursor::from_offset(&result, &index, scalar_offset(0), Affinity::Downstream);
    for expected in [2, 3, 6] {
        cursor = cursor.next_visual(&result, &index);
        assert_eq!(scalar_offset(expected), cursor.offset());
    }
    assert_eq!(
        scalar_offset(6),
        cursor.next_visual(&result, &index).offset()
    );
    for expected in [3, 2, 0] {
        cursor = cursor.previous_visual(&result, &index);
        assert_eq!(scalar_offset(expected), cursor.offset());
    }
    assert_eq!(
        scalar_offset(0),
        cursor.previous_visual(&result, &index).offset()
    );

    let crlf = layout_with_width("a\r\nb", 500.0);
    let crlf_index = LayoutInteractionIndex::new(&crlf);
    assert_eq!(
        vec![
            scalar_offset(0),
            scalar_offset(1),
            scalar_offset(3),
            scalar_offset(4)
        ],
        crlf_index.text.unit_boundaries().to_vec()
    );
    let mut crlf_cursor =
        Cursor::from_offset(&crlf, &crlf_index, scalar_offset(0), Affinity::Downstream);
    crlf_cursor = crlf_cursor.next_visual(&crlf, &crlf_index);
    assert_eq!(scalar_offset(1), crlf_cursor.offset());
    crlf_cursor = crlf_cursor.next_visual(&crlf, &crlf_index);
    assert_eq!(scalar_offset(3), crlf_cursor.offset());
}

#[test]
fn cursor_movement_treats_inline_object_as_one_unit() {
    let source = "a\\operatorname{lim}b";
    let object_range = text_range(1, source.chars().count() as i32 - 1);
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(
        crate::support::DeterministicStubFontBackend::default(),
    ))
    .build();
    let result = engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from(source)),
            LayoutConstraints::with_defaults(500.0),
        )
        .paragraph_style(
            ParagraphStyle::builder()
                .first_line_indent(Some(Ic::ZERO))
                .line_length_grid(LineLengthGrid::with_enabled(false))
                .build(),
        )
        .inline_objects(vec![InlineObjectSpan::with_fixed_boundaries(
            object_range,
            40.0,
            12.0,
            4.0,
        )])
        .build(),
    );
    let index = LayoutInteractionIndex::new(&result);
    assert_eq!(
        vec![
            scalar_offset(0),
            scalar_offset(1),
            object_range.end(),
            result.input.content.text.scalar_len()
        ],
        index.text.unit_boundaries().to_vec()
    );
    let cursor = Cursor::from_offset(&result, &index, scalar_offset(0), Affinity::Downstream);
    let cursor = cursor.next_visual(&result, &index);
    assert_eq!(scalar_offset(1), cursor.offset());
    let cursor = cursor.next_visual(&result, &index);
    assert_eq!(object_range.end(), cursor.offset());
    let cursor = cursor.next_visual(&result, &index);
    assert_eq!(result.input.content.text.scalar_len(), cursor.offset());
    let cursor = cursor.previous_visual(&result, &index);
    assert_eq!(object_range.end(), cursor.offset());
    let cursor = cursor.previous_visual(&result, &index);
    assert_eq!(scalar_offset(1), cursor.offset());
}

#[test]
fn cursor_movement_uses_glyph_stops_inside_multi_scalar_cluster() {
    let line = LineBox::builder(
        text_range(0, 2),
        IntRange::new(0, 0),
        15.0,
        0.0,
        20.0,
        20.0,
        20.0,
        20.0,
    )
    .build();
    let result = LayoutResult::new(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from("fi")),
            LayoutConstraints::with_defaults(100.0),
        )
        .build(),
        Size {
            width: 20.0,
            height: 20.0,
        },
        vec![Cluster::new(
            text_range(0, 2),
            Text::from("fi"),
            FontFaceId::with_resource_id("latin"),
            20.0,
        )],
        vec![GlyphRun::new(
            text_range(0, 2),
            FontFaceId::with_resource_id("latin"),
            vec![
                Glyph::builder(1, text_range(0, 2), 10.0).build(),
                Glyph::builder(2, text_range(0, 2), 10.0).x(10.0).build(),
            ],
            20.0,
        )],
        vec![line],
    );
    let index = LayoutInteractionIndex::new(&result);
    let cursor = Cursor::from_offset(&result, &index, scalar_offset(0), Affinity::Downstream);
    let cursor = cursor.next_visual(&result, &index);
    assert_eq!(scalar_offset(1), cursor.offset());
    assert_eq!(10.0, cursor.geometry(&result, &index, 2.0).left);
    assert_eq!(
        2.0,
        cursor.geometry(&result, &index, 2.0).right - cursor.geometry(&result, &index, 2.0).left
    );
    let cursor = cursor.next_visual(&result, &index);
    assert_eq!(scalar_offset(2), cursor.offset());
    assert_eq!(20.0, cursor.geometry(&result, &index, 1.0).left);
}

#[test]
fn cursor_affinity_disambiguates_soft_wrap_boundaries() {
    let result = layout_with_width("甲乙", 20.0);
    let index = LayoutInteractionIndex::new(&result);
    assert_eq!(2, result.lines.len());
    assert_eq!(LineEndReason::AutoWrap, result.lines[0].end_reason);
    let upstream = Cursor::from_offset(&result, &index, scalar_offset(1), Affinity::Upstream);
    let downstream = Cursor::from_offset(&result, &index, scalar_offset(1), Affinity::Downstream);
    assert_eq!(
        result.lines[0].top,
        upstream.geometry(&result, &index, 1.0).top
    );
    assert_eq!(
        result.lines[1].top,
        downstream.geometry(&result, &index, 1.0).top
    );
    assert_eq!(downstream, upstream.next_visual(&result, &index));
    assert_eq!(upstream, downstream.previous_visual(&result, &index));
    assert_eq!(
        scalar_offset(2),
        downstream.next_visual(&result, &index).offset()
    );
    assert_eq!(
        scalar_offset(0),
        upstream.previous_visual(&result, &index).offset()
    );

    let point_line0 = Cursor::from_point(
        &result,
        &index,
        500.0,
        (result.lines[0].top + result.lines[0].bottom) * 0.5,
    );
    assert_eq!(scalar_offset(1), point_line0.offset());
    assert_eq!(Affinity::Upstream, point_line0.affinity());
    assert_eq!(
        result.lines[0].top,
        point_line0.geometry(&result, &index, 1.0).top
    );
    let point_line1 = Cursor::from_point(
        &result,
        &index,
        0.0,
        (result.lines[1].top + result.lines[1].bottom) * 0.5,
    );
    assert_eq!(scalar_offset(1), point_line1.offset());
    assert_eq!(Affinity::Downstream, point_line1.affinity());
    assert_eq!(
        result.lines[1].top,
        point_line1.geometry(&result, &index, 1.0).top
    );
}

#[test]
fn explicit_newline_keeps_before_and_after_positions_distinct() {
    let result = layout_with_width("a\nb", 500.0);
    let index = LayoutInteractionIndex::new(&result);
    assert_eq!(2, result.lines.len());
    assert_eq!(LineEndReason::MandatoryBreak, result.lines[0].end_reason);
    let before = Cursor::from_offset(&result, &index, scalar_offset(1), Affinity::Downstream);
    let after = Cursor::from_offset(&result, &index, scalar_offset(2), Affinity::Downstream);
    assert_eq!(
        result.lines[0].top,
        before.geometry(&result, &index, 1.0).top
    );
    assert_eq!(
        result.lines[1].top,
        after.geometry(&result, &index, 1.0).top
    );
    assert_eq!(
        result.lines[1].top,
        Cursor::from_offset(&result, &index, scalar_offset(2), Affinity::Upstream)
            .geometry(&result, &index, 1.0)
            .top
    );
    assert_eq!(
        scalar_offset(1),
        Cursor::from_offset(&result, &index, scalar_offset(0), Affinity::Downstream)
            .line_end(&result, &index)
            .offset()
    );
    assert_eq!(
        scalar_offset(2),
        Cursor::from_offset(&result, &index, scalar_offset(3), Affinity::Upstream)
            .line_start(&result, &index)
            .offset()
    );
    assert_eq!(
        scalar_offset(1),
        Cursor::from_point(
            &result,
            &index,
            500.0,
            (result.lines[0].top + result.lines[0].bottom) * 0.5,
        )
        .offset()
    );
    assert_eq!(
        scalar_offset(2),
        Cursor::from_point(
            &result,
            &index,
            0.0,
            (result.lines[1].top + result.lines[1].bottom) * 0.5,
        )
        .offset()
    );
    assert_eq!(
        scalar_offset(2),
        before.next_visual(&result, &index).offset()
    );
    assert_eq!(
        scalar_offset(1),
        after.previous_visual(&result, &index).offset()
    );
}

#[test]
fn cursor_word_movement_skips_whitespace_and_uses_punctuation_fallback() {
    let result = layout_with_width("前 template 后", 500.0);
    let index = LayoutInteractionIndex::new(&result);
    let cursor = Cursor::from_offset(&result, &index, scalar_offset(0), Affinity::Downstream);
    let cursor = cursor.next_visual_word(&result, &index);
    assert_eq!(scalar_offset(1), cursor.offset());
    let cursor = cursor.next_visual_word(&result, &index);
    assert_eq!(scalar_offset(10), cursor.offset());
    let cursor = cursor.next_visual_word(&result, &index);
    assert_eq!(scalar_offset(12), cursor.offset());
    let cursor = cursor.previous_visual_word(&result, &index);
    assert_eq!(scalar_offset(11), cursor.offset());
    let cursor = cursor.previous_visual_word(&result, &index);
    assert_eq!(scalar_offset(2), cursor.offset());
    let cursor = cursor.previous_visual_word(&result, &index);
    assert_eq!(scalar_offset(0), cursor.offset());

    let punctuation = layout_with_width("a,b", 500.0);
    let punctuation_index = LayoutInteractionIndex::new(&punctuation);
    let cursor = Cursor::from_offset(
        &punctuation,
        &punctuation_index,
        scalar_offset(0),
        Affinity::Downstream,
    );
    let cursor = cursor.next_visual_word(&punctuation, &punctuation_index);
    assert_eq!(scalar_offset(1), cursor.offset());
    let cursor = cursor.next_visual_word(&punctuation, &punctuation_index);
    assert_eq!(scalar_offset(2), cursor.offset());
    let cursor = cursor.next_visual_word(&punctuation, &punctuation_index);
    assert_eq!(scalar_offset(3), cursor.offset());

    let han = layout_with_width("甲乙", 500.0);
    let han_index = LayoutInteractionIndex::new(&han);
    let cursor = Cursor::from_offset(&han, &han_index, scalar_offset(0), Affinity::Downstream);
    let cursor = cursor.next_visual_word(&han, &han_index);
    assert_eq!(scalar_offset(1), cursor.offset());
    let cursor = cursor.next_visual_word(&han, &han_index);
    assert_eq!(scalar_offset(2), cursor.offset());
}

#[test]
fn cursor_line_movement_preserves_h_pos_and_clamps_at_document_edges() {
    let result = layout_with_width("abcd\nxy", 500.0);
    let index = LayoutInteractionIndex::new(&result);
    assert_eq!(2, result.lines.len());
    let selection = Selection::from_offset(&result, &index, scalar_offset(4));
    let moved_down = selection.next_line(&result, &index, false);
    assert_eq!(scalar_offset(7), moved_down.focus().offset());
    let moved_up = moved_down.previous_line(&result, &index, false);
    assert_eq!(scalar_offset(4), moved_up.focus().offset());

    let first_line = Selection::from_offset(&result, &index, scalar_offset(2));
    assert_eq!(
        scalar_offset(0),
        first_line
            .previous_line(&result, &index, false)
            .focus()
            .offset()
    );
    let last_line = Selection::from_offset(&result, &index, scalar_offset(6));
    assert_eq!(
        scalar_offset(7),
        last_line.next_line(&result, &index, false).focus().offset()
    );
}

#[test]
fn cursor_hard_line_and_line_edges_handle_wrap_and_explicit_breaks() {
    let result = layout_with_width("甲乙\n丙丁", 20.0);
    let index = LayoutInteractionIndex::new(&result);
    assert_eq!(4, result.lines.len());
    assert_eq!(LineEndReason::AutoWrap, result.lines[0].end_reason);
    assert_eq!(LineEndReason::MandatoryBreak, result.lines[1].end_reason);
    assert_eq!(LineEndReason::AutoWrap, result.lines[2].end_reason);
    let inside = Cursor::from_offset(&result, &index, scalar_offset(4), Affinity::Downstream);
    assert_eq!(
        scalar_offset(3),
        inside.hard_line_start(&result, &index).offset()
    );
    let start = Cursor::from_offset(&result, &index, scalar_offset(0), Affinity::Downstream);
    assert_eq!(
        scalar_offset(2),
        start.hard_line_end(&result, &index).offset()
    );
    assert_eq!(scalar_offset(1), start.line_end(&result, &index).offset());
    let line_two = Cursor::from_offset(&result, &index, scalar_offset(3), Affinity::Downstream);
    assert_eq!(
        scalar_offset(2),
        line_two.previous_visual(&result, &index).offset()
    );
}

#[test]
fn selection_word_point_and_drag_extension_keep_granularity() {
    let result = layout_with_width("前 template 后", 500.0);
    let index = LayoutInteractionIndex::new(&result);
    let line = &result.lines[0];
    let y = (line.top + line.bottom) * 0.5;
    let template = index
        .positioned_clusters
        .iter()
        .find(|cluster| {
            cluster.range.start() <= scalar_offset(6) && cluster.range.end() > scalar_offset(6)
        })
        .unwrap();
    let template_x = (template.left + template.right) * 0.5;
    let selection = Selection::word_from_point(&result, &index, template_x, y);
    assert_eq!(text_range(2, 10), selection.text_range());
    assert_eq!(SelectionGranularity::Word, selection.granularity());

    let han = index
        .positioned_clusters
        .iter()
        .find(|cluster| {
            cluster.range.start() <= scalar_offset(11) && cluster.range.end() > scalar_offset(11)
        })
        .unwrap();
    let han_x = (han.left + han.right) * 0.5;
    let extended = selection.extend_to_point(&result, &index, han_x, y);
    assert_eq!(text_range(2, 12), extended.text_range());
    assert_eq!(SelectionGranularity::Word, extended.granularity());
    let backwards = selection.extend_to_point(&result, &index, 0.0, y);
    assert_eq!(text_range(0, 10), backwards.text_range());
    assert_eq!(scalar_offset(10), backwards.anchor().offset());
    assert_eq!(scalar_offset(0), backwards.focus().offset());

    let shift_right = selection.shift_click_extension(&result, &index, han_x, y);
    assert_eq!(scalar_offset(2), shift_right.anchor().offset());
    assert_eq!(scalar_offset(12), shift_right.focus().offset());
    let shift_left = selection.shift_click_extension(&result, &index, 0.0, y);
    assert_eq!(scalar_offset(10), shift_left.anchor().offset());
    assert_eq!(scalar_offset(0), shift_left.focus().offset());
}

#[test]
fn selection_line_point_distinguishes_physical_and_hard_lines() {
    let wrapped = layout_with_width("甲乙", 20.0);
    let wrapped_index = LayoutInteractionIndex::new(&wrapped);
    let line0 = &wrapped.lines[0];
    let y = (line0.top + line0.bottom) * 0.5;
    let physical = Selection::line_from_point(&wrapped, &wrapped_index, 0.0, y);
    assert_eq!(text_range(0, 1), physical.text_range());
    assert_eq!(SelectionGranularity::Line, physical.granularity());
    let hard = Selection::hard_line_from_point(&wrapped, &wrapped_index, 0.0, y);
    assert_eq!(text_range(0, 2), hard.text_range());

    let explicit = layout_with_width("a\nb", 500.0);
    let explicit_index = LayoutInteractionIndex::new(&explicit);
    let line0 = &explicit.lines[0];
    let y = (line0.top + line0.bottom) * 0.5;
    let hard = Selection::hard_line_from_point(&explicit, &explicit_index, 0.0, y);
    assert_eq!(text_range(0, 1), hard.text_range());
}

#[test]
fn selection_collapse_edge_and_geometry_behave_like_core_queries() {
    let result = layout_with_width("abcd", 500.0);
    let index = LayoutInteractionIndex::new(&result);
    let start = Cursor::from_offset(&result, &index, scalar_offset(0), Affinity::Downstream);
    let focus = Cursor::from_offset(&result, &index, scalar_offset(2), Affinity::Upstream);
    let selection = Selection::new(start, focus);
    let right_collapsed = selection.next_visual(&result, &index, false);
    assert!(right_collapsed.is_collapsed());
    assert_eq!(scalar_offset(2), right_collapsed.focus().offset());
    let left_collapsed = selection.previous_visual(&result, &index, false);
    assert!(left_collapsed.is_collapsed());
    assert_eq!(scalar_offset(0), left_collapsed.focus().offset());
    assert_eq!(selection.collapse().focus().offset(), scalar_offset(2));

    let newline_result = layout_with_width("a\nb", 500.0);
    let newline_index = LayoutInteractionIndex::new(&newline_result);
    let before = Cursor::from_offset(
        &newline_result,
        &newline_index,
        scalar_offset(1),
        Affinity::Downstream,
    );
    let after = Cursor::from_offset(
        &newline_result,
        &newline_index,
        scalar_offset(2),
        Affinity::Upstream,
    );
    let selection = Selection::new(before, after);
    let expected = newline_index.selection_boxes(&newline_result, text_range(1, 2));
    assert_eq!(
        expected,
        selection.geometry(&newline_result, &newline_index)
    );
    let mut collected = Vec::new();
    selection.geometry_with(&newline_result, &newline_index, |rect| collected.push(rect));
    assert_eq!(expected, collected);
    assert_eq!(
        vec![Rect {
            left: expected[0].left,
            top: expected[0].top,
            right: expected[0].right,
            bottom: expected[0].bottom,
        }],
        expected
    );
}

#[test]
fn selection_keyboard_extension_keeps_anchor_and_resets_granularity() {
    let result = layout_with_width("abcd", 500.0);
    let index = LayoutInteractionIndex::new(&result);
    let selection = Selection::from_offset(&result, &index, scalar_offset(0));
    let extended = selection.next_visual(&result, &index, true);
    assert_eq!(scalar_offset(0), extended.anchor().offset());
    assert_eq!(scalar_offset(1), extended.focus().offset());
    let word_extended = extended.next_visual_word(&result, &index, true);
    assert_eq!(scalar_offset(0), word_extended.anchor().offset());
    assert_eq!(scalar_offset(4), word_extended.focus().offset());
    assert_eq!(text_range(0, 4), word_extended.text_range());
    assert_eq!(
        scalar_offset(4),
        word_extended
            .next_visual(&result, &index, false)
            .focus()
            .offset()
    );
    assert_eq!(
        scalar_offset(4),
        Selection::from_offset(&result, &index, scalar_offset(4))
            .previous_visual(&result, &index, true)
            .text_range()
            .end()
    );
}

#[test]
fn explicit_newline_at_document_end_round_trips_visual_movement() {
    let result = layout_with_width("a\n", 500.0);
    let index = LayoutInteractionIndex::new(&result);
    assert_eq!(2, result.lines.len());
    let before = Cursor::from_offset(&result, &index, scalar_offset(1), Affinity::Downstream);
    let after = before.next_visual(&result, &index);
    assert_eq!(scalar_offset(2), after.offset());
    let back = after.previous_visual(&result, &index);
    assert_eq!(scalar_offset(1), back.offset());
    assert_eq!(result.lines[0].top, back.geometry(&result, &index, 1.0).top);
}

#[test]
fn selection_refresh_clamps_offsets_boundaries_granularity_and_h_pos() {
    let result = layout_with_width("e\u{0301}😀abcd", 500.0);
    let index = LayoutInteractionIndex::new(&result);
    let selection = Selection::new(
        Cursor::from_offset(&result, &index, scalar_offset(0), Affinity::Downstream),
        Cursor::from_offset(&result, &index, scalar_offset(6), Affinity::Upstream),
    );
    let refreshed = selection.refresh(&result, &index);
    assert_eq!(selection.anchor(), refreshed.anchor());
    assert_eq!(selection.focus(), refreshed.focus());

    let inside_grapheme =
        Cursor::from_offset(&result, &index, scalar_offset(1), Affinity::Downstream);
    assert_eq!(scalar_offset(2), inside_grapheme.offset());

    let word = Selection::word_from_point(&result, &index, 5.0, 10.0);
    let refreshed_word = word.refresh(&result, &index);
    assert_eq!(SelectionGranularity::Word, refreshed_word.granularity());
    assert_eq!(word.text_range(), refreshed_word.text_range());

    let moved = word.next_line(&result, &index, false);
    let refreshed_moved = moved.refresh(&result, &index);
    assert_eq!(moved.focus(), refreshed_moved.focus());
    assert_eq!(SelectionGranularity::Cluster, refreshed_moved.granularity());
}

#[test]
fn empty_paragraph_geometry_tracks_line_height_indent_and_alignment() {
    let mut engine = ParagraphLayoutEngineBuilder::new(Box::new(
        crate::support::DeterministicStubFontBackend::default(),
    ))
    .build();
    let result = engine.layout(
        LayoutInput::builder(
            TiqianTextContent::new(Text::from("")),
            LayoutConstraints::with_defaults(200.0),
        )
        .paragraph_style(
            ParagraphStyle::builder()
                .line_height(Some(30.0))
                .first_line_indent(Some(Ic { count: 1.0 }))
                .block_indent(Ic { count: 0.5 })
                .line_length_grid(LineLengthGrid::with_enabled(false))
                .last_line_alignment(LastLineAlignment::Center)
                .build(),
        )
        .build(),
    );
    assert!(result.lines.is_empty());
    let line = empty_line_box(&result).expect("空文本结果应保留空行几何");
    assert_eq!(0.0, line.top);
    assert_eq!(30.0, line.bottom);
    assert_eq!(22.5, line.baseline);
    // 首行缩进 1em + 段前缩进 0.5em = 24；居中偏移 (200 - 24) / 2 = 88。
    assert_eq!(112.0, line.indent);

    let index = LayoutInteractionIndex::new(&result);
    let cursor = Cursor::from_offset(&result, &index, scalar_offset(0), Affinity::Downstream);
    let expected = Rect {
        left: 112.0,
        top: 0.0,
        right: 115.0,
        bottom: 30.0,
    };
    assert_eq!(
        expected,
        get_cursor_rect_with_width(&result, scalar_offset(0), 3.0)
    );
    assert_eq!(expected, index.cursor_rect(&result, scalar_offset(0), 3.0));
    assert_eq!(expected, cursor.geometry(&result, &index, 3.0));
}
