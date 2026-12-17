// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/shaping/TextShaper.kt

#[cfg(feature = "debug-info")]
use alloc::borrow::ToOwned;
use alloc::{string::String, vec, vec::Vec};

use super::super::core::font_face::{FontFaceId, FontVariationInstance};
use super::super::core::geometry::TextRange;
use super::super::core::layout_model::{Cluster, Glyph, GlyphRun, ShapingDecisionInfo};
use super::super::core::text::Text;
use super::super::core::text_model::TextStyle;
use super::super::font::font_policy::{FontDecision, FontRole};
use icu_properties::{CodePointMapData, PropertyNamesShort, props::Script};

/// 通用和继承字符不主动切换塑造文字。
pub(crate) fn specific_script(ch: char) -> Option<Script> {
    match CodePointMapData::<Script>::new().get(ch) {
        Script::Common | Script::Inherited | Script::Unknown => None,
        script => Some(script),
    }
}

pub(crate) fn shaping_script(source: &Text, role: FontRole) -> Option<&'static str> {
    match role {
        FontRole::CjkText if source.chars().next().and_then(specific_script) == Some(Script::Hangul) => Some("Hang"),
        FontRole::CjkText | FontRole::CjkPunctuation => Some("Hani"),
        FontRole::WesternText => PropertyNamesShort::<Script>::new()
            .get(source.chars().find_map(specific_script).unwrap_or(Script::Latin)),
        _ => None,
    }
}

/// 缺少 face evidence 的 display substitution 所使用的跨模块 capability contract。
pub const UNVERIFIED_DISPLAY_SUBSTITUTION_COVERAGE_ISSUE: &str =
    "UnverifiedDisplaySubstitutionCoverage";

/**
 * 平台将一个 shaping segment itemize 到多个 physical face 时使用的跨模块 capability contract：
 * 例如 CJK 基字带有其 face 缺失的 combining mark、非 CJK script run（Thai、Arabic 等），或跨越
 * fallback 边界的 Latin word。单个 controlled-byte face 无法重放这样的 segment，因此 backend
 * 通过平台 text stack 测量并绘制，而不是进行 outline replay，从而保持 source range 与 layout 正确。
 */
pub const PLATFORM_MULTI_FACE_STRING_DRAW_ISSUE: &str = "PlatformMultiFaceStringDraw";

#[derive(Clone, Debug, PartialEq)]
pub struct ShapingInput {
    pub text: Text,
    pub range: TextRange,
    pub style: TextStyle,
    pub font_decision: FontDecision,
    /// 原文对应的 ISO 15924 文字代码。
    pub script: Option<&'static str>,
    pub display_text: Text,
    /// 此 replay run 明确要求的非默认 OpenType feature。
    pub open_type_features: Vec<String>,
}

impl ShapingInput {
    pub fn new(
        text: Text,
        range: TextRange,
        style: TextStyle,
        font_decision: FontDecision,
    ) -> Self {
        let display_text = text.slice_text(range);
        Self {
            text,
            range,
            style,
            script: shaping_script(&display_text, font_decision.role),
            font_decision,
            display_text,
            open_type_features: Vec::new(),
        }
    }

    pub fn builder(
        text: Text,
        range: TextRange,
        style: TextStyle,
        font_decision: FontDecision,
    ) -> ShapingInputBuilder {
        ShapingInputBuilder {
            input: Self::new(text, range, style, font_decision),
        }
    }
}

pub struct ShapingInputBuilder {
    input: ShapingInput,
}

impl ShapingInputBuilder {
    pub fn display_text(mut self, value: Text) -> Self {
        self.input.display_text = value;
        self
    }

    pub fn open_type_features(mut self, value: Vec<String>) -> Self {
        self.input.open_type_features = value;
        self
    }

    pub fn build(self) -> ShapingInput {
        self.input
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapingResult {
    pub clusters: Vec<Cluster>,
    pub glyph_runs: Vec<GlyphRun>,
    pub decisions: Vec<ShapingDecisionInfo>,
}

impl ShapingResult {
    pub fn new(clusters: Vec<Cluster>, glyph_runs: Vec<GlyphRun>) -> Self {
        Self {
            clusters,
            glyph_runs,
            decisions: Vec::new(),
        }
    }

    pub fn with_decisions(
        clusters: Vec<Cluster>,
        glyph_runs: Vec<GlyphRun>,
        decisions: Vec<ShapingDecisionInfo>,
    ) -> Self {
        Self {
            clusters,
            glyph_runs,
            decisions,
        }
    }
}

pub trait TextShaper {
    fn shape(&self, input: &ShapingInput) -> ShapingResult;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapingSource {
    Stub,
    JvmAwt,
    AndroidPaint,
    Skia,
    HarfBuzz,
    CoreText,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ExplainableStubTextShaper;

impl TextShaper for ExplainableStubTextShaper {
    fn shape(&self, input: &ShapingInput) -> ShapingResult {
        let source_text = input.text.slice_text(input.range);
        let glyph_count = input.display_text.chars().count().max(1) as i32;
        let advance = input.style.font_size * nominal_advance_em(&source_text, &input.display_text);
        let font_face = FontFaceId::new(
            input.font_decision.candidate.key.clone(),
            0,
            FontVariationInstance::default(),
        );
        let cluster = Cluster::with_display_text(
            input.range,
            source_text.clone(),
            input.display_text.clone(),
            font_face.clone(),
            advance,
        );
        let glyph_advance = advance / glyph_count as f32;
        let glyphs = (0..glyph_count)
            .map(|glyph_id| {
                Glyph::builder(glyph_id as u32, input.range, glyph_advance)
                    .x(glyph_advance * glyph_id as f32)
                    .build()
            })
            .collect();
        let run = GlyphRun::new(input.range, font_face.clone(), glyphs, advance);
        // stub 从不测量 ink；所有 glyph 均报告为无 bounds。
        let decision =
            ShapingDecisionInfo::builder(input.range).glyphs_without_ink_bounds(glyph_count);
        #[cfg(feature = "debug-info")]
        let decision =
            decision.debug_info(super::super::core::layout_model::ShapingDecisionDebugInfo {
                source_text,
                display_text: input.display_text.clone(),
                font_face: Some(font_face),
                glyph_count,
                advance,
                source: "Stub".to_owned(),
                reason: "ExplainableStubTextShaper:nominal-em-advance".to_owned(),
                script: None,
                language: None,
                strategy: None,
                feature_evidence: None,
            });
        let decision = decision.build();
        ShapingResult::with_decisions(vec![cluster], vec![run], vec![decision])
    }
}

pub(crate) fn nominal_advance_em(source_text: &Text, display_text: &Text) -> f32 {
    if source_text == "⸺" || display_text == "⸺" {
        2.0
    // 简体中文网格中的 U+0020 是二分空（半 em），而不是全宽空白。deterministic stub 将每个
    // 空格建模为 0.5em，使 word space 与 sino-western gap 处于现实的不足/等于 em 宽度，
    // 而不是人为的 1em。
    } else if !source_text.is_empty() && source_text.chars().all(|character| character == ' ') {
        0.5 * source_text.scalar_len().value() as f32
    } else {
        source_text
            .chars()
            .count()
            .max(display_text.chars().count()) as f32
    }
}
