// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/core/LayoutModel.kt

use alloc::{borrow::ToOwned, format, string::String, vec::Vec};

use super::font_face::FontFaceId;
use super::geometry::{Rect, ScalarOffset, Size, TextRange};
use super::int_range::IntRange;
use super::text::Text;
use super::text_model::{
    DecorationKind, InlineBoxOuterSpacing, InlineObjectPreferredStretchKind, LastLineAlignment,
    LayoutInput, RubyLineHeightMode,
};
use crate::clreq::clreq_profile::AutoSpaceMode;
use crate::clreq::clreq_profile::{HangingPunctuationStyle, KinsokuLevel, PunctuationClass};
use crate::font::font_metrics::{BaselineClass, FontMetricSource, MetricBox};
use crate::font::font_policy::FontRole;
use crate::layout::justifier::JustificationAllocationReason;
use crate::layout::line_optimization::{RepairKind, RepairReasonCode, RepairRejection};
use crate::layout::progressive_break_decisions::ProgressiveBreakTier;
use crate::layout::punctuation_model::PunctuationGeometrySource;
use crate::layout::punctuation_model::{
    GlueKind, PunctuationAnchor, PunctuationAtom, PunctuationSpacingAdjustment, SpacingReason,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Cluster {
    pub range: TextRange,
    pub text: Text,
    pub display_text: Text,
    pub font_face: Option<FontFaceId>,
    pub synthetic_kind: Option<SyntheticClusterKind>,
    pub advance: f32,
    /// 绘制此 cluster 时添加到 line baseline 的垂直偏移（px，+down），使 non-Roman mixed font/size
    /// 按其**字身框底部**对齐。Roman cluster 保留来自 base CJK metrics 的共享 alphabetic baseline，
    /// 因而 CJK + Latin text 位于同一 roman baseline。0 = 无偏移（base CJK 与 Roman run 为通常情况）。
    pub baseline_shift: f32,
    /// 此 cluster glyph origin 前的结构性行内 advance。它属于 `advance`，但 renderer 在绘制 glyph 前将
    /// 它添加到 occupied left edge。DOM inline-start padding 与生成内容使用此通道，使 measure 与 paint
    /// 共享一个 box model。
    pub leading_layout_advance: f32,
    /// 从 cluster pen 到 glyph origin 的、由 layout 拥有的水平偏移。
    pub glyph_inline_shift: f32,
}

impl Cluster {
    pub fn new(range: TextRange, text: Text, font_face: FontFaceId, advance: f32) -> Self {
        Self {
            display_text: text.clone(),
            range,
            text,
            font_face: Some(font_face),
            synthetic_kind: None,
            advance,
            baseline_shift: 0.0,
            leading_layout_advance: 0.0,
            glyph_inline_shift: 0.0,
        }
    }
    pub fn with_display_text(
        range: TextRange,
        text: Text,
        display_text: Text,
        font_face: FontFaceId,
        advance: f32,
    ) -> Self {
        Self {
            range,
            text,
            display_text,
            font_face: Some(font_face),
            synthetic_kind: None,
            advance,
            baseline_shift: 0.0,
            leading_layout_advance: 0.0,
            glyph_inline_shift: 0.0,
        }
    }
    pub fn with_baseline_shift(
        range: TextRange,
        text: Text,
        display_text: Text,
        font_face: FontFaceId,
        advance: f32,
        baseline_shift: f32,
    ) -> Self {
        Self {
            range,
            text,
            display_text,
            font_face: Some(font_face),
            synthetic_kind: None,
            advance,
            baseline_shift,
            leading_layout_advance: 0.0,
            glyph_inline_shift: 0.0,
        }
    }
    pub fn builder(
        range: TextRange,
        text: Text,
        font_face: FontFaceId,
        advance: f32,
    ) -> ClusterBuilder {
        ClusterBuilder {
            cluster: Self::new(range, text, font_face, advance),
        }
    }

    pub fn synthetic(
        range: TextRange,
        text: Text,
        display_text: Text,
        synthetic_kind: SyntheticClusterKind,
        advance: f32,
    ) -> Self {
        Self {
            range,
            text,
            display_text,
            font_face: None,
            synthetic_kind: Some(synthetic_kind),
            advance,
            baseline_shift: 0.0,
            leading_layout_advance: 0.0,
            glyph_inline_shift: 0.0,
        }
    }
}

/// 由布局拥有、不包含字体面或字形回放信息的合成 cluster。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntheticClusterKind {
    MandatoryBreak,
    ZeroWidthSoftBreak,
    InlineObject,
    WhiteSpace,
}

pub struct ClusterBuilder {
    cluster: Cluster,
}
impl ClusterBuilder {
    pub fn display_text(mut self, value: Text) -> Self {
        self.cluster.display_text = value;
        self
    }
    pub fn baseline_shift(mut self, value: f32) -> Self {
        self.cluster.baseline_shift = value;
        self
    }
    pub fn leading_layout_advance(mut self, value: f32) -> Self {
        self.cluster.leading_layout_advance = value;
        self
    }
    pub fn glyph_inline_shift(mut self, value: f32) -> Self {
        self.cluster.glyph_inline_shift = value;
        self
    }
    pub fn build(self) -> Cluster {
        self.cluster
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlyphRun {
    pub range: TextRange,
    pub font_face: FontFaceId,
    pub glyphs: Vec<Glyph>,
    pub advance: f32,
    /// 当前端从 source text 而不是 glyph id 绘制此 run 时必须重放的 OpenType feature。这是 shaping output，
    /// 而不是 renderer-side guess：measurement 与 DOM paint 必须使用同一个列表。
    pub open_type_features: Vec<String>,
}
impl GlyphRun {
    pub fn new(range: TextRange, font_face: FontFaceId, glyphs: Vec<Glyph>, advance: f32) -> Self {
        Self {
            range,
            font_face,
            glyphs,
            advance,
            open_type_features: Vec::new(),
        }
    }
    pub fn with_open_type_features(
        range: TextRange,
        font_face: FontFaceId,
        glyphs: Vec<Glyph>,
        advance: f32,
        open_type_features: Vec<String>,
    ) -> Self {
        Self {
            range,
            font_face,
            glyphs,
            advance,
            open_type_features,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub id: u32,
    pub cluster_range: TextRange,
    /// font/shaper space 中 shaped glyph advance。由 layout 拥有的 trailing space（autospace、justification、
    /// ruby/bopomofo avoidance、punctuation glue）位于 `Cluster.advance`，不得折回 glyph position；精确的
    /// glyph replay 依赖保留 shaper 自身的 pair positioning。
    pub advance: f32,
    /// 相对 cluster pen origin 的 glyph origin，位于与 `advance` 相同的 shaper space。frontend 在
    /// `cluster_draw_x + x` 绘制；移向下一 cluster 使用 `Cluster.advance`，而不是 glyph advance 求和。
    pub x: f32,
    /// 相对 cluster baseline 的 glyph origin y。horizontal text 通常为 0；platform shaper 可提供非零 glyph placement。
    pub y: f32,
    /// 用于 glyph id 回放的受控字体面标识。core/layout 代码不解析该标识。
    pub render_font_face: Option<FontFaceId>,
    pub bounds: Option<Rect>,
    /// 此 glyph 在 OpenType `halt`（alternate half-width metrics）下的 advance，由单独 feature-tagged shaping pass
    /// 测量。当 shaper 无法测量 feature（AWT、stub），或 font 不提供 alternate（`halt` advance == default advance）时为 None。
    pub halt_advance: Option<f32>,
    /// `halt` 施加的 x placement shift（例如 leading blank 被 trim 的 opening bracket 为 -0.5em）。
    /// punctuation geometry 直接使用它分配 leading/trailing compression budget。
    pub halt_placement_x: Option<f32>,
}
impl Glyph {
    pub fn builder(id: u32, cluster_range: TextRange, advance: f32) -> GlyphBuilder {
        GlyphBuilder {
            glyph: Self {
                id,
                cluster_range,
                advance,
                x: 0.0,
                y: 0.0,
                render_font_face: None,
                bounds: None,
                halt_advance: None,
                halt_placement_x: None,
            },
        }
    }
}
pub struct GlyphBuilder {
    glyph: Glyph,
}
impl GlyphBuilder {
    pub fn x(mut self, value: f32) -> Self {
        self.glyph.x = value;
        self
    }
    pub fn y(mut self, value: f32) -> Self {
        self.glyph.y = value;
        self
    }
    pub fn render_font_face(mut self, value: Option<FontFaceId>) -> Self {
        self.glyph.render_font_face = value;
        self
    }
    pub fn bounds(mut self, value: Option<Rect>) -> Self {
        self.glyph.bounds = value;
        self
    }
    pub fn halt_advance(mut self, value: Option<f32>) -> Self {
        self.glyph.halt_advance = value;
        self
    }
    pub fn halt_placement_x(mut self, value: Option<f32>) -> Self {
        self.glyph.halt_placement_x = value;
        self
    }
    pub fn build(self) -> Glyph {
        self.glyph
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineBox {
    pub range: TextRange,
    /// 此行拥有的 cluster index 的包含区间。renderer 必须使用它，而不是从 `range` 重推 membership：
    /// PushIn、CarryPrevious、hanging punctuation、hyphenation 等 repair pass 都是 cluster-level decision。
    pub cluster_range: IntRange,
    pub baseline: f32,
    pub top: f32,
    pub bottom: f32,
    pub natural_width: f32,
    pub adjusted_width: f32,
    pub visual_width: f32,
    /// 最终对齐宽度：justify 与 Tab 之后排除行尾悬挂部分的宽度。
    pub alignment_width: f32,
    /// 由 `LineEndHangingPunctuation`（CLREQ 行尾点号悬挂）选中的一个或多个 trailing mark 的总 advance。
    /// 它是 emitted line paint 的一部分而非 overflow text：当此值非零时，裁切 `TextOverflow.Clip` 的 frontend
    /// 必须允许最终 `visual_width`。ordinary profile path 悬挂一个 mark；只有具名 impossible-measure contextual run
    /// 可包含更多。未悬挂时为 0。
    pub hanging_punctuation_advance: f32,
    /// 此 line 沿 inline axis 的 start-edge inset（paragraph first line 的段首缩进；其余为 0）。renderer 必须从
    /// 此 offset 开始 pen；上方 width field 不包含它。
    pub indent: f32,
    /// 此行结束原因。只有 automatic wrap 有资格 paragraph justification；mandatory break 与 paragraph end
    /// 保留其 natural width（ADR 0037）。
    pub end_reason: LineEndReason,
    /// 悬挂于此行末尾的 hyphen 宽度（`LineEndHangingHyphen`，ADR 0029）：当行在 Western hyphenation point
    /// 处于词中结束时非零。hyphen 位于 `visual_width` 后（不计入 width field，模拟行尾点号悬挂）——renderer 在
    /// `indent + visual_width` 绘制 `-`。其余情况为 0。
    pub hyphen_advance: f32,
    /// 在 `indent + visual_width` 重放的 synthetic line-end hyphen shape-once glyph。
    pub hyphen_glyphs: Vec<Glyph>,
    /// 合成行尾已计入视觉宽度，正文范围和簇索引不包含标记。
    pub ellipsis: Option<alloc::boxed::Box<crate::layout::ellipsis::LineEllipsisGeometry>>,
}
impl LineBox {
    /// 标记的行内占用框，不包含前置间距和预留区。显式空标记的宽度为零。
    pub fn ellipsis_bounds(&self) -> Option<Rect> {
        let ellipsis = self.ellipsis.as_ref()?;
        let right = self.indent + self.visual_width;
        Some(Rect {
            left: right - ellipsis.marker.advance,
            right,
            top: self.top,
            bottom: self.bottom,
        })
    }

    /// 按重放顺序返回合成字形和布局坐标系下的字形原点，已计入基线偏移。
    pub fn ellipsis_glyphs(&self) -> impl Iterator<Item = (&Glyph, f32, f32)> {
        self.ellipsis.iter().flat_map(move |ellipsis| {
            let x = self.indent + self.visual_width - ellipsis.marker.advance;
            let y = self.baseline + ellipsis.baseline_shift;
            ellipsis
                .marker
                .glyph_runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .map(move |glyph| (glyph, x + glyph.x, y + glyph.y))
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn builder(
        range: TextRange,
        cluster_range: IntRange,
        baseline: f32,
        top: f32,
        bottom: f32,
        natural_width: f32,
        adjusted_width: f32,
        visual_width: f32,
    ) -> LineBoxBuilder {
        LineBoxBuilder {
            line: Self {
                range,
                cluster_range,
                baseline,
                top,
                bottom,
                natural_width,
                adjusted_width,
                visual_width,
                alignment_width: visual_width,
                hanging_punctuation_advance: 0.0,
                indent: 0.0,
                end_reason: LineEndReason::ParagraphEnd,
                hyphen_advance: 0.0,
                hyphen_glyphs: Vec::new(),
                ellipsis: None,
            },
        }
    }
}
pub struct LineBoxBuilder {
    line: LineBox,
}
impl LineBoxBuilder {
    pub fn alignment_width(mut self, value: f32) -> Self {
        self.line.alignment_width = value;
        self
    }
    pub fn hanging_punctuation_advance(mut self, value: f32) -> Self {
        self.line.hanging_punctuation_advance = value;
        self
    }
    pub fn indent(mut self, value: f32) -> Self {
        self.line.indent = value;
        self
    }
    pub fn end_reason(mut self, value: LineEndReason) -> Self {
        self.line.end_reason = value;
        self
    }
    pub fn hyphen_advance(mut self, value: f32) -> Self {
        self.line.hyphen_advance = value;
        self
    }
    pub fn hyphen_glyphs(mut self, value: Vec<Glyph>) -> Self {
        self.line.hyphen_glyphs = value;
        self
    }
    pub fn ellipsis(
        mut self,
        value: Option<alloc::boxed::Box<crate::layout::ellipsis::LineEllipsisGeometry>>,
    ) -> Self {
        self.line.ellipsis = value;
        self
    }
    pub fn build(self) -> LineBox {
        self.line
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEndReason {
    AutoWrap,
    MandatoryBreak,
    ParagraphEnd,
}

/// 排版产出的运行时数据。
///
/// 这些数据由查询、绘制与几何计算消费，与 `debug` 里的诊断记录同源但用途不同。
/// 放在 `LayoutResult` 的平级字段，使功能路径不依赖诊断记录。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutOutput {
    /// 本段有行因高度或行数限制未能完整显示。外部续文与行内截短不计入。
    pub has_hidden_lines: bool,
    /// 每个 font resolution 范围解析出的字体角色。
    pub font_roles: Vec<ResolvedFontRole>,
    /// 每个 font resolution 范围解析出的行内度量。
    pub font_metrics: Vec<ResolvedFontMetrics>,
    /// 每个 cluster 解析后的行内几何。
    pub clusters: Vec<ResolvedClusterGeometry>,
    /// 标点几何：advance、body、ink bounds 与两侧 glue 预算。
    pub punctuation: Vec<PunctuationAtom>,
    /// 标点间距压缩结果。
    pub spacing: Vec<PunctuationSpacingAdjustment>,
    /// 行边缘 trim。
    pub line_edge_trims: Vec<LineEdgeTrimDecisionInfo>,
    /// 注音几何。
    pub annotations: AnnotationGeometry,
    /// 装饰几何。
    pub decorations: DecorationGeometry,
    /// 可见行内的对象几何。
    pub inline_objects: Vec<InlineObjectGeometry>,
    /// 空白几何。
    pub white_space: WhiteSpaceGeometry,
    /// 空输入段落的行盒几何。
    ///
    /// 空文本布局不向 `LayoutResult.lines` 产出条目；该字段保留由段样式推导的单行几何，
    /// 供光标与空段几何查询使用。非空段落为 `None`。
    pub empty_line: Option<LineBox>,
}

/// 一个行内对象在布局结果中的位置。
///
/// 绘制方按 `range` 回查输入声明取对象身份，`cluster_index` 与 `line_index`
/// 指向它在结果中的落位。
#[derive(Clone, Debug, PartialEq)]
pub struct InlineObjectGeometry {
    pub range: TextRange,
    pub cluster_index: i32,
    pub line_index: i32,
    pub advance: f32,
    pub ascent: f32,
    pub descent: f32,
}

/// 一个 font resolution 范围解析出的字体角色。
///
/// `range` 是 resolution 范围，不保证与最终 cluster 一一对应。
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedFontRole {
    pub range: TextRange,
    pub role: FontRole,
    pub face: FontFaceId,
}

/// 一个 font resolution 范围解析出的行内度量。
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedFontMetrics {
    pub range: TextRange,
    pub face: FontFaceId,
    pub role: FontRole,
    pub ascent: f32,
    pub descent: f32,
    pub baseline_class: BaselineClass,
    pub metric_box: MetricBox,
    pub source: FontMetricSource,
}

/// 一个 cluster 解析后的行内几何。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedClusterGeometry {
    pub range: TextRange,
    pub base_advance: f32,
    pub body_width: f32,
    pub leading_glue: GlueSpan,
    pub trailing_glue: GlueSpan,
    pub justification_delta: f32,
    pub ruby_spread: f32,
    pub glyph_inline_shift: f32,
    pub resolved_advance: f32,
}

/// 一侧 glue 的自然量与已消耗量。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlueSpan {
    pub natural: f32,
    pub consumed: f32,
}

impl GlueSpan {
    /// 尚未被消耗的剩余量。
    pub fn remaining(self) -> f32 {
        (self.natural - self.consumed).max(0.0)
    }
}

/// 注音几何。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotationGeometry {
    pub ruby: Vec<RubyGeometry>,
    pub bopomofo: Vec<BopomofoGeometry>,
}

/// 装饰几何。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DecorationGeometry {
    /// 着重号的逐 cluster 绘制锚点。
    pub emphasis_dots: Vec<EmphasisDotGeometry>,
    /// 示亡号、专名号、书名号的逐行几何。
    pub segments: Vec<DecorationSegmentGeometry>,
}

/// 着重号的逐 cluster 绘制锚点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmphasisDotGeometry {
    pub cluster_range: TextRange,
    pub kind: DecorationKind,
    /// 生成该锚点的 `DecorationSpan` 声明的范围身份；`None` 表示未声明。
    ///
    /// 绘制方按 `(kind, id)` 匹配样式声明，同一 `kind` 的多个声明需要靠它区分。
    pub id: Option<u32>,
    pub applied: bool,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub dot_diameter: f32,
}

/// 空白几何。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WhiteSpaceGeometry {
    pub units: Vec<crate::layout::white_space::WhiteSpaceUnit>,
    pub line_adjustments: Vec<LineWhiteSpaceDecisionInfo>,
    /// autospace 作用于 cluster 的记录。
    pub auto_space: Vec<AutoSpaceDecisionInfo>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutResult {
    pub input: LayoutInput,
    pub size: Size,
    pub clusters: Vec<Cluster>,
    pub glyph_runs: Vec<GlyphRun>,
    pub lines: Vec<LineBox>,
    /// 排版产出的运行时数据：查询、绘制与几何计算消费。
    pub layout: LayoutOutput,
    /// 诊断记录。仅 `debug-info` feature 开启时存在。
    #[cfg(feature = "debug-info")]
    pub debug: LayoutDebugInfo,
}
impl LayoutResult {
    pub fn new(
        input: LayoutInput,
        size: Size,
        clusters: Vec<Cluster>,
        glyph_runs: Vec<GlyphRun>,
        lines: Vec<LineBox>,
    ) -> Self {
        Self {
            input,
            size,
            clusters,
            glyph_runs,
            lines,
            layout: LayoutOutput::default(),
            #[cfg(feature = "debug-info")]
            debug: LayoutDebugInfo::default(),
        }
    }
    #[cfg(feature = "debug-info")]
    pub fn with_debug(
        input: LayoutInput,
        size: Size,
        clusters: Vec<Cluster>,
        glyph_runs: Vec<GlyphRun>,
        lines: Vec<LineBox>,
        debug: LayoutDebugInfo,
    ) -> Self {
        Self {
            input,
            size,
            clusters,
            glyph_runs,
            lines,
            layout: LayoutOutput::default(),
            debug,
        }
    }
    /// 提供运行时数据；诊断记录只在 `debug-info` 开启时同时提供。
    #[cfg(feature = "debug-info")]
    pub fn with_layout_and_debug(
        input: LayoutInput,
        size: Size,
        clusters: Vec<Cluster>,
        glyph_runs: Vec<GlyphRun>,
        lines: Vec<LineBox>,
        layout: LayoutOutput,
        debug: LayoutDebugInfo,
    ) -> Self {
        Self {
            input,
            size,
            clusters,
            glyph_runs,
            lines,
            layout,
            debug,
        }
    }
    /// 只提供运行时数据。
    #[cfg(not(feature = "debug-info"))]
    pub fn with_layout(
        input: LayoutInput,
        size: Size,
        clusters: Vec<Cluster>,
        glyph_runs: Vec<GlyphRun>,
        lines: Vec<LineBox>,
        layout: LayoutOutput,
    ) -> Self {
        Self {
            input,
            size,
            clusters,
            glyph_runs,
            lines,
            layout,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutDebugInfo {
    pub white_space_units: Vec<crate::layout::white_space::WhiteSpaceUnit>,
    pub line_white_space_adjustments: Vec<LineWhiteSpaceDecisionInfo>,
    pub font_decisions: Vec<FontDecisionInfo>,
    pub shaping_decisions: Vec<ShapingDecisionInfo>,
    pub metric_decisions: Vec<MetricDecisionInfo>,
    pub punctuation_decisions: Vec<PunctuationDecisionInfo>,
    pub geometry_decisions: Vec<ClusterGeometryDecisionInfo>,
    pub spacing_decisions: Vec<SpacingDecisionInfo>,
    pub role_overrides: Vec<RoleOverrideInfo>,
    pub line_decisions: Vec<LineDecisionInfo>,
    pub justification_decisions: Vec<JustificationDecisionInfo>,
    pub auto_space_decisions: Vec<AutoSpaceDecisionInfo>,
    pub line_edge_trim_decisions: Vec<LineEdgeTrimDecisionInfo>,
    pub decoration_decisions: Vec<DecorationDecisionInfo>,
    pub decoration_segments: Vec<DecorationSegmentGeometry>,
    pub ruby_decisions: Vec<RubyGeometry>,
    pub bopomofo_decisions: Vec<BopomofoGeometry>,
    pub mandatory_break_decisions: Vec<MandatoryBreakDecisionInfo>,
    pub max_lines_decision: Option<MaxLinesDecisionInfo>,
    pub line_spacing_decision: Option<LineSpacingDecisionInfo>,
    pub ruby_line_height_decision: Option<RubyLineHeightDecisionInfo>,
    pub inline_object_line_height_decision: Option<InlineObjectLineHeightDecisionInfo>,
    pub kinsoku_decision: Option<KinsokuDecisionInfo>,
    pub contextual_kinsoku_decisions: Vec<ContextualKinsokuDecisionInfo>,
    pub line_length_grid_decision: Option<LineLengthGridDecisionInfo>,
    pub first_line_indent_decision: Option<FirstLineIndentDecisionInfo>,
    pub inline_box_decisions: Vec<InlineBoxDecisionInfo>,
    pub inline_object_decisions: Vec<InlineObjectDecisionInfo>,
    pub inline_object_punctuation_attachment_decisions:
        Vec<InlineObjectPunctuationAttachmentDecisionInfo>,
    pub zero_width_break_decisions: Vec<ZeroWidthBreakDecisionInfo>,
    pub break_opportunity_decisions: Vec<BreakOpportunityDecisionInfo>,
    pub emergency_tracking_eligibility_decisions: Vec<EmergencyTrackingEligibilityDecisionInfo>,
}

impl LayoutDebugInfo {
    pub fn builder() -> LayoutDebugInfoBuilder {
        LayoutDebugInfoBuilder {
            debug: Self::default(),
        }
    }
}

pub struct LayoutDebugInfoBuilder {
    debug: LayoutDebugInfo,
}

impl LayoutDebugInfoBuilder {
    pub fn font_decisions(mut self, value: Vec<FontDecisionInfo>) -> Self {
        self.debug.font_decisions = value;
        self
    }
    pub fn shaping_decisions(mut self, value: Vec<ShapingDecisionInfo>) -> Self {
        self.debug.shaping_decisions = value;
        self
    }
    pub fn metric_decisions(mut self, value: Vec<MetricDecisionInfo>) -> Self {
        self.debug.metric_decisions = value;
        self
    }
    pub fn punctuation_decisions(mut self, value: Vec<PunctuationDecisionInfo>) -> Self {
        self.debug.punctuation_decisions = value;
        self
    }
    pub fn geometry_decisions(mut self, value: Vec<ClusterGeometryDecisionInfo>) -> Self {
        self.debug.geometry_decisions = value;
        self
    }
    pub fn spacing_decisions(mut self, value: Vec<SpacingDecisionInfo>) -> Self {
        self.debug.spacing_decisions = value;
        self
    }
    pub fn role_overrides(mut self, value: Vec<RoleOverrideInfo>) -> Self {
        self.debug.role_overrides = value;
        self
    }
    pub fn line_decisions(mut self, value: Vec<LineDecisionInfo>) -> Self {
        self.debug.line_decisions = value;
        self
    }
    pub fn justification_decisions(mut self, value: Vec<JustificationDecisionInfo>) -> Self {
        self.debug.justification_decisions = value;
        self
    }
    pub fn auto_space_decisions(mut self, value: Vec<AutoSpaceDecisionInfo>) -> Self {
        self.debug.auto_space_decisions = value;
        self
    }
    pub fn line_edge_trim_decisions(mut self, value: Vec<LineEdgeTrimDecisionInfo>) -> Self {
        self.debug.line_edge_trim_decisions = value;
        self
    }
    pub fn decoration_decisions(mut self, value: Vec<DecorationDecisionInfo>) -> Self {
        self.debug.decoration_decisions = value;
        self
    }
    pub fn decoration_segments(mut self, value: Vec<DecorationSegmentGeometry>) -> Self {
        self.debug.decoration_segments = value;
        self
    }
    pub fn ruby_decisions(mut self, value: Vec<RubyGeometry>) -> Self {
        self.debug.ruby_decisions = value;
        self
    }
    pub fn bopomofo_decisions(mut self, value: Vec<BopomofoGeometry>) -> Self {
        self.debug.bopomofo_decisions = value;
        self
    }
    pub fn mandatory_break_decisions(mut self, value: Vec<MandatoryBreakDecisionInfo>) -> Self {
        self.debug.mandatory_break_decisions = value;
        self
    }
    pub fn max_lines_decision(mut self, value: Option<MaxLinesDecisionInfo>) -> Self {
        self.debug.max_lines_decision = value;
        self
    }
    pub fn line_spacing_decision(mut self, value: Option<LineSpacingDecisionInfo>) -> Self {
        self.debug.line_spacing_decision = value;
        self
    }
    pub fn ruby_line_height_decision(mut self, value: Option<RubyLineHeightDecisionInfo>) -> Self {
        self.debug.ruby_line_height_decision = value;
        self
    }
    pub fn inline_object_line_height_decision(
        mut self,
        value: Option<InlineObjectLineHeightDecisionInfo>,
    ) -> Self {
        self.debug.inline_object_line_height_decision = value;
        self
    }
    pub fn kinsoku_decision(mut self, value: Option<KinsokuDecisionInfo>) -> Self {
        self.debug.kinsoku_decision = value;
        self
    }
    pub fn contextual_kinsoku_decisions(
        mut self,
        value: Vec<ContextualKinsokuDecisionInfo>,
    ) -> Self {
        self.debug.contextual_kinsoku_decisions = value;
        self
    }
    pub fn line_length_grid_decision(mut self, value: Option<LineLengthGridDecisionInfo>) -> Self {
        self.debug.line_length_grid_decision = value;
        self
    }
    pub fn first_line_indent_decision(
        mut self,
        value: Option<FirstLineIndentDecisionInfo>,
    ) -> Self {
        self.debug.first_line_indent_decision = value;
        self
    }
    pub fn inline_box_decisions(mut self, value: Vec<InlineBoxDecisionInfo>) -> Self {
        self.debug.inline_box_decisions = value;
        self
    }
    pub fn inline_object_decisions(mut self, value: Vec<InlineObjectDecisionInfo>) -> Self {
        self.debug.inline_object_decisions = value;
        self
    }
    pub fn inline_object_punctuation_attachment_decisions(
        mut self,
        value: Vec<InlineObjectPunctuationAttachmentDecisionInfo>,
    ) -> Self {
        self.debug.inline_object_punctuation_attachment_decisions = value;
        self
    }
    pub fn zero_width_break_decisions(mut self, value: Vec<ZeroWidthBreakDecisionInfo>) -> Self {
        self.debug.zero_width_break_decisions = value;
        self
    }
    pub fn break_opportunity_decisions(mut self, value: Vec<BreakOpportunityDecisionInfo>) -> Self {
        self.debug.break_opportunity_decisions = value;
        self
    }
    pub fn emergency_tracking_eligibility_decisions(
        mut self,
        value: Vec<EmergencyTrackingEligibilityDecisionInfo>,
    ) -> Self {
        self.debug.emergency_tracking_eligibility_decisions = value;
        self
    }
    pub fn build(self) -> LayoutDebugInfo {
        self.debug
    }
}

/// 在原本不可分割的 shaping segment 内暴露干净 line-break offset 的具名 source-level policy。
/// offset 是绝对 scalar source offset；不插入 source character 或 synthetic glyph。
#[derive(Clone, Debug, PartialEq)]
pub struct BreakOpportunityDecisionInfo {
    pub range: TextRange,
    pub source_text: Text,
    pub break_offsets: Vec<ScalarOffset>,
    pub reason: alloc::borrow::Cow<'static, str>,
    /// Unicode 基础断点的裁剪来源，与技术断词层级独立。
    pub boundary_source: Option<&'static str>,
    /// 当此 decision 属于 progressive break span 时的有序 policy tier。
    pub tier: Option<ProgressiveBreakTier>,
}
impl BreakOpportunityDecisionInfo {
    pub fn new(
        range: TextRange,
        source_text: Text,
        break_offsets: Vec<ScalarOffset>,
        reason: &'static str,
    ) -> Self {
        Self {
            range,
            source_text,
            break_offsets,
            reason: reason.into(),
            boundary_source: None,
            tier: None,
        }
    }
    pub fn with_tier(
        range: TextRange,
        source_text: Text,
        break_offsets: Vec<ScalarOffset>,
        reason: &'static str,
        tier: Option<ProgressiveBreakTier>,
    ) -> Self {
        Self {
            range,
            source_text,
            break_offsets,
            reason: reason.into(),
            boundary_source: None,
            tier,
        }
    }
}

/// progressive technical span 内被拒绝 tier 的紧凑集合。
///
/// 5 个 tier 用 `u8` 位表示，使原因相等比较退化为整数比较且不分配。
/// 迭代顺序按 `ProgressiveBreakTier::priority()` 升序，与既有 dump 文本一致。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RejectedTierSet(u8);

impl RejectedTierSet {
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn insert(&mut self, tier: ProgressiveBreakTier) {
        self.0 |= 1 << tier.priority();
    }

    pub fn contains(self, tier: ProgressiveBreakTier) -> bool {
        self.0 & (1 << tier.priority()) != 0
    }

    /// 从 `HashSet` 转换；空集合返回 `None`，以便用 `Option` 表达「未被拒绝」。
    pub fn from_tiers(tiers: impl IntoIterator<Item = ProgressiveBreakTier>) -> Option<Self> {
        let mut set = Self::default();
        for tier in tiers {
            set.insert(tier);
        }
        (!set.is_empty()).then_some(set)
    }

    /// 按 priority 升序输出 tier，供 dump 拼成原有文本。
    pub fn ordered(self) -> impl Iterator<Item = ProgressiveBreakTier> {
        const ORDER: [ProgressiveBreakTier; 5] = [
            ProgressiveBreakTier::Whitespace,
            ProgressiveBreakTier::Structural,
            ProgressiveBreakTier::Syllable,
            ProgressiveBreakTier::WholeToken,
            ProgressiveBreakTier::Emergency,
        ];
        ORDER.into_iter().filter(move |tier| self.contains(*tier))
    }
}

/// 非词典形式的强 token 分类：命中后该 token 不参与 syllable 分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrongNonLexicalReason {
    LongRepeatedLetterRun,
    LongHexIdentityRun,
    LongMixedAlphaNumericIdentifier,
}

impl StrongNonLexicalReason {
    pub fn name(self) -> &'static str {
        match self {
            Self::LongRepeatedLetterRun => "LongRepeatedLetterRun",
            Self::LongHexIdentityRun => "LongHexIdentityRun",
            Self::LongMixedAlphaNumericIdentifier => "LongMixedAlphaNumericIdentifier",
        }
    }
}

/// 一个 source range 成为 emergency tracking eligible 的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmergencyTrackingReason {
    /// progressive technical span 内的整体候选。
    ProgressiveTechnicalSpan,
    /// 当前行的技术 tier 被拒绝，因而改走 emergency。
    CurrentLineTechnicalTierRejection(RejectedTierSet),
    /// 非词典形式的强 token。
    StrongNonLexical(StrongNonLexicalReason),
}

impl EmergencyTrackingReason {
    /// dump 使用的原有文本。
    pub fn name(self) -> String {
        match self {
            Self::ProgressiveTechnicalSpan => "ProgressiveTechnicalSpan".to_owned(),
            Self::StrongNonLexical(reason) => reason.name().to_owned(),
            Self::CurrentLineTechnicalTierRejection(tiers) => {
                let mut out = String::from("CurrentLineTechnicalTierRejection:");
                for (index, tier) in tiers.ordered().enumerate() {
                    if index > 0 {
                        out.push('+');
                    }
                    out.push_str(tier_name(tier));
                }
                out
            }
        }
    }
}

/// 与 `format!("{:?}", tier)` 等价的固定名称，避免依赖 `Debug` 格式。
pub fn tier_name(tier: ProgressiveBreakTier) -> &'static str {
    match tier {
        ProgressiveBreakTier::Whitespace => "Whitespace",
        ProgressiveBreakTier::Structural => "Structural",
        ProgressiveBreakTier::Syllable => "Syllable",
        ProgressiveBreakTier::WholeToken => "WholeToken",
        ProgressiveBreakTier::Emergency => "Emergency",
    }
}

/// 显式允许以 grapheme-safe tracking 吸收原本无法填满的行 deficit 的 source range。普通 Western prose
/// 不在此列表中，因而默认绝不成为 tracking-eligible。
#[derive(Clone, Debug, PartialEq)]
pub struct EmergencyTrackingEligibilityDecisionInfo {
    pub range: TextRange,
    #[cfg(feature = "debug-info")]
    pub source_text: Text,
    pub reason: EmergencyTrackingReason,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InlineBoxDecisionInfo {
    pub range: TextRange,
    pub inline_start: f32,
    pub inline_end: f32,
    pub outer_spacing: InlineBoxOuterSpacing,
    pub first_cluster_index: i32,
    pub last_cluster_index: i32,
    /// 内置常量标签，不随输入变化。
    pub reason: &'static str,
}
impl InlineBoxDecisionInfo {
    pub fn new(
        range: TextRange,
        inline_start: f32,
        inline_end: f32,
        outer_spacing: InlineBoxOuterSpacing,
        first_cluster_index: i32,
        last_cluster_index: i32,
    ) -> Self {
        Self {
            range,
            inline_start,
            inline_end,
            outer_spacing,
            first_cluster_index,
            last_cluster_index,
            reason: "InlineBoxBoundaryAdvance",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct InlineObjectDecisionInfo {
    pub range: TextRange,
    pub advance: f32,
    pub ascent: f32,
    pub descent: f32,
    pub cluster_index: i32,
    pub line_index: i32,
    pub leading_uniform_stretch: bool,
    pub leading_preferred_stretch_kind: Option<InlineObjectPreferredStretchKind>,
    pub leading_preferred_stretch_natural_width: f32,
    pub leading_preferred_stretch_target_width: f32,
    pub leading_preferred_stretch_capacity: f32,
    pub leading_prevents_line_break: bool,
    pub leading_shrink_capacity: f32,
    pub leading_line_end_discardable_advance: f32,
    pub trailing_uniform_stretch: bool,
    pub trailing_preferred_stretch_kind: Option<InlineObjectPreferredStretchKind>,
    pub trailing_preferred_stretch_natural_width: f32,
    pub trailing_preferred_stretch_target_width: f32,
    pub trailing_preferred_stretch_capacity: f32,
    pub trailing_prevents_line_break: bool,
    pub trailing_shrink_capacity: f32,
    pub trailing_line_end_discardable_advance: f32,
    /// 内置常量标签：`MeasurableOpaqueInlineObject` 或 `AdjustableInlineObject`。
    pub reason: &'static str,
}
impl InlineObjectDecisionInfo {
    pub fn builder(
        range: TextRange,
        advance: f32,
        ascent: f32,
        descent: f32,
        cluster_index: i32,
        line_index: i32,
    ) -> InlineObjectDecisionInfoBuilder {
        InlineObjectDecisionInfoBuilder {
            decision: Self {
                range,
                advance,
                ascent,
                descent,
                cluster_index,
                line_index,
                leading_uniform_stretch: false,
                leading_preferred_stretch_kind: None,
                leading_preferred_stretch_natural_width: 0.0,
                leading_preferred_stretch_target_width: 0.0,
                leading_preferred_stretch_capacity: 0.0,
                leading_prevents_line_break: false,
                leading_shrink_capacity: 0.0,
                leading_line_end_discardable_advance: 0.0,
                trailing_uniform_stretch: false,
                trailing_preferred_stretch_kind: None,
                trailing_preferred_stretch_natural_width: 0.0,
                trailing_preferred_stretch_target_width: 0.0,
                trailing_preferred_stretch_capacity: 0.0,
                trailing_prevents_line_break: false,
                trailing_shrink_capacity: 0.0,
                trailing_line_end_discardable_advance: 0.0,
                reason: "MeasurableOpaqueInlineObject",
            },
        }
    }
}
pub struct InlineObjectDecisionInfoBuilder {
    decision: InlineObjectDecisionInfo,
}
impl InlineObjectDecisionInfoBuilder {
    pub fn leading_uniform_stretch(mut self, value: bool) -> Self {
        self.decision.leading_uniform_stretch = value;
        self
    }
    pub fn leading_preferred_stretch_kind(
        mut self,
        value: Option<InlineObjectPreferredStretchKind>,
    ) -> Self {
        self.decision.leading_preferred_stretch_kind = value;
        self
    }
    pub fn leading_preferred_stretch_natural_width(mut self, value: f32) -> Self {
        self.decision.leading_preferred_stretch_natural_width = value;
        self
    }
    pub fn leading_preferred_stretch_target_width(mut self, value: f32) -> Self {
        self.decision.leading_preferred_stretch_target_width = value;
        self
    }
    pub fn leading_preferred_stretch_capacity(mut self, value: f32) -> Self {
        self.decision.leading_preferred_stretch_capacity = value;
        self
    }
    pub fn leading_prevents_line_break(mut self, value: bool) -> Self {
        self.decision.leading_prevents_line_break = value;
        self
    }
    pub fn leading_shrink_capacity(mut self, value: f32) -> Self {
        self.decision.leading_shrink_capacity = value;
        self
    }
    pub fn leading_line_end_discardable_advance(mut self, value: f32) -> Self {
        self.decision.leading_line_end_discardable_advance = value;
        self
    }
    pub fn trailing_uniform_stretch(mut self, value: bool) -> Self {
        self.decision.trailing_uniform_stretch = value;
        self
    }
    pub fn trailing_preferred_stretch_kind(
        mut self,
        value: Option<InlineObjectPreferredStretchKind>,
    ) -> Self {
        self.decision.trailing_preferred_stretch_kind = value;
        self
    }
    pub fn trailing_preferred_stretch_natural_width(mut self, value: f32) -> Self {
        self.decision.trailing_preferred_stretch_natural_width = value;
        self
    }
    pub fn trailing_preferred_stretch_target_width(mut self, value: f32) -> Self {
        self.decision.trailing_preferred_stretch_target_width = value;
        self
    }
    pub fn trailing_preferred_stretch_capacity(mut self, value: f32) -> Self {
        self.decision.trailing_preferred_stretch_capacity = value;
        self
    }
    pub fn trailing_prevents_line_break(mut self, value: bool) -> Self {
        self.decision.trailing_prevents_line_break = value;
        self
    }
    pub fn trailing_shrink_capacity(mut self, value: f32) -> Self {
        self.decision.trailing_shrink_capacity = value;
        self
    }
    pub fn trailing_line_end_discardable_advance(mut self, value: f32) -> Self {
        self.decision.trailing_line_end_discardable_advance = value;
        self
    }
    pub fn reason(mut self, value: &'static str) -> Self {
        self.decision.reason = value;
        self
    }
    pub fn build(self) -> InlineObjectDecisionInfo {
        self.decision
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ZeroWidthBreakDecisionInfo {
    pub range: TextRange,
    pub source_text: Text,
    pub cluster_index: i32,
    /// 内置常量标签。
    pub reason: &'static str,
}
impl ZeroWidthBreakDecisionInfo {
    pub fn new(range: TextRange, source_text: Text, cluster_index: i32) -> Self {
        Self {
            range,
            source_text,
            cluster_index,
            reason: "ZeroWidthSpaceSoftBreakNoShape",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MandatoryBreakDecisionInfo {
    pub range: TextRange,
    pub source_text: Text,
    pub break_after_cluster_index: i32,
    /// 内置常量标签。
    pub reason: &'static str,
}

/// 行数或高度截断：`line_decisions` 记录全部 `laid_out_lines` 行，结果只输出前 `visible_lines` 行。
/// `reason` 区分 `MaxLinesLineTruncation`、`MaxHeightLineTruncation` 和 `MaxLinesAndHeightLineTruncation`。
#[derive(Clone, Debug, PartialEq)]
pub struct MaxLinesDecisionInfo {
    pub laid_out_lines: i32,
    pub visible_lines: i32,
    /// 内置常量标签。
    pub reason: &'static str,
}
impl MaxLinesDecisionInfo {
    pub fn new(laid_out_lines: i32, visible_lines: i32) -> Self {
        Self {
            laid_out_lines,
            visible_lines,
            reason: "MaxLinesLineTruncation",
        }
    }
}

/// 段首缩进的解析方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstLineIndentSource {
    /// `first_line_indent` 显式覆盖。
    Explicit,
    /// 按 `measure_em` 字数自适应的缩进。
    MeasureAdaptiveFirstLineIndent,
}

impl FirstLineIndentSource {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::Explicit => "Explicit",
            Self::MeasureAdaptiveFirstLineIndent => "MeasureAdaptiveFirstLineIndent",
        }
    }
}

/// 段首缩进的解析：`source` 记录缩进从何而来；`resolved_em` 是最终缩进字数。
#[derive(Clone, Debug, PartialEq)]
pub struct FirstLineIndentDecisionInfo {
    pub source: FirstLineIndentSource,
    pub measure_em: f32,
    pub threshold_em: f32,
    pub resolved_em: f32,
}

/// `LineLengthGridQuantization`（grid-first，ADR 0007/0028）：container `container_width` 如何向下取整为
/// `font_size` 的 `cells`（字）整数倍以得到 layout measure，以及 leftover `slack` 如何按 `body_alignment`
/// 将整个正文置于 container 内（`body_offset`）。`enabled = false` 记录 bypass（measure == container，offset 0）。
#[derive(Clone, Debug, PartialEq)]
pub struct LineLengthGridDecisionInfo {
    pub enabled: bool,
    pub container_width: f32,
    pub font_size: f32,
    pub cells: i32,
    pub measure: f32,
    pub slack: f32,
    pub body_alignment: LastLineAlignment,
    pub body_offset: f32,
    /// 内置常量标签。
    pub reason: &'static str,
}

/// 禁则档与悬挂风格的解析方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KinsokuPolicySource {
    /// 由 profile 固定，无自适应。
    Fixed,
    /// 按 measure 的字数自适应选择。
    MeasureAdaptiveKinsoku,
}

/// 段落解析出的 kinsoku level + hanging style 及其原因（`MeasureAdaptiveKinsoku` 按 measure 的字数决策；
/// `Fixed` 将其固定）。
#[derive(Clone, Debug, PartialEq)]
pub struct KinsokuDecisionInfo {
    pub measure_em: f32,
    pub level: KinsokuLevel,
    pub hanging: HangingPunctuationStyle,
    /// 该档位与悬挂风格由谁选定。
    pub source: KinsokuPolicySource,
    /// `MeasureAdaptiveKinsoku` 时参与决策的 measure 字数；`Fixed` 时为 `None`。
    pub adaptive_measure_cells: Option<i32>,
}

/// 被禁止落在行首还是行尾。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KinsokuForbiddenPosition {
    LineStart,
    LineEnd,
}

impl KinsokuForbiddenPosition {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::LineStart => "LineStart",
            Self::LineEnd => "LineEnd",
        }
    }
}

/// `Uax14WesternPunctuationBoundary` 为开始侧补充的规则。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uax14BoundaryRule {
    /// 成对引号的闭合侧。
    PairedClosingQuote,
    /// 成对引号的开启侧。
    PairedOpeningQuote,
    /// UAX #14 的 LB19（引号）。
    Lb19,
    TerminalOpening,
    /// UAX #14 的 LB14（开括号后不断行）。
    Lb14,
    /// UAX #14 的 LB13（闭括号、感叹号前不断行，含普通标点）。
    Lb13,
    /// UAX #14 的 LB15d（数字内分隔符）。
    Lb15d,
}

impl Uax14BoundaryRule {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::PairedClosingQuote => "PairedClosingQuote",
            Self::PairedOpeningQuote => "PairedOpeningQuote",
            Self::Lb19 => "LB19",
            Self::TerminalOpening => "TerminalOpening",
            Self::Lb14 => "LB14",
            Self::Lb13 => "LB13",
            Self::Lb15d => "LB15d",
        }
    }
}

/// 把 cluster 加入已解析 kinsoku set 的 source-context 规则。
///
/// 三种来源互不相同：直接接触的 ASCII point mark、跨 separator space 附着到 inline object 的 mark、
/// 以及 UAX #14 西文标点边界。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextualKinsokuRule {
    /// 直接接触的 ASCII `, . : ; ! ?`。
    AttachedAsciiPointMarkKinsoku,
    /// inline object 后直接接触的附着 mark。
    InlineObjectAttachedKinsoku,
    /// 跨已折叠的 separator space 附着到 inline object 的 mark。
    InlineObjectAttachedKinsokuAcrossCollapsedSeparatorSpace,
    /// UAX #14 西文标点边界补充的规则。
    Uax14WesternPunctuationBoundary(Uax14BoundaryRule),
}

impl ContextualKinsokuRule {
    /// dump 使用的原有文本。
    pub fn name(self) -> String {
        match self {
            Self::AttachedAsciiPointMarkKinsoku => "AttachedAsciiPointMarkKinsoku".to_owned(),
            Self::InlineObjectAttachedKinsoku => "InlineObjectAttachedKinsoku".to_owned(),
            Self::InlineObjectAttachedKinsokuAcrossCollapsedSeparatorSpace => {
                "InlineObjectAttachedKinsokuAcrossCollapsedSeparatorSpace".to_owned()
            }
            Self::Uax14WesternPunctuationBoundary(rule) => {
                format!("Uax14WesternPunctuationBoundary:{}", rule.name())
            }
        }
    }
    /// 该规则是否来自直接接触的 ASCII point mark。
    pub fn is_attached_ascii_point_mark(self) -> bool {
        matches!(self, Self::AttachedAsciiPointMarkKinsoku)
    }
}

/// 该 cluster 自身超出 measure 时采用的具名 last-resort geometry。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpossibleMeasureFallback {
    /// ASCII point mark 走 hang。
    AttachedAsciiPointMarkImpossibleMeasureHang,
    /// 附着到 inline object 的 mark 走 hang。
    InlineObjectAttachedMarkImpossibleMeasureHang,
}

impl ImpossibleMeasureFallback {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::AttachedAsciiPointMarkImpossibleMeasureHang => {
                "AttachedAsciiPointMarkImpossibleMeasureHang"
            }
            Self::InlineObjectAttachedMarkImpossibleMeasureHang => {
                "InlineObjectAttachedMarkImpossibleMeasureHang"
            }
        }
    }
}

/// 不改变 font role 或 punctuation geometry 的 source-context rule：它将 cluster 加入已解析的 kinsoku set。
///
/// 这与记录 paragraph profile level 的 `KinsokuDecisionInfo` 不同。例如 ASCII comma 可保持 Latin face 和
/// natural proportional advance，但 Chinese context 仍令其成为 line-start nonstarter。
#[derive(Clone, Debug, PartialEq)]
pub struct ContextualKinsokuDecisionInfo {
    pub range: TextRange,
    pub source_text: Text,
    pub cluster_index: i32,
    pub forbidden_position: KinsokuForbiddenPosition,
    pub reason: ContextualKinsokuRule,
    /// 只有实际为此 cluster 选择该 fallback 时才存在的具名 last-resort geometry。
    pub impossible_measure_fallback: Option<ImpossibleMeasureFallback>,
}
impl ContextualKinsokuDecisionInfo {
    pub fn new(
        range: TextRange,
        source_text: Text,
        cluster_index: i32,
        forbidden_position: KinsokuForbiddenPosition,
        reason: ContextualKinsokuRule,
    ) -> Self {
        Self {
            range,
            source_text,
            cluster_index,
            forbidden_position,
            reason,
            impossible_measure_fallback: None,
        }
    }
    pub fn with_impossible_measure_fallback(
        range: TextRange,
        source_text: Text,
        cluster_index: i32,
        forbidden_position: KinsokuForbiddenPosition,
        reason: ContextualKinsokuRule,
        impossible_measure_fallback: Option<ImpossibleMeasureFallback>,
    ) -> Self {
        Self {
            range,
            source_text,
            cluster_index,
            forbidden_position,
            reason,
            impossible_measure_fallback,
        }
    }
}

/// 跨 author-written separator space 附着到 inline object 的 point mark。
///
/// source space 保留给 copy 与 accessibility，而其 layout advance 被折叠，使 mark 视觉上附着。`protected_range`
/// 内每个 boundary 同时对 line breaking 与 justification 关闭。
#[derive(Clone, Debug, PartialEq)]
pub struct InlineObjectPunctuationAttachmentDecisionInfo {
    pub object_range: TextRange,
    pub separator_range: TextRange,
    pub punctuation_range: TextRange,
    pub punctuation_text: Text,
    pub protected_range: TextRange,
    pub collapsed_advance: f32,
    /// 内置常量标签。
    pub reason: &'static str,
}
impl InlineObjectPunctuationAttachmentDecisionInfo {
    pub fn new(
        object_range: TextRange,
        separator_range: TextRange,
        punctuation_range: TextRange,
        punctuation_text: Text,
        protected_range: TextRange,
        collapsed_advance: f32,
    ) -> Self {
        Self {
            object_range,
            separator_range,
            punctuation_range,
            punctuation_text,
            protected_range,
            collapsed_advance,
            reason: "InlineObjectPunctuationSeparatorSpaceCollapse",
        }
    }
}

/// 行高的确定方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineSpacingReason {
    /// 作者显式声明的 line height。
    ExplicitLineHeight,
    /// 行间标记（着重号、示亡号等）的 floor 生效。
    InterlinearMarkLineSpacingFloor,
    /// 未声明的 CJK 正文默认值。
    CjkBodyLineHeightDefault,
}

impl LineSpacingReason {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::ExplicitLineHeight => "ExplicitLineHeight",
            Self::InterlinearMarkLineSpacingFloor => "InterlinearMarkLineSpacingFloor",
            Self::CjkBodyLineHeightDefault => "CjkBodyLineHeightDefault",
        }
    }
}

/// `InterlinearMarkLineSpacingFloor`（CLREQ 5.6.1.1）：存在行间标记（着重号、示亡号等）时，行距不得低于
/// font size 的 1/2，以免紧缩 line height 使 mark 与下一行碰撞。paragraph 带此类 mark 时均记录；
/// `floor_applied` 说明 floor 是否实际增大（auto）或钳制（explicit）line height。
/// （CLREQ 双面装 5/8 floor 是 print-only——screen 没有透印类比——将随 print backend 返回。）
#[derive(Clone, Debug, PartialEq)]
pub struct LineSpacingDecisionInfo {
    pub natural_height: f32,
    pub requested_line_height: Option<f32>,
    pub resolved_height: f32,
    pub spacing_floor: f32,
    pub floor_applied: bool,
    pub reason: LineSpacingReason,
}

/// ruby 是否改变了 line box。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RubyLineHeightReason {
    /// 行间空间不足以容纳 ruby，按 `mode` 扩张。
    ConditionalRubyLineHeight,
    /// 既有行间空间已容纳 ruby。
    ExistingInterlineSpaceFitsRuby,
}

impl RubyLineHeightReason {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::ConditionalRubyLineHeight => "ConditionalRubyLineHeight",
            Self::ExistingInterlineSpaceFitsRuby => "ExistingInterlineSpaceFitsRuby",
        }
    }
}

/// `ConditionalRubyLineHeight`：pinyin ruby 先消耗 `available_interline_space`。只有超出的 `line_extras`
/// 按 `mode` 改变 line box；既有 line height 容纳时 `expanded_line_indices` 为空。
#[derive(Clone, Debug, PartialEq)]
pub struct RubyLineHeightDecisionInfo {
    pub mode: RubyLineHeightMode,
    pub base_line_height: f32,
    pub base_face_height: f32,
    pub ruby_extent: f32,
    pub available_interline_space: f32,
    pub max_extra: f32,
    pub line_extras: Vec<f32>,
    pub expanded_line_indices: Vec<i32>,
    pub reason: RubyLineHeightReason,
}

/// inline object 是否改变了 line box。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineObjectLineHeightReason {
    /// 既有行间空间已容纳 inline object。
    ExistingInterlineSpaceFitsInlineObjects,
    /// inline object 的 ink 与行间空间碰撞，需要扩张。
    InlineObjectInterlineCollision,
}

impl InlineObjectLineHeightReason {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::ExistingInterlineSpaceFitsInlineObjects => {
                "ExistingInterlineSpaceFitsInlineObjects"
            }
            Self::InlineObjectInterlineCollision => "InlineObjectInterlineCollision",
        }
    }
}

/// `InlineObjectInterlineCollision`：baseline-aligned inline object 可先使用 paragraph 既有 inter-line space，
/// 再改变 baseline grid，同时当 object ink 超出 base text face 时仍保留 `minimum_clearance`。`line_extras`
/// 仅记录 object 在每行之前强制增加的额外空间（index 0 为 paragraph-top containment）；
/// `boundary_shifts_after` 记录相邻 line box 间已存在空间的再分配，不改变 baseline distance。
#[derive(Clone, Debug, PartialEq)]
pub struct InlineObjectLineHeightDecisionInfo {
    pub base_line_height: f32,
    pub base_face_ascent: f32,
    pub base_face_descent: f32,
    pub available_interline_space: f32,
    pub minimum_clearance: f32,
    pub line_ascents: Vec<f32>,
    pub line_descents: Vec<f32>,
    pub line_extras: Vec<f32>,
    pub boundary_shifts_after: Vec<f32>,
    pub trailing_extra: f32,
    pub expanded_line_indices: Vec<i32>,
    pub reason: InlineObjectLineHeightReason,
}

/// 行间注 geometry（ruby，ADR 0032）：annotation `text` 位于 line `line_index` 上 `base_range` 的上方。
/// `center_x` 是 base range 的 horizontal centre（注文以其居中，CLREQ“横排注音注文整体水平向基字居中”）；
/// `baseline_y` 是 annotated base face 上方的 ruby text baseline。ruby 先占用既有 inter-line area，
/// 只有 deficit 按 `ParagraphStyle.ruby_line_height_mode` 扩张 line box。`font_size` 是 ruby size（≤ base），
/// `width` 是其自身 font 中测量的注文宽度。`overhang` > 0 表示注文宽于 base content，在应用 minimum-gap
/// avoidance 前向两侧悬出。
#[derive(Clone, Debug, PartialEq)]
pub struct RubyGeometry {
    pub base_range: TextRange,
    pub text: Text,
    pub line_index: i32,
    pub center_x: f32,
    pub baseline_y: f32,
    pub font_size: f32,
    /// `baseline_y` 上方声明的 Latin font ascent，供 overflow 与 diagnostics 使用。
    pub ascent: f32,
    /// `baseline_y` 下方声明的 Latin font descent，供 overflow 与 diagnostics 使用。
    pub descent: f32,
    pub width: f32,
    pub overhang: f32,
    /// 注文专用字体（family 名优先列表）；空 = renderer 默认。
    pub font_families: Vec<String>,
    /// 注文字重：小字号下注文比基文重 100（OpenType weight），以保清晰。
    pub font_weight: i32,
    /// 本次注文 shaping 实际使用的 BCP-47 language。
    pub locale: String,
    /// 在 `center_x - width/2, baseline_y` 绘制的 shape-once annotation glyph。
    pub glyphs: Vec<Glyph>,
}
impl RubyGeometry {
    pub fn builder(
        base_range: TextRange,
        text: Text,
        line_index: i32,
        center_x: f32,
        baseline_y: f32,
        font_size: f32,
        overhang: f32,
    ) -> RubyDecisionInfoBuilder {
        RubyDecisionInfoBuilder {
            decision: Self {
                base_range,
                text,
                line_index,
                center_x,
                baseline_y,
                font_size,
                ascent: 0.0,
                descent: 0.0,
                width: 0.0,
                overhang,
                font_families: Vec::new(),
                font_weight: 400,
                locale: "zh-Hans".to_owned(),
                glyphs: Vec::new(),
            },
        }
    }
}
pub struct RubyDecisionInfoBuilder {
    decision: RubyGeometry,
}
impl RubyDecisionInfoBuilder {
    pub fn ascent(mut self, value: f32) -> Self {
        self.decision.ascent = value;
        self
    }
    pub fn descent(mut self, value: f32) -> Self {
        self.decision.descent = value;
        self
    }
    pub fn width(mut self, value: f32) -> Self {
        self.decision.width = value;
        self
    }
    pub fn font_families(mut self, value: Vec<String>) -> Self {
        self.decision.font_families = value;
        self
    }
    pub fn font_weight(mut self, value: i32) -> Self {
        self.decision.font_weight = value;
        self
    }
    pub fn locale(mut self, value: String) -> Self {
        self.decision.locale = value;
        self
    }
    pub fn glyphs(mut self, value: Vec<Glyph>) -> Self {
        self.decision.glyphs = value;
        self
    }
    pub fn build(self) -> RubyGeometry {
        self.decision
    }
}

/// 注音 geometry（ADR 0033）：line `line_index` 上 `base_range` 右侧区域内的 ㄅㄆㄇ symbol + 调号。
/// 每个 `placement` 是一个 glyph + box（absolute px）+ role。symbol 使用 9×9 slot size；普通 tone mark
/// 使用 5×5 slot size，不按 glyph ink 重新缩放。
#[derive(Clone, Debug, PartialEq)]
pub struct BopomofoGeometry {
    pub base_range: TextRange,
    pub text: Text,
    pub line_index: i32,
    pub placements: Vec<BopomofoGlyphPlacement>,
    /// 注文 font（必须携带 ㄅㄆㄇ glyph）；空 = renderer 的 CJK default。
    pub font_families: Vec<String>,
    /// 注文字重：比基文重 300（OpenType weight），小字号下保清晰。
    pub font_weight: i32,
    /// 本次注音 shaping 实际使用的 BCP-47 language。
    pub locale: String,
}
impl BopomofoGeometry {
    pub fn new(
        base_range: TextRange,
        text: Text,
        line_index: i32,
        placements: Vec<BopomofoGlyphPlacement>,
    ) -> Self {
        Self {
            base_range,
            text,
            line_index,
            placements,
            font_families: Vec::new(),
            font_weight: 400,
            locale: "zh-Hans".to_owned(),
        }
    }
    pub fn builder(
        base_range: TextRange,
        text: Text,
        line_index: i32,
        placements: Vec<BopomofoGlyphPlacement>,
    ) -> BopomofoDecisionInfoBuilder {
        BopomofoDecisionInfoBuilder {
            decision: Self::new(base_range, text, line_index, placements),
        }
    }
}
pub struct BopomofoDecisionInfoBuilder {
    decision: BopomofoGeometry,
}
impl BopomofoDecisionInfoBuilder {
    pub fn font_families(mut self, value: Vec<String>) -> Self {
        self.decision.font_families = value;
        self
    }
    pub fn font_weight(mut self, value: i32) -> Self {
        self.decision.font_weight = value;
        self
    }
    pub fn locale(mut self, value: String) -> Self {
        self.decision.locale = value;
        self
    }
    pub fn build(self) -> BopomofoGeometry {
        self.decision
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BopomofoGlyphPlacement {
    pub text: Text,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub role: BopomofoGlyphRole,
    /// 在 declared annotation size 且 `vert` substitution 后的最终 shape-once glyph。
    pub glyphs: Vec<Glyph>,
    pub draw_x: f32,
    pub baseline_y: f32,
    pub font_size: f32,
}
impl BopomofoGlyphPlacement {
    pub fn new(
        text: Text,
        left: f32,
        top: f32,
        width: f32,
        height: f32,
        role: BopomofoGlyphRole,
    ) -> Self {
        Self {
            text,
            left,
            top,
            width,
            height,
            role,
            glyphs: Vec::new(),
            draw_x: left,
            baseline_y: top + height,
            font_size: height,
        }
    }
    pub fn builder(
        text: Text,
        left: f32,
        top: f32,
        width: f32,
        height: f32,
        role: BopomofoGlyphRole,
    ) -> BopomofoGlyphPlacementBuilder {
        BopomofoGlyphPlacementBuilder {
            placement: Self::new(text, left, top, width, height, role),
        }
    }
}
pub struct BopomofoGlyphPlacementBuilder {
    placement: BopomofoGlyphPlacement,
}
impl BopomofoGlyphPlacementBuilder {
    pub fn glyphs(mut self, value: Vec<Glyph>) -> Self {
        self.placement.glyphs = value;
        self
    }
    pub fn draw_x(mut self, value: f32) -> Self {
        self.placement.draw_x = value;
        self
    }
    pub fn baseline_y(mut self, value: f32) -> Self {
        self.placement.baseline_y = value;
        self
    }
    pub fn font_size(mut self, value: f32) -> Self {
        self.placement.font_size = value;
        self
    }
    pub fn build(self) -> BopomofoGlyphPlacement {
        self.placement
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BopomofoGlyphRole {
    /// ㄅㄆㄇ——以 box font size（字身框）填充 9×9 box。
    Symbol,
    /// 平上去/入声调号——与注音字号相同；5×5 slot 定位 ink 但绝不改变 size。
    Tone,
    /// 轻声 ˙——其 vert-alt 已验证为 FULL-WIDTH。以 box-WIDTH font size（不缩放）绘制，按 vert advance
    /// h-centre，垂直 ink-position 使 dot 落入 box（neutral row）。该 box 是 dot 的 target rect。
    Neutral,
}

/// 行间线与示亡号 segment 的切分原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecorationSegmentReason {
    /// 示亡号 span 在一行内完整放下，不分割。
    MourningSpanKeptUnbroken,
    /// 示亡号 span 被断行切成多行 segment。
    MourningSpanSplitAcrossLines,
    /// 行间线按每个 annotated item 每行一条 segment。
    InterlinearLinePerAnnotatedItem,
}

impl DecorationSegmentReason {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::MourningSpanKeptUnbroken => "MourningSpanKeptUnbroken",
            Self::MourningSpanSplitAcrossLines => "mourning-span-split-across-lines",
            Self::InterlinearLinePerAnnotatedItem => "InterlinearLinePerAnnotatedItem",
        }
    }
}

/// box-style decoration（示亡号，ADR 0018）的逐行矩形 segment。vertical bound 沿真实 baseline 紧贴 CJK
/// character face（字面）——即 line metric 使用的相同 font-declared box（ADR 0002 amendment）。
/// `open_start`/`open_end` 标记从/向另一行延续的 segment，renderer 不绘制该 frame edge。
#[derive(Clone, Debug, PartialEq)]
pub struct DecorationSegmentGeometry {
    pub source_range: TextRange,
    pub kind: DecorationKind,
    /// 生成该几何的 `DecorationSpan` 声明的范围身份；`None` 表示未声明。
    pub id: Option<u32>,
    pub line_index: i32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub open_start: bool,
    pub open_end: bool,
    pub reason: DecorationSegmentReason,
    /// 相邻行间线相向缩短、使两条 mark 可分辨。
    pub adjacent_shortened: bool,
}

/// 着重号是否施加及不施加的原因。
///
/// CLREQ 规定标点从不带着重号；非 Han 文本改用斜体，两者都是有意跳过而非退化。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmphasisDotReason {
    /// 已施加：Han text 上的着重号。
    EmphasisDotOnHanText,
    /// CLREQ：标点不带着重号。
    ClreqNoDotOnPunctuation,
    /// 非 Han 文本改用斜体，不加点。
    NoDotOnNonHan,
}

impl EmphasisDotReason {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::EmphasisDotOnHanText => "EmphasisDotOnHanText",
            Self::ClreqNoDotOnPunctuation => "clreq-no-dot-on-punctuation",
            Self::NoDotOnNonHan => "no-dot-on-non-han",
        }
    }
}

/// 逐 cluster decoration resolution（ADR 0018）。对 `Emphasis`，`applied` cluster 获得一个 dot，其 INK
/// CENTRE 必须落在 layout canvas coordinate 的（`anchor_x`，`anchor_y`）；skipped cluster 记录原因
/// （CLREQ：punctuation 从不带 dot；western text 改用 italic）。
#[derive(Clone, Debug, PartialEq)]
pub struct DecorationDecisionInfo {
    pub cluster_range: TextRange,
    pub source_text: Text,
    pub kind: DecorationKind,
    /// 生成该 decision 的 `DecorationSpan` 声明的范围身份；`None` 表示未声明。
    pub id: Option<u32>,
    pub applied: bool,
    pub reason: EmphasisDotReason,
    pub anchor_x: f32,
    pub anchor_y: f32,
    /// 着重号 dot diameter（px）。renderer 以 engine gap geometry 所用的精确尺寸绘制 filled circle，
    /// 不得再施加第二个 scale factor。non-dot decoration 为 0。
    pub dot_diameter: f32,
}
impl DecorationDecisionInfo {
    pub fn new(
        cluster_range: TextRange,
        source_text: Text,
        kind: DecorationKind,
        id: Option<u32>,
        applied: bool,
        reason: EmphasisDotReason,
    ) -> Self {
        Self {
            cluster_range,
            source_text,
            kind,
            id,
            applied,
            reason,
            anchor_x: 0.0,
            anchor_y: 0.0,
            dot_diameter: 0.0,
        }
    }
    pub fn builder(
        cluster_range: TextRange,
        source_text: Text,
        kind: DecorationKind,
        id: Option<u32>,
        applied: bool,
        reason: EmphasisDotReason,
    ) -> DecorationDecisionInfoBuilder {
        DecorationDecisionInfoBuilder {
            decision: Self::new(cluster_range, source_text, kind, id, applied, reason),
        }
    }
}
pub struct DecorationDecisionInfoBuilder {
    decision: DecorationDecisionInfo,
}
impl DecorationDecisionInfoBuilder {
    pub fn anchor_x(mut self, value: f32) -> Self {
        self.decision.anchor_x = value;
        self
    }
    pub fn anchor_y(mut self, value: f32) -> Self {
        self.decision.anchor_y = value;
        self
    }
    pub fn dot_diameter(mut self, value: f32) -> Self {
        self.decision.dot_diameter = value;
        self
    }
    pub fn build(self) -> DecorationDecisionInfo {
        self.decision
    }
}

/// 行边缘 trim 作用于哪一侧。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEdgeTrimSide {
    Leading,
    Trailing,
    /// 居中锚定标点两侧同时收缩。
    Both,
}

impl LineEdgeTrimSide {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::Leading => "leading",
            Self::Trailing => "trailing",
            Self::Both => "both",
        }
    }
}

/// 行边缘 trim 的规则来源。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEdgeTrimReason {
    /// 行首/行尾 autospace gap 被移除。
    TextAutoSpaceLineEdgeTrim,
    /// attached inline 虚拟边界的 trailing glue 在行尾被消耗。
    AttachedInlineVirtualBoundaryLineEndTrim,
    /// inline object 行尾可丢弃的 glue。
    InlineObjectLineEndDiscardableGlue,
    /// 行首方向标点被削成半宽。
    LineStartHalfWidthPunctuation,
    /// 行尾方向标点被削成半宽。
    LineEndHalfWidthPunctuation,
    /// 居中锤定标点成对压缩。
    LineStartCenteredPunctuationPairedCompression,
    /// 居中锤定标点成对压缩。
    LineEndCenteredPunctuationPairedCompression,
}

impl LineEdgeTrimReason {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::TextAutoSpaceLineEdgeTrim => "TextAutoSpaceLineEdgeTrim",
            Self::AttachedInlineVirtualBoundaryLineEndTrim => {
                "AttachedInlineVirtualBoundaryLineEndTrim"
            }
            Self::InlineObjectLineEndDiscardableGlue => "InlineObjectLineEndDiscardableGlue",
            Self::LineStartHalfWidthPunctuation => "LineStartHalfWidthPunctuation",
            Self::LineEndHalfWidthPunctuation => "LineEndHalfWidthPunctuation",
            Self::LineStartCenteredPunctuationPairedCompression => {
                "LineStartCenteredPunctuationPairedCompression"
            }
            Self::LineEndCenteredPunctuationPairedCompression => {
                "LineEndCenteredPunctuationPairedCompression"
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineEdgeTrimDecisionInfo {
    pub line_range: TextRange,
    pub cluster_range: TextRange,
    pub side: LineEdgeTrimSide,
    pub trim_amount: f32,
    pub consumed_before: f32,
    pub natural_glue: f32,
    pub reason: LineEdgeTrimReason,
}

/// 逐行最终空白几何，源记录与行调整保持独立。
#[derive(Clone, Debug, PartialEq)]
pub struct LineWhiteSpaceDecisionInfo {
    pub line_index: i32,
    pub line_range: TextRange,
    pub adjustment: crate::layout::white_space::LineWhiteSpaceAdjustment,
}

/// autospace 作用在 cluster 的哪一侧。
///
/// 含 `Gap` 三态，不能等同于仅有前后的 `GlueSide`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoSpaceSide {
    Leading,
    Trailing,
    /// 替换一个窄空白字符本身的宽度。
    Gap,
}

/// autospace 决策所依据的边界类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoSpaceBoundaryRole {
    EastAsianSpacingWide,
    InlineBoxNarrow,
    /// 附着在行内对象前方的虚拟 gap。
    InlineAttachmentPrevious,
}

impl AutoSpaceBoundaryRole {
    /// dump 使用的原有文本。
    pub fn name(self) -> &'static str {
        match self {
            Self::EastAsianSpacingWide => "EastAsianSpacing.Wide",
            Self::InlineBoxNarrow => "InlineBox.Narrow",
            Self::InlineAttachmentPrevious => "InlineAttachment.Previous",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutoSpaceDecisionInfo {
    pub cluster_range: TextRange,
    pub side: AutoSpaceSide,
    pub boundary_role: AutoSpaceBoundaryRole,
    pub mode: AutoSpaceMode,
    pub characters_affected: i32,
    pub reduction_per_char: f32,
    pub total_reduction: f32,
    /// 内置常量标签。
    pub reason: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FontDecisionInfo {
    pub range: TextRange,
    pub source_text: Text,
    pub display_text: Text,
    pub role: FontRole,
    pub candidate_key: String,
    pub resolved_face: Option<FontFaceId>,
    /// 内置常量标签。
    pub reason: &'static str,
    /// 替换策略与 rollback 原因的组合。码点标签可由 `source_text`/`display_text` 在 dump 时生成。
    pub substitution_reason: String,
}

/// shaping 的诊断载荷，仅在开启诊断时构造。
#[cfg(feature = "debug-info")]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapingDecisionDebugInfo {
    pub source_text: Text,
    pub display_text: Text,
    pub font_face: Option<FontFaceId>,
    pub glyph_count: i32,
    pub advance: f32,
    pub source: String,
    pub reason: String,
    /// 显式时提供给 shaping engine 的 script 与 language。
    pub script: Option<String>,
    pub language: Option<String>,
    /// 具名 glyph-selection strategy，例如 `PairedEmDash`。
    pub strategy: Option<String>,
    /// OpenType feature decision 的 evidence，而不只是 requested tag。
    pub feature_evidence: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapingDecisionInfo {
    pub range: TextRange,
    /// shaper 未返回 ink bound 的 `glyph_count` glyph 数。非零值将下游的 `MissingInkBoundsFallback`
    /// heuristic 送入——punctuation geometry 退化为仅 shaped-advance。
    pub glyphs_without_ink_bounds: i32,
    /// 解析为 font `.notdef` glyph 的 `glyph_count` glyph 数。CLREQ-substituted cluster 上的非零值触发
    /// `SubstitutionRollbackOnMissingGlyph`：engine 改以 source text shape 而非显示 tofu（例如 `⸺` 在
    /// PingFang SC / Hiragino / Heiti 中不存在）。
    pub missing_glyphs: i32,
    /// frontend 必须保持 source content native 的具名原因。
    pub capability_issue: Option<String>,
    #[cfg(feature = "debug-info")]
    pub debug: ShapingDecisionDebugInfo,
}
impl ShapingDecisionInfo {
    pub fn builder(range: TextRange) -> ShapingDecisionInfoBuilder {
        ShapingDecisionInfoBuilder {
            range,
            glyphs_without_ink_bounds: 0,
            missing_glyphs: 0,
            capability_issue: None,
            #[cfg(feature = "debug-info")]
            debug: None,
        }
    }
}
pub struct ShapingDecisionInfoBuilder {
    range: TextRange,
    glyphs_without_ink_bounds: i32,
    missing_glyphs: i32,
    capability_issue: Option<String>,
    // 仅在未提供诊断载荷时构造默认文本，避免先分配再覆盖。
    #[cfg(feature = "debug-info")]
    debug: Option<ShapingDecisionDebugInfo>,
}
impl ShapingDecisionInfoBuilder {
    pub fn glyphs_without_ink_bounds(mut self, value: i32) -> Self {
        self.glyphs_without_ink_bounds = value;
        self
    }
    pub fn missing_glyphs(mut self, value: i32) -> Self {
        self.missing_glyphs = value;
        self
    }
    #[cfg(feature = "debug-info")]
    pub fn debug_info(mut self, value: ShapingDecisionDebugInfo) -> Self {
        self.debug = Some(value);
        self
    }
    pub fn capability_issue(mut self, value: Option<String>) -> Self {
        self.capability_issue = value;
        self
    }
    pub fn build(self) -> ShapingDecisionInfo {
        ShapingDecisionInfo {
            range: self.range,
            glyphs_without_ink_bounds: self.glyphs_without_ink_bounds,
            missing_glyphs: self.missing_glyphs,
            capability_issue: self.capability_issue,
            #[cfg(feature = "debug-info")]
            debug: self.debug.unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetricDecisionInfo {
    pub range: TextRange,
    pub source_text: Text,
    pub role: FontRole,
    pub font_face: FontFaceId,
    pub raw_ascent: f32,
    pub raw_descent: f32,
    pub raw_leading: f32,
    pub raw_source: FontMetricSource,
    pub layout_ascent: f32,
    pub layout_descent: f32,
    pub baseline_class: BaselineClass,
    pub metric_box: MetricBox,
    pub layout_source: FontMetricSource,
    /// 规范化分支的具名原因。来源是可替换的 `FontMetricsNormalizer`，因此保留文本而不封闭成枚举。
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PunctuationDecisionInfo {
    pub range: TextRange,
    pub ch: char,
    pub punctuation_class: PunctuationClass,
    pub advance: f32,
    pub body_width: f32,
    pub leading_glue_natural: f32,
    pub trailing_glue_natural: f32,
    pub anchor: PunctuationAnchor,
    pub ink_bounds: Option<Rect>,
    pub geometry_source: PunctuationGeometrySource,
    /// `geometry_source` 是否再叠加了固定半宽修饰。
    pub geometry_forced_half_width: bool,
    pub policy_body_floor: f32,
    pub ink_width: Option<f32>,
    pub ink_center: Option<f32>,
    /// 所有可移除 sidebearing 被消耗后允许的最小 body left。
    pub ink_containment_body_floor: Option<f32>,
    /// `InkContainmentBodyFloor` 降低 mark 的 compressible glue 时为 true。
    pub ink_containment_applied: bool,
    /// shaping 运行但 ink bound 不能归于该 punctuation character 时的 `MissingInkBoundsFallback` reason code；
    /// bound 存在，或完全不存在 shaping information（pure policy path）时为 None。missing bound 禁用
    /// `InkContainmentBodyFloor`；profile/halt geometry 仍是具名 fallback。
    pub ink_bounds_fallback: Option<String>,
    /// `FontHalt*` geometry 所用的 font-measured `halt` advance；None = ink/policy path。
    pub halt_advance: Option<f32>,
    /// default ink 阻止忠实重放 measured halt trim 时的 warning。
    pub halt_validation: Option<String>,
    /// shaped glyph 窄于 CLREQ box 时添加的 layout advance。
    pub advance_expansion: f32,
    /// synthesized full-width cell 内 underwidth font-owned glyph box 的 placement。
    pub glyph_inline_shift: f32,
    /// 具名 placement heuristic；不需要 glyph shift 时为 None。
    pub glyph_placement_reason: Option<String>,
    pub leading_glue_initially_consumed: f32,
    pub trailing_glue_initially_consumed: f32,
}
impl PunctuationDecisionInfo {
    #[allow(clippy::too_many_arguments)]
    pub fn builder(
        range: TextRange,
        ch: char,
        punctuation_class: PunctuationClass,
        advance: f32,
        body_width: f32,
        leading_glue_natural: f32,
        trailing_glue_natural: f32,
        anchor: PunctuationAnchor,
    ) -> PunctuationDecisionInfoBuilder {
        PunctuationDecisionInfoBuilder {
            decision: Self {
                range,
                ch,
                punctuation_class,
                advance,
                body_width,
                leading_glue_natural,
                trailing_glue_natural,
                anchor,
                ink_bounds: None,
                geometry_source: PunctuationGeometrySource::PolicyDerived,
                geometry_forced_half_width: false,
                policy_body_floor: body_width,
                ink_width: None,
                ink_center: None,
                ink_containment_body_floor: None,
                ink_containment_applied: false,
                ink_bounds_fallback: None,
                halt_advance: None,
                halt_validation: None,
                advance_expansion: 0.0,
                glyph_inline_shift: 0.0,
                glyph_placement_reason: None,
                leading_glue_initially_consumed: 0.0,
                trailing_glue_initially_consumed: 0.0,
            },
        }
    }
}
pub struct PunctuationDecisionInfoBuilder {
    decision: PunctuationDecisionInfo,
}
impl PunctuationDecisionInfoBuilder {
    pub fn ink_bounds(mut self, value: Option<Rect>) -> Self {
        self.decision.ink_bounds = value;
        self
    }
    pub fn geometry_source(mut self, value: PunctuationGeometrySource) -> Self {
        self.decision.geometry_source = value;
        self
    }
    pub fn geometry_forced_half_width(mut self, value: bool) -> Self {
        self.decision.geometry_forced_half_width = value;
        self
    }
    pub fn policy_body_floor(mut self, value: f32) -> Self {
        self.decision.policy_body_floor = value;
        self
    }
    pub fn ink_width(mut self, value: Option<f32>) -> Self {
        self.decision.ink_width = value;
        self
    }
    pub fn ink_center(mut self, value: Option<f32>) -> Self {
        self.decision.ink_center = value;
        self
    }
    pub fn ink_containment_body_floor(mut self, value: Option<f32>) -> Self {
        self.decision.ink_containment_body_floor = value;
        self
    }
    pub fn ink_containment_applied(mut self, value: bool) -> Self {
        self.decision.ink_containment_applied = value;
        self
    }
    pub fn ink_bounds_fallback(mut self, value: Option<String>) -> Self {
        self.decision.ink_bounds_fallback = value;
        self
    }
    pub fn halt_advance(mut self, value: Option<f32>) -> Self {
        self.decision.halt_advance = value;
        self
    }
    pub fn halt_validation(mut self, value: Option<String>) -> Self {
        self.decision.halt_validation = value;
        self
    }
    pub fn advance_expansion(mut self, value: f32) -> Self {
        self.decision.advance_expansion = value;
        self
    }
    pub fn glyph_inline_shift(mut self, value: f32) -> Self {
        self.decision.glyph_inline_shift = value;
        self
    }
    pub fn glyph_placement_reason(mut self, value: Option<String>) -> Self {
        self.decision.glyph_placement_reason = value;
        self
    }
    pub fn leading_glue_initially_consumed(mut self, value: f32) -> Self {
        self.decision.leading_glue_initially_consumed = value;
        self
    }
    pub fn trailing_glue_initially_consumed(mut self, value: f32) -> Self {
        self.decision.trailing_glue_initially_consumed = value;
        self
    }
    pub fn build(self) -> PunctuationDecisionInfo {
        self.decision
    }
}

/// cluster 几何的诊断载荷，仅在开启诊断时构造。
#[cfg(feature = "debug-info")]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClusterGeometryDebugInfo {
    pub source_text: Text,
    pub display_text: Text,
    /// `glyph_inline_shift` 的具名来源；未施加 shift 时为 None。
    pub glyph_placement_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClusterGeometryDecisionInfo {
    pub range: TextRange,
    pub base_advance: f32,
    pub body_width: f32,
    pub leading_glue_natural: f32,
    pub leading_glue_consumed: f32,
    pub trailing_glue_natural: f32,
    pub trailing_glue_consumed: f32,
    pub justification_delta: f32,
    /// ruby/注音 avoidance 增加的结构性 advance。selection geometry 可将其重分配给 owning annotation projection，
    /// 而不盲目赋给前一 cluster trailing box。
    pub ruby_spread: f32,
    /// 应用于此 cluster 的、由 layout 拥有的 glyph-origin shift。
    pub glyph_inline_shift: f32,
    pub resolved_advance: f32,
    /// 产生该记录的组件名称（内置常量）。
    pub source: &'static str,
    /// 该 cluster 的几何证据来源。
    pub reason: PunctuationGeometrySource,
    #[cfg(feature = "debug-info")]
    pub debug: ClusterGeometryDebugInfo,
}
impl ClusterGeometryDecisionInfo {
    #[allow(clippy::too_many_arguments)]
    pub fn builder(
        range: TextRange,
        base_advance: f32,
        body_width: f32,
        leading_glue_natural: f32,
        leading_glue_consumed: f32,
        trailing_glue_natural: f32,
        trailing_glue_consumed: f32,
        justification_delta: f32,
        resolved_advance: f32,
        source: &'static str,
        reason: PunctuationGeometrySource,
    ) -> ClusterGeometryDecisionInfoBuilder {
        ClusterGeometryDecisionInfoBuilder {
            range,
            base_advance,
            body_width,
            leading_glue_natural,
            leading_glue_consumed,
            trailing_glue_natural,
            trailing_glue_consumed,
            justification_delta,
            ruby_spread: 0.0,
            glyph_inline_shift: 0.0,
            resolved_advance,
            source,
            reason,
            #[cfg(feature = "debug-info")]
            debug: None,
        }
    }
}
pub struct ClusterGeometryDecisionInfoBuilder {
    range: TextRange,
    base_advance: f32,
    body_width: f32,
    leading_glue_natural: f32,
    leading_glue_consumed: f32,
    trailing_glue_natural: f32,
    trailing_glue_consumed: f32,
    justification_delta: f32,
    ruby_spread: f32,
    glyph_inline_shift: f32,
    resolved_advance: f32,
    source: &'static str,
    reason: PunctuationGeometrySource,
    // 仅在未提供诊断载荷时构造默认文本，避免先分配再覆盖。
    #[cfg(feature = "debug-info")]
    debug: Option<ClusterGeometryDebugInfo>,
}
impl ClusterGeometryDecisionInfoBuilder {
    pub fn ruby_spread(mut self, value: f32) -> Self {
        self.ruby_spread = value;
        self
    }
    pub fn glyph_inline_shift(mut self, value: f32) -> Self {
        self.glyph_inline_shift = value;
        self
    }
    #[cfg(feature = "debug-info")]
    pub fn debug_info(mut self, value: ClusterGeometryDebugInfo) -> Self {
        self.debug = Some(value);
        self
    }
    pub fn build(self) -> ClusterGeometryDecisionInfo {
        ClusterGeometryDecisionInfo {
            range: self.range,
            base_advance: self.base_advance,
            body_width: self.body_width,
            leading_glue_natural: self.leading_glue_natural,
            leading_glue_consumed: self.leading_glue_consumed,
            trailing_glue_natural: self.trailing_glue_natural,
            trailing_glue_consumed: self.trailing_glue_consumed,
            justification_delta: self.justification_delta,
            ruby_spread: self.ruby_spread,
            glyph_inline_shift: self.glyph_inline_shift,
            resolved_advance: self.resolved_advance,
            source: self.source,
            reason: self.reason,
            #[cfg(feature = "debug-info")]
            debug: self.debug.unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpacingDecisionInfo {
    pub range: TextRange,
    pub left_char: char,
    pub right_char: char,
    pub natural_inner_glue: f32,
    pub adjusted_inner_glue: f32,
    pub reduction: f32,
    pub reduction_target_range: TextRange,
    pub reason: SpacingReason,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoleOverrideInfo {
    pub range: TextRange,
    pub source_text: Text,
    pub original_role: FontRole,
    pub overridden_role: FontRole,
    /// 解析规则的具名来源；可能来自可扩展 resolver。
    pub source: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineDecisionInfo {
    pub range: TextRange,
    /// 断行器策略名，来自 `LineBreaker::strategy_name()`。
    pub kind: &'static str,
    pub repair: Option<String>,
    pub repair_penalty: i32,
    pub repair_decision: Option<LineRepairDecisionInfo>,
    pub repair_candidates: Vec<LineRepairCandidateInfo>,
    /// 该行选中的 progressive technical break tier；每行至多一个。
    pub technical_break: Option<ProgressiveBreakTier>,
    /// 该行两端对齐未填满时的 fallback 原因；每行至多一个。
    pub justify_fallback: Option<String>,
}
impl LineDecisionInfo {
    pub fn new(range: TextRange, kind: &'static str) -> Self {
        Self {
            range,
            kind,
            repair: None,
            repair_penalty: 0,
            repair_decision: None,
            repair_candidates: Vec::new(),
            technical_break: None,
            justify_fallback: None,
        }
    }
    pub fn builder(range: TextRange, kind: &'static str) -> LineDecisionInfoBuilder {
        LineDecisionInfoBuilder {
            decision: Self::new(range, kind),
        }
    }
}
pub struct LineDecisionInfoBuilder {
    decision: LineDecisionInfo,
}
impl LineDecisionInfoBuilder {
    pub fn repair(mut self, value: Option<String>) -> Self {
        self.decision.repair = value;
        self
    }
    pub fn repair_penalty(mut self, value: i32) -> Self {
        self.decision.repair_penalty = value;
        self
    }
    pub fn repair_decision(mut self, value: Option<LineRepairDecisionInfo>) -> Self {
        self.decision.repair_decision = value;
        self
    }
    pub fn repair_candidates(mut self, value: Vec<LineRepairCandidateInfo>) -> Self {
        self.decision.repair_candidates = value;
        self
    }
    pub fn technical_break(mut self, value: Option<ProgressiveBreakTier>) -> Self {
        self.decision.technical_break = value;
        self
    }
    pub fn justify_fallback(mut self, value: Option<String>) -> Self {
        self.decision.justify_fallback = value;
        self
    }
    pub fn build(self) -> LineDecisionInfo {
        self.decision
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineRepairDecisionInfo {
    pub kind: RepairKind,
    pub reason_code: RepairReasonCode,
    pub offender_range: TextRange,
    pub penalty: i32,
    pub target_cluster_index: Option<i32>,
    pub carried_cluster_index: Option<i32>,
    /// 所有 allocation 的 PushIn total shrink；其他 repair kind 为 0。
    pub shrink: f32,
    /// decision 时 PushIn 的聚合 line-wide capacity。
    pub available_capacity: f32,
    /// CLREQ 推入的逐 cluster PushIn distribution。non-PushIn repair 为空；按 cluster order 列出，
    /// `shrink` value 求和为 `shrink`。
    pub push_in_allocations: Vec<LineRepairAllocationInfo>,
}
impl LineRepairDecisionInfo {
    pub fn new(
        kind: RepairKind,
        reason_code: RepairReasonCode,
        offender_range: TextRange,
        penalty: i32,
    ) -> Self {
        Self {
            kind,
            reason_code,
            offender_range,
            penalty,
            target_cluster_index: None,
            carried_cluster_index: None,
            shrink: 0.0,
            available_capacity: 0.0,
            push_in_allocations: Vec::new(),
        }
    }
    pub fn builder(
        kind: RepairKind,
        reason_code: RepairReasonCode,
        offender_range: TextRange,
        penalty: i32,
    ) -> LineRepairDecisionInfoBuilder {
        LineRepairDecisionInfoBuilder {
            decision: Self::new(kind, reason_code, offender_range, penalty),
        }
    }
}
pub struct LineRepairDecisionInfoBuilder {
    decision: LineRepairDecisionInfo,
}
impl LineRepairDecisionInfoBuilder {
    pub fn target_cluster_index(mut self, value: Option<i32>) -> Self {
        self.decision.target_cluster_index = value;
        self
    }
    pub fn carried_cluster_index(mut self, value: Option<i32>) -> Self {
        self.decision.carried_cluster_index = value;
        self
    }
    pub fn shrink(mut self, value: f32) -> Self {
        self.decision.shrink = value;
        self
    }
    pub fn available_capacity(mut self, value: f32) -> Self {
        self.decision.available_capacity = value;
        self
    }
    pub fn push_in_allocations(mut self, value: Vec<LineRepairAllocationInfo>) -> Self {
        self.decision.push_in_allocations = value;
        self
    }
    pub fn build(self) -> LineRepairDecisionInfo {
        self.decision
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineRepairAllocationInfo {
    pub cluster_range: TextRange,
    pub shrink: f32,
    pub available_capacity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineRepairCandidateInfo {
    pub kind: RepairKind,
    pub reason_code: RepairReasonCode,
    pub offender_range: TextRange,
    pub penalty: i32,
    pub accepted: bool,
    pub rejection_reason: Option<RepairRejection>,
    pub target_cluster_index: Option<i32>,
    pub carried_cluster_index: Option<i32>,
    pub shrink: f32,
    pub required_shrink: f32,
    pub available_capacity: f32,
}
impl LineRepairCandidateInfo {
    pub fn new(
        kind: RepairKind,
        reason_code: RepairReasonCode,
        offender_range: TextRange,
        penalty: i32,
        accepted: bool,
    ) -> Self {
        Self {
            kind,
            reason_code,
            offender_range,
            penalty,
            accepted,
            rejection_reason: None,
            target_cluster_index: None,
            carried_cluster_index: None,
            shrink: 0.0,
            required_shrink: 0.0,
            available_capacity: 0.0,
        }
    }
    pub fn builder(
        kind: RepairKind,
        reason_code: RepairReasonCode,
        offender_range: TextRange,
        penalty: i32,
        accepted: bool,
    ) -> LineRepairCandidateInfoBuilder {
        LineRepairCandidateInfoBuilder {
            candidate: Self::new(kind, reason_code, offender_range, penalty, accepted),
        }
    }
}
pub struct LineRepairCandidateInfoBuilder {
    candidate: LineRepairCandidateInfo,
}
impl LineRepairCandidateInfoBuilder {
    pub fn rejection_reason(mut self, value: Option<RepairRejection>) -> Self {
        self.candidate.rejection_reason = value;
        self
    }
    pub fn target_cluster_index(mut self, value: Option<i32>) -> Self {
        self.candidate.target_cluster_index = value;
        self
    }
    pub fn carried_cluster_index(mut self, value: Option<i32>) -> Self {
        self.candidate.carried_cluster_index = value;
        self
    }
    pub fn shrink(mut self, value: f32) -> Self {
        self.candidate.shrink = value;
        self
    }
    pub fn required_shrink(mut self, value: f32) -> Self {
        self.candidate.required_shrink = value;
        self
    }
    pub fn available_capacity(mut self, value: f32) -> Self {
        self.candidate.available_capacity = value;
        self
    }
    pub fn build(self) -> LineRepairCandidateInfo {
        self.candidate
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct JustificationDecisionInfo {
    pub line_range: TextRange,
    pub deficit_before: f32,
    pub deficit_after: f32,
    pub allocations: Vec<JustificationAllocationInfo>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct JustificationAllocationInfo {
    pub cluster_range: TextRange,
    pub kind: GlueKind,
    pub priority: i32,
    pub delta: f32,
    /// allocation 的原因：调用点显式给出的修饰，或整阶段默认。
    pub reason: JustificationAllocationReason,
}
