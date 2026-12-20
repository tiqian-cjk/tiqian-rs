use tiqian::api::ParagraphLayoutEngineBuilder;
use tiqian::core::geometry::LayoutConstraints;
use tiqian::core::layout_model::LayoutResult;
use tiqian::core::text::Text;
use tiqian::core::text_model::{
    LayoutInput, TabSize, TextWrapMode, TiqianTextContent, WhiteSpaceMode,
};

use crate::support::DeterministicStubFontBackend;

fn make_engine() -> tiqian::layout::paragraph_layout_engine::ParagraphLayoutEngine {
    ParagraphLayoutEngineBuilder::new(Box::new(DeterministicStubFontBackend::default())).build()
}

fn input(text: &str, constraints: LayoutConstraints) -> LayoutInput {
    LayoutInput::builder(TiqianTextContent::new(Text::from(text)), constraints).build()
}

fn layouts_match(actual: &LayoutResult, expected: &LayoutResult) {
    assert_eq!(actual.input, expected.input);
    assert_eq!(actual.size, expected.size);
    assert_eq!(actual.clusters, expected.clusters);
    assert_eq!(actual.glyph_runs, expected.glyph_runs);
    assert_eq!(actual.lines, expected.lines);
    assert_eq!(actual.layout, expected.layout);
    assert_eq!(actual.debug, expected.debug);
}

#[test]
fn layout_into_matches_fresh_layout_after_reusing_result() {
    let samples = [
        input(
            "这是第一段很长的中文文本，用来验证复用结果容器时旧行、旧簇和旧字形不会残留。",
            LayoutConstraints::with_defaults(96.0),
        ),
        input(
            "短文本！\n显式换行后继续。",
            LayoutConstraints::with_defaults(240.0),
        ),
        input("", LayoutConstraints::with_defaults(120.0)),
        input(
            "中\t文 English mixed 12345",
            LayoutConstraints::with_max_lines(72.0, 2),
        ),
        input(
            "《中文排版需求》（第二版）使用Rust开发GUI应用。",
            LayoutConstraints::with_defaults(64.0),
        ),
    ];

    let mut reused_engine = make_engine();
    let mut fresh_engine = make_engine();
    let mut reused_result = reused_engine.layout(samples[0].clone());
    for sample in &samples {
        let expected = fresh_engine.layout(sample.clone());
        reused_engine.layout_into(sample.clone(), &mut reused_result);
        layouts_match(&reused_result, &expected);
    }

    // 连续两次复用相同输入，再切回空文本，验证清空可重复且方向对称。
    let mut last = fresh_engine.layout(samples[4].clone());
    reused_engine.layout_into(samples[4].clone(), &mut last);
    let expected = fresh_engine.layout(samples[4].clone());
    layouts_match(&last, &expected);
    reused_engine.layout_into(samples[2].clone(), &mut last);
    let expected_empty = fresh_engine.layout(samples[2].clone());
    layouts_match(&last, &expected_empty);
}

#[test]
fn layout_into_truncation_and_fallback_inputs_leave_no_stale_visible_lines() {
    let mut engine = make_engine();
    let mut fresh_engine = make_engine();
    let long = input(
        "第一行内容足够长以产生多行布局，后续行应当被最大行数截断。",
        LayoutConstraints::with_max_lines(80.0, 1),
    );
    let fallback = input(
        "包含制表符\t和显式\r\n换行的输入 \u{1F600}",
        LayoutConstraints::with_defaults(72.0),
    );
    let short = input("好", LayoutConstraints::with_defaults(180.0));

    let mut result = engine.layout(long);
    engine.layout_into(fallback.clone(), &mut result);
    let expected = fresh_engine.layout(fallback);
    layouts_match(&result, &expected);
    assert!(!result.lines.is_empty());

    engine.layout_into(short.clone(), &mut result);
    let expected = fresh_engine.layout(short);
    layouts_match(&result, &expected);
    assert_eq!(1, result.lines.len());
    assert!(result.glyph_runs.iter().all(|run| !run.glyphs.is_empty()));
}

#[test]
fn layout_into_remeasures_when_wrap_changes() {
    let mut engine = make_engine();
    let mut sample = input(
        "一二三四五六七八九十",
        LayoutConstraints::with_defaults(64.0),
    );
    let mut result = engine.layout(sample.clone());
    assert!(result.lines.len() > 1);
    for wrap in [TextWrapMode::NoWrap, TextWrapMode::Wrap] {
        sample.paragraph_style.text_wrap = wrap;
        engine.layout_into(sample.clone(), &mut result);
        let expected = make_engine().layout(sample.clone());
        assert_eq!(result.lines.len(), expected.lines.len());
        layouts_match(&result, &expected);
    }
}

#[test]
fn layout_into_remeasures_preserved_tabs() {
    let mut engine = make_engine();
    let mut sample = input("甲\t乙", LayoutConstraints::with_defaults(320.0));
    sample.paragraph_style.white_space = WhiteSpaceMode::BreakSpaces;
    sample.paragraph_style.tab_size = TabSize::LayoutUnits(64.0);
    let mut result = engine.layout(sample.clone());
    for interval in [0.0, 32.0, 64.0] {
        sample.paragraph_style.tab_size = TabSize::LayoutUnits(interval);
        engine.layout_into(sample.clone(), &mut result);
        let expected = make_engine().layout(sample.clone());
        assert_eq!(result.size, expected.size);
        layouts_match(&result, &expected);
    }
}

#[test]
fn layout_into_keeps_fractional_baseline_accumulation() {
    let mut sample = input(
        "一\n二\n三\n四\n五\n六\n七\n八\n九\n十",
        LayoutConstraints::with_defaults(160.0),
    );
    sample.paragraph_style.line_height = Some(30.3);
    let result = make_engine().layout(sample);
    for lines in result.lines.windows(2) {
        assert_eq!(lines[1].baseline, lines[0].baseline + 30.3);
    }
}
