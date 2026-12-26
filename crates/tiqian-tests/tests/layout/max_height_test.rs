use crate::support::DeterministicStubFontBackend;
use tiqian::api::{ParagraphLayoutEngine, ParagraphLayoutEngineBuilder};
use tiqian::core::geometry::{LayoutConstraints, text_range};
use tiqian::core::layout_queries::{occupied_bounds, positioned_clusters};
use tiqian::core::text::Text;
use tiqian::core::text_model::{
    InlineObjectSpan, LayoutInput, ParagraphStyle, RubySpan, TiqianTextContent,
};

fn engine() -> ParagraphLayoutEngine {
    ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default())).build()
}

fn input(text: &str, height: f32) -> LayoutInput {
    LayoutInput::builder(
        TiqianTextContent::new(Text::from(text)),
        LayoutConstraints::with_max_height(240.0, height),
    )
    .paragraph_style(ParagraphStyle::builder().line_height(Some(24.0)).build())
    .build()
}

#[test]
fn without_block_marker_keep_intersecting_lines_including_terminal_empty_line() {
    let mut engine = engine();
    let text = "甲\n乙乙\n";
    let full = engine.layout(input(text, f32::INFINITY));
    assert_eq!(3, full.lines.len());
    assert!(full.lines[2].cluster_range.is_empty());
    let mut result = full.clone();
    for (height, count) in [
        (1.0, 1),
        (23.0, 1),
        (24.0, 1),
        (25.0, 2),
        (36.0, 2),
        (48.0, 2),
        (49.0, 3),
        (72.0, 3),
        (0.0, 0),
        (f32::INFINITY, 3),
    ] {
        let request = input(text, height);
        engine.layout_into(request.clone(), &mut result);
        assert_eq!(full.lines[..count], result.lines, "height={height}");
        assert_eq!(count as f32 * 24.0, result.size.height);
        assert_eq!(height < 72.0, result.layout.has_hidden_lines);
        assert_eq!(result, engine.layout(request));
        assert!(result.layout.empty_line.is_none());
        if count == 0 {
            assert_eq!(0.0, result.size.width);
            assert!(occupied_bounds(&result).is_none());
            assert!(positioned_clusters(&result).is_empty());
        } else {
            assert_eq!(result.size.height, occupied_bounds(&result).unwrap().bottom);
        }
    }
    let mut zero_lines = input(text, f32::INFINITY);
    zero_lines.constraints = LayoutConstraints::with_max_lines(240.0, 0);
    let zero_lines = engine.layout(zero_lines);
    assert!(zero_lines.lines.is_empty());
    assert!(zero_lines.layout.has_hidden_lines);
    assert_eq!(24.0, zero_lines.size.height);
    let empty = engine.layout(input("", 0.0));
    assert!(empty.lines.is_empty());
    assert!(empty.layout.empty_line.is_some());
    assert!(empty.debug.max_lines_decision.is_none());
    assert!(!empty.layout.has_hidden_lines);
}

#[test]
fn incomplete_last_line_triggers_block_without_another_line() {
    let mut engine = engine();
    let mut request = input("甲\n乙", 25.0);
    let mut result = engine.layout(request.clone());
    assert_eq!(2, result.lines.len());
    assert_eq!(48.0, result.lines[1].bottom);
    assert!(result.layout.has_hidden_lines);
    request.paragraph_style = ParagraphStyle::builder()
        .line_height(Some(24.0))
        .block_ellipsis("…")
        .build();
    engine.layout_into(request.clone(), &mut result);
    assert_eq!(1, result.lines.len());
    assert_eq!(24.0, result.size.height);
    assert!(result.layout.has_hidden_lines);
    assert_eq!(text_range(1, 3), result.lines[0].ellipsis.as_ref().unwrap().hidden_range);
    request.constraints = LayoutConstraints::with_max_height(240.0, 23.0);
    engine.layout_into(request, &mut result);
    assert!(result.lines.is_empty());
    assert_eq!(0.0, result.size.height);
    assert!(result.layout.has_hidden_lines);
    assert!(occupied_bounds(&result).is_none());
}

#[test]
fn earlier_limit_wins_and_diagnostics_explain_the_cut() {
    let mut engine = engine();
    for (height, lines, count, reason) in [
        (24.0, 2, 1, Some("MaxHeightLineTruncation")),
        (25.0, 1, 1, Some("MaxLinesLineTruncation")),
        (25.0, 3, 2, Some("MaxHeightLineTruncation")),
        (48.0, 1, 1, Some("MaxLinesLineTruncation")),
        (48.0, 2, 2, Some("MaxLinesAndHeightLineTruncation")),
        (72.0, 3, 3, None),
    ] {
        let mut request = input("甲\n乙\n丙", height);
        request.constraints = LayoutConstraints::new(240.0, height, lines);
        let result = engine.layout(request);
        assert_eq!(count, result.lines.len());
        let cut = result.debug.max_lines_decision.as_ref();
        assert_eq!(reason, cut.map(|info| info.reason));
        if let Some(info) = cut {
            assert_eq!(3, info.laid_out_lines);
            assert_eq!(count as i32, info.visible_lines);
        }
    }
}

#[test]
fn ruby_and_inline_objects_use_actual_bottom_and_only_visible_geometry() {
    let mut engine = engine();
    let mut request = input("甲\n乙\n\u{fffc}", f32::INFINITY);
    request.paragraph_style.line_height = Some(18.0);
    request
        .ruby_spans
        .push(RubySpan::new(text_range(2, 3), Text::from("yǐ")));
    request
        .inline_objects
        .push(InlineObjectSpan::with_fixed_boundaries(
            text_range(4, 5),
            16.0,
            32.0,
            12.0,
        ));
    let full = engine.layout(request.clone());
    assert_eq!(3, full.lines.len());
    assert!(full.lines[1].bottom > 36.0);
    assert!(full.lines[2].bottom - full.lines[1].bottom > 18.0);
    let mut result = full.clone();
    for (height, count) in [
        (full.lines[2].bottom - 0.5, 3),
        (full.lines[1].bottom - 0.5, 2),
        (full.lines[0].bottom, 1),
        (full.lines[1].bottom, 2),
        (full.lines[2].bottom, 3),
    ] {
        request.constraints = LayoutConstraints::with_max_height(240.0, height);
        engine.layout_into(request.clone(), &mut result);
        assert_eq!(full.lines[..count], result.lines);
        assert_eq!(
            usize::from(count >= 2),
            result.layout.annotations.ruby.len()
        );
        assert_eq!(usize::from(count == 3), result.layout.inline_objects.len());
        assert_eq!(1, result.debug.inline_object_decisions.len());
        assert_eq!(full.lines[count - 1].bottom, result.size.height);
        assert_eq!(height < full.size.height, result.layout.has_hidden_lines);
    }
    request.paragraph_style.block_ellipsis = Some("…".into());
    request.constraints = LayoutConstraints::with_max_height(240.0, full.size.height - 0.5);
    engine.layout_into(request, &mut result);
    assert_eq!(2, result.lines.len());
    assert!(result.lines[1].ellipsis.is_some());
    assert_eq!(1, result.layout.annotations.ruby.len());
    assert!(result.layout.inline_objects.is_empty());
}
