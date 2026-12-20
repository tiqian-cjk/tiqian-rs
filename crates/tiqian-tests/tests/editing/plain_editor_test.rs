use tiqian::api::ParagraphLayoutEngineBuilder;
use tiqian::core::geometry::{scalar_offset, text_range};
use tiqian::core::layout_queries::empty_line_box;
use tiqian::core::text::Text;
use tiqian::core::text_model::{LineLengthGrid, ParagraphStyle, RichTextLayerKind, TextStyle};
use tiqian::core::units::Ic;
use tiqian::editing::{Affinity, PlainEditor};

use crate::support::DeterministicStubFontBackend;

fn engine() -> tiqian::api::ParagraphLayoutEngine {
    ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default())).build()
}

fn editor(text: &str) -> (PlainEditor, tiqian::api::ParagraphLayoutEngine) {
    let mut editor = PlainEditor::new(TextStyle::default());
    editor.set_paragraph_style(
        ParagraphStyle::builder()
            .first_line_indent(Some(Ic::ZERO))
            .line_length_grid(LineLengthGrid::with_enabled(false))
            .build(),
    );
    editor.set_text(text);
    (editor, engine())
}

#[test]
fn plain_editor_edits_text_and_exposes_text_views() {
    let mut editor = PlainEditor::new(TextStyle::default());
    editor.set_text("ab");
    assert_eq!("ab", editor.raw_text());
    assert!(editor.text() == "ab");
    assert_eq!("ab", editor.text().to_string());
    assert_eq!("ab", editor.text().chars().collect::<String>());

    let mut engine = engine();
    editor.select_range(&mut engine, text_range(0, 1));
    assert_eq!(Some("a"), editor.selected_text());
    editor.insert_or_replace_selection("XY");
    assert_eq!("XYb", editor.raw_text());
    assert_eq!(scalar_offset(2), editor.raw_selection().focus().offset());
    assert_eq!(None, editor.selected_text());

    editor.insert_or_replace_selection("\n");
    assert_eq!("XY\nb", editor.raw_text());
    assert_eq!(scalar_offset(3), editor.raw_selection().focus().offset());
    assert_eq!(
        Affinity::Downstream,
        editor.raw_selection().focus().affinity()
    );

    editor.select_range(&mut engine, text_range(1, 2));
    assert_eq!(Some("Y"), editor.selected_text());
    editor.delete_selection();
    assert_eq!("X\nb", editor.raw_text());
    assert_eq!(scalar_offset(1), editor.raw_selection().focus().offset());

    editor.select_range(&mut engine, text_range(0, 3));
    editor.delete_selection();
    assert_eq!("", editor.raw_text());
    assert_eq!(scalar_offset(0), editor.raw_selection().focus().offset());
}

#[test]
fn plain_editor_deletes_graphemes_and_words_without_layout() {
    let (mut editor, mut engine) = editor("e\u{0301}😀👩‍💻");
    let length = editor.raw_text().chars().count() as i32;
    editor.move_to_offset(&mut engine, scalar_offset(length));
    editor.backdelete();
    assert_eq!("e\u{0301}😀", editor.raw_text());
    editor.backdelete();
    assert_eq!("e\u{0301}", editor.raw_text());
    editor.backdelete();
    assert_eq!("", editor.raw_text());
    editor.backdelete();
    assert_eq!("", editor.raw_text());

    editor.set_text("a\r\nb");
    editor.move_to_offset(&mut engine, scalar_offset(3));
    editor.backdelete();
    assert_eq!("ab", editor.raw_text());
    assert_eq!(scalar_offset(1), editor.raw_selection().focus().offset());

    editor.set_text("👩‍💻x");
    editor.move_to_offset(&mut engine, scalar_offset(0));
    editor.delete();
    assert_eq!("x", editor.raw_text());
    assert_eq!(scalar_offset(0), editor.raw_selection().focus().offset());

    editor.set_text("foo   bar");
    editor.move_to_offset(&mut engine, scalar_offset(0));
    editor.delete_word();
    assert_eq!("   bar", editor.raw_text());
    editor.move_to_offset(&mut engine, scalar_offset(6));
    editor.backdelete_word();
    assert_eq!("   ", editor.raw_text());
    assert_eq!(scalar_offset(3), editor.raw_selection().focus().offset());
    editor.backdelete_word();
    assert_eq!("", editor.raw_text());
    assert_eq!(scalar_offset(0), editor.raw_selection().focus().offset());
}

#[test]
fn plain_editor_tracks_compose_range_and_preedit_underline() {
    let (mut editor, mut engine) = editor("ab");
    editor.set_width(Some(500.0));
    editor.move_to_offset(&mut engine, scalar_offset(2));
    let before = editor.generation();
    editor.set_compose("xy", Some((1, 1)));
    assert_ne!(before, editor.generation());
    assert_eq!("abxy", editor.raw_text());
    assert!(editor.text() == "ab");
    assert_eq!(Some(text_range(2, 4)), editor.compose_range());
    assert_eq!(Some(text_range(2, 4)), editor.raw_compose());
    assert!(editor.is_composing());
    assert_eq!(None, editor.selected_text());
    assert_eq!(scalar_offset(3), editor.raw_selection().focus().offset());

    {
        let view = editor.layout(&mut engine);
        let rich_text = &view.result().input.rich_text;
        assert_eq!(1, rich_text.len());
        assert_eq!(text_range(2, 4), rich_text[0].range);
        assert!(
            rich_text[0]
                .layers
                .iter()
                .any(|layer| { matches!(layer.kind, RichTextLayerKind::Underline { .. }) })
        );
        assert!(view.cursor_geometry(1.0).is_some());
        let focus = view.cursor_geometry(0.0).unwrap();
        let area = view.ime_cursor_area();
        assert!(area.left >= 0.0);
        assert!(area.right <= 500.0);
        assert!(area.left <= focus.left);
        assert!(area.right >= focus.right);
        assert_eq!(focus.top, area.top);
        assert_eq!(focus.bottom, area.bottom);
    }

    editor.set_compose("pq", Some((2, 2)));
    assert_eq!("abpq", editor.raw_text());
    assert!(editor.text() == "ab");
    assert_eq!(Some(text_range(2, 4)), editor.compose_range());
    assert_eq!(scalar_offset(4), editor.raw_selection().focus().offset());

    editor.set_compose("pq", Some((1, 1)));
    editor.insert_or_replace_selection("Z");
    assert_eq!("abpZq", editor.raw_text());
    assert!(editor.text() == "ab");
    assert_eq!(Some(text_range(2, 5)), editor.compose_range());
    assert_eq!(scalar_offset(4), editor.raw_selection().focus().offset());

    editor.clear_compose();
    assert_eq!("ab", editor.raw_text());
    assert!(!editor.is_composing());
    assert_eq!(None, editor.compose_range());
    assert_eq!(scalar_offset(2), editor.raw_selection().focus().offset());
    let view = editor.layout(&mut engine);
    assert!(view.result().input.rich_text.is_empty());
    assert!(view.cursor_geometry(1.0).is_some());
}

#[test]
fn plain_editor_compose_hides_cursor_and_finishes_or_clears() {
    let (mut editor, mut engine) = editor("ab");
    editor.set_width(Some(500.0));
    editor.move_to_offset(&mut engine, scalar_offset(2));
    editor.set_compose("xy", None);
    assert!(editor.is_composing());
    assert!(editor.text() == "ab");
    assert_eq!(scalar_offset(2), editor.raw_selection().focus().offset());
    {
        let view = editor.layout(&mut engine);
        assert!(view.cursor_geometry(1.0).is_none());
        let area = view.ime_cursor_area();
        assert!(area.right > area.left);
        assert!(view.selected_text_for_copy().is_none());
    }
    editor.finish_compose();
    assert!(!editor.is_composing());
    assert_eq!("abxy", editor.raw_text());
    assert!(editor.text() == "abxy");
    let view = editor.layout(&mut engine);
    assert!(view.result().input.rich_text.is_empty());
    assert!(view.cursor_geometry(1.0).is_some());
    drop(view);

    editor.move_to_offset(&mut engine, scalar_offset(2));
    editor.set_compose("cd", Some((2, 2)));
    editor.select_range(&mut engine, text_range(2, 4));
    editor.delete_selection();
    assert_eq!("abxy", editor.raw_text());
    assert!(!editor.is_composing());
    let view = editor.layout(&mut engine);
    assert!(view.result().input.rich_text.is_empty());
    assert!(view.cursor_geometry(1.0).is_some());
}

#[test]
fn plain_editor_edit_before_compose_shifts_compose_range() {
    let (mut editor, mut engine) = editor("ab");
    editor.move_to_offset(&mut engine, scalar_offset(2));
    editor.set_compose("xy", None);
    editor.select_range(&mut engine, text_range(0, 0));
    editor.insert_or_replace_selection("Q");
    assert_eq!("Qabxy", editor.raw_text());
    assert!(editor.text() == "Qab");
    assert_eq!(Some(text_range(3, 5)), editor.compose_range());
}

#[test]
fn plain_editor_layout_view_tracks_width_and_selection_geometry() {
    let (mut editor, mut engine) = editor("甲乙");
    editor.set_width(Some(20.0));
    {
        let view = editor.layout(&mut engine);
        assert_eq!(2, view.result().lines.len());
        assert!(view.selection_geometry().is_empty());
        let cursor = view.cursor_geometry(3.0).unwrap();
        assert_eq!(3.0, cursor.right - cursor.left);
    }
    editor.select_range(&mut engine, text_range(0, 2));
    {
        let view = editor.layout(&mut engine);
        assert_eq!(2, view.selection_geometry().len());
        let copy = view.selected_text_for_copy().unwrap();
        assert_eq!("甲乙", copy.as_str());
        assert_eq!("甲乙", view.text_for_copy(text_range(0, 2)).as_str());
        let mut collected = Vec::new();
        view.selection_geometry_with(|rect| collected.push(rect));
        assert_eq!(view.selection_geometry(), collected);
    }
    let before = editor.generation();
    editor.set_width(None);
    assert_ne!(before, editor.generation());
    let view = editor.layout(&mut engine);
    assert_eq!(1, view.result().lines.len());
}

#[test]
fn plain_editor_interaction_methods_ensure_layout_and_track_selection() {
    let (mut editor, mut engine) = editor("abcd");
    editor.move_to_offset(&mut engine, scalar_offset(0));
    editor.move_right(&mut engine);
    assert_eq!(scalar_offset(1), editor.raw_selection().focus().offset());
    editor.select_right(&mut engine);
    assert_eq!(text_range(1, 2), editor.raw_selection().text_range());
    editor.select_all(&mut engine);
    assert_eq!(text_range(0, 4), editor.raw_selection().text_range());
    editor.move_right(&mut engine);
    assert!(editor.raw_selection().is_collapsed());
    assert_eq!(scalar_offset(4), editor.raw_selection().focus().offset());
    editor.move_left(&mut engine);
    assert_eq!(scalar_offset(3), editor.raw_selection().focus().offset());
    editor.move_word_left(&mut engine);
    assert_eq!(scalar_offset(0), editor.raw_selection().focus().offset());
    editor.select_word_right(&mut engine);
    assert_eq!(text_range(0, 4), editor.raw_selection().text_range());
    editor.select_left(&mut engine);
    assert_eq!(scalar_offset(0), editor.raw_selection().anchor().offset());
    editor.collapse_selection();
    assert!(editor.raw_selection().is_collapsed());
}

#[test]
fn plain_editor_h_pos_only_generation_does_not_bump() {
    let (mut editor, mut engine) = editor("abcd");
    editor.refresh_layout(&mut engine);
    editor.move_to_offset(&mut engine, scalar_offset(0));
    let generation = editor.generation();
    editor.move_up(&mut engine);
    assert_eq!(generation, editor.generation());
    assert_eq!(scalar_offset(0), editor.raw_selection().focus().offset());
}

#[test]
fn plain_editor_compose_cursor_uses_preedit_byte_offsets() {
    let (mut editor, mut engine) = editor("ab");
    editor.move_to_offset(&mut engine, scalar_offset(1));
    editor.set_compose("你好", Some((3, 3)));
    assert_eq!("a你好b", editor.raw_text());
    assert!(editor.text() == "ab");
    assert_eq!(Some(text_range(1, 3)), editor.compose_range());
    assert_eq!(scalar_offset(2), editor.raw_selection().focus().offset());
}

#[test]
fn plain_editor_text_for_copy_uses_core_projection() {
    let (mut editor, mut engine) = editor("abc");
    editor.select_range(&mut engine, text_range(1, 3));
    let view = editor.layout(&mut engine);
    assert_eq!(
        tiqian::core::layout_queries::get_text_for_copy(view.result(), text_range(1, 3)).as_str(),
        view.text_for_copy(text_range(1, 3)).as_str()
    );
    assert_eq!(
        Text::from("bc").as_str(),
        view.selected_text_for_copy().unwrap().as_str()
    );
}

#[test]
fn plain_editor_deletes_graphemes_after_edit_creates_internal_cursor() {
    let (mut delete_editor, _engine) = editor("\nX");
    delete_editor.insert_or_replace_selection("\r");
    assert_eq!("\r\nX", delete_editor.raw_text());
    delete_editor.delete();
    assert_eq!("\r\n", delete_editor.raw_text());
    assert_eq!(
        scalar_offset(2),
        delete_editor.raw_selection().focus().offset()
    );

    let (mut backdelete_editor, _engine) = editor("\nX");
    backdelete_editor.insert_or_replace_selection("\r");
    backdelete_editor.backdelete();
    assert_eq!("X", backdelete_editor.raw_text());
    assert_eq!(
        scalar_offset(0),
        backdelete_editor.raw_selection().focus().offset()
    );

    let (mut combining_editor, _engine) = editor("\u{0301}X");
    combining_editor.insert_or_replace_selection("e");
    assert_eq!("e\u{0301}X", combining_editor.raw_text());
    combining_editor.backdelete();
    assert_eq!("X", combining_editor.raw_text());
    assert_eq!(
        scalar_offset(0),
        combining_editor.raw_selection().focus().offset()
    );
}

#[test]
fn plain_editor_equal_length_replacement_maps_compose_endpoints() {
    let (mut editor, mut engine) = editor("abcd");
    editor.move_to_offset(&mut engine, scalar_offset(2));
    editor.set_compose("xy", None);
    assert_eq!("abxycd", editor.raw_text());
    assert_eq!(Some(text_range(2, 4)), editor.compose_range());
    editor.select_range(&mut engine, text_range(1, 3));
    editor.insert_or_replace_selection("UV");
    assert_eq!("aUVycd", editor.raw_text());
    assert_eq!(Some(text_range(1, 4)), editor.compose_range());
    editor.clear_compose();
    assert_eq!("acd", editor.raw_text());
}

#[test]
fn plain_editor_empty_input_exposes_caret_and_ime_geometry() {
    let mut editor = PlainEditor::new(TextStyle::default());
    editor.set_paragraph_style(
        ParagraphStyle::builder()
            .line_height(Some(24.0))
            .first_line_indent(Some(Ic { count: 1.0 }))
            .line_length_grid(LineLengthGrid::with_enabled(false))
            .build(),
    );
    editor.set_width(Some(200.0));
    let mut engine = engine();
    let view = editor.layout(&mut engine);
    assert!(view.result().lines.is_empty());
    let line = empty_line_box(view.result()).expect("空输入应保留空行几何");
    assert_eq!(24.0, line.bottom - line.top);
    assert_eq!(16.0, line.indent);

    let caret = view.cursor_geometry(2.0).expect("空输入应显示光标");
    assert_eq!(16.0, caret.left);
    assert_eq!(18.0, caret.right);
    assert_eq!(0.0, caret.top);
    assert_eq!(24.0, caret.bottom);

    let area = view.ime_cursor_area();
    assert_eq!(0.0, area.top);
    assert_eq!(24.0, area.bottom);
    assert!(area.left >= 0.0);
    assert!(area.right <= 200.0);
    assert!(area.right > area.left);
}
