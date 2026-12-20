// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/layout/PunctuationGeometryLedger.kt

use super::super::clreq::clreq_profile::PunctuationClass;
use super::super::core::geometry::TextRange;
#[cfg(feature = "debug-info")]
use super::super::core::layout_model::ClusterGeometryDebugInfo;
use super::super::core::layout_model::ClusterGeometryDecisionInfo;
use super::super::core::layout_model::{
    Cluster, GlueSpan, LineEdgeTrimDecisionInfo, LineEdgeTrimReason, LineEdgeTrimSide,
    ResolvedClusterGeometry, SpacingDecisionInfo,
};
use super::super::core::text_model::InlineAttachment;
use super::line_break_planning_stage::ShapedPrep;
use super::punctuation_model::{AttachedInlineBoundaryCase, SpacingReason};
use super::punctuation_model::{
    PunctuationAnchor, PunctuationAtom, PunctuationGeometrySource, PunctuationSpacingAdjustment,
    PunctuationSpacingCompressionResult,
};
use super::unicode_punctuation_boundary_resolver::resolve_attached_inline_virtual_boundaries;
use crate::common::{Arc, HashMap};
#[cfg(feature = "debug-info")]
use alloc::string::String;
use alloc::vec::Vec;

/// 共享自然簇存储：既支持调用方直接传入 `Vec<Cluster>`，也可直接共享 `Arc<ShapedPrep>`，避免整段克隆。
#[derive(Clone)]
enum SharedClusters {
    Owned(Arc<Vec<Cluster>>),
    Shaped(Arc<ShapedPrep>),
}

impl SharedClusters {
    #[inline]
    fn as_slice(&self) -> &[Cluster] {
        match self {
            Self::Owned(clusters) => clusters,
            Self::Shaped(shaped) => &shaped.natural_clusters,
        }
    }

    #[cfg(test)]
    fn ptr_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Owned(a), Self::Owned(b)) => Arc::ptr_eq(a, b),
            (Self::Shaped(a), Self::Shaped(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl core::ops::Deref for SharedClusters {
    type Target = [Cluster];

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

impl PartialEq for SharedClusters {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl core::fmt::Debug for SharedClusters {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.as_slice().fmt(f)
    }
}

type PunctuationBaseState = (
    Arc<HashMap<i32, PunctuationClusterGeometry>>,
    Arc<HashMap<i32, GlueBudget>>,
);

#[derive(Clone, Debug, PartialEq)]
pub struct PunctuationGeometryLedger {
    natural_clusters: SharedClusters,
    geometries: Arc<HashMap<i32, PunctuationClusterGeometry>>,
    budgets: Arc<HashMap<i32, GlueBudget>>,
    justification_delta_by_cluster: HashMap<i32, f32>,
    raw_edge_trim_by_cluster: HashMap<i32, f32>,
    ruby_spread_by_cluster: HashMap<i32, f32>,
    inline_box_advance_by_cluster: HashMap<i32, f32>,
    attached_inline_trailing_glue_by_cluster: HashMap<i32, f32>,
}

impl PunctuationGeometryLedger {
    pub fn from(
        natural_clusters: Vec<Cluster>,
        punctuation_atoms: &[PunctuationAtom],
        spacing_plan: &PunctuationSpacingCompressionResult,
    ) -> Self {
        Self::from_shared(
            SharedClusters::Owned(Arc::new(natural_clusters)),
            punctuation_atoms,
            spacing_plan,
        )
    }

    /// 直接共享 `ShapedPrep` 预构建的标点几何与初始预算，避免每次布局重跑 `build_geometries` 与 `consume_spacing`。
    pub(crate) fn from_shaped_prep(shaped_prep: Arc<ShapedPrep>) -> Self {
        let geometries = shaped_prep.punctuation_geometries.clone();
        let budgets = Arc::clone(&shaped_prep.punctuation_budgets);
        Self {
            natural_clusters: SharedClusters::Shaped(shaped_prep),
            geometries,
            budgets,
            justification_delta_by_cluster: HashMap::new(),
            raw_edge_trim_by_cluster: HashMap::new(),
            ruby_spread_by_cluster: HashMap::new(),
            inline_box_advance_by_cluster: HashMap::new(),
            attached_inline_trailing_glue_by_cluster: HashMap::new(),
        }
    }

    /// 预计算与行宽无关的标点几何表与初始压缩后预算，供 `ShapedPrep` 缓存复用。
    pub(crate) fn build_base_state(
        natural_clusters: &[Cluster],
        punctuation_atoms: &[PunctuationAtom],
        spacing_plan: &PunctuationSpacingCompressionResult,
    ) -> PunctuationBaseState {
        let geometries = build_geometries(natural_clusters, punctuation_atoms);
        let initial_budgets: HashMap<i32, GlueBudget> = geometries
            .iter()
            .map(|(i, g)| {
                (
                    *i,
                    GlueBudget {
                        leading_natural: g.leading_glue_natural,
                        leading_consumed: g.leading_glue_initially_consumed,
                        trailing_natural: g.trailing_glue_natural,
                        trailing_consumed: g.trailing_glue_initially_consumed,
                    },
                )
            })
            .collect();
        let budgets = consume_by_range(
            &initial_budgets,
            natural_clusters,
            &geometries,
            &spacing_plan.adjustments,
        );
        (Arc::new(geometries), Arc::new(budgets))
    }

    fn from_shared(
        natural_clusters: SharedClusters,
        punctuation_atoms: &[PunctuationAtom],
        spacing_plan: &PunctuationSpacingCompressionResult,
    ) -> Self {
        let geometries = build_geometries(&natural_clusters, punctuation_atoms);
        let budgets = geometries
            .iter()
            .map(|(i, g)| {
                (
                    *i,
                    GlueBudget {
                        leading_natural: g.leading_glue_natural,
                        leading_consumed: g.leading_glue_initially_consumed,
                        trailing_natural: g.trailing_glue_natural,
                        trailing_consumed: g.trailing_glue_initially_consumed,
                    },
                )
            })
            .collect();
        Self {
            natural_clusters,
            geometries: Arc::new(geometries),
            budgets: Arc::new(budgets),
            justification_delta_by_cluster: HashMap::new(),
            raw_edge_trim_by_cluster: HashMap::new(),
            ruby_spread_by_cluster: HashMap::new(),
            inline_box_advance_by_cluster: HashMap::new(),
            attached_inline_trailing_glue_by_cluster: HashMap::new(),
        }
        .consume_spacing(spacing_plan)
    }

    /// 原地更新已由同一 `geometries` 解析出的簇的 `advance`，避免再次克隆整段 `Vec<Cluster>`。
    #[cfg(not(feature = "debug-info"))]
    pub(crate) fn update_resolved_advances(&self, clusters: &mut [Cluster]) {
        for (i, (cluster, natural)) in clusters
            .iter_mut()
            .zip(self.natural_clusters.iter())
            .enumerate()
        {
            cluster.advance = self.resolved_advance(i as i32, natural);
        }
    }
    pub fn resolve_clusters(&self) -> Vec<Cluster> {
        let mut out = Vec::new();
        self.resolve_clusters_into(&mut out);
        out
    }

    /// 将基础 cluster 解析结果写入可复用缓冲区，保留容量并清空旧内容。
    pub(crate) fn resolve_clusters_into(&self, out: &mut Vec<Cluster>) {
        out.clear();
        if out.capacity() < self.natural_clusters.len() {
            out.reserve_exact(self.natural_clusters.len() - out.len());
        }
        let has_geometries = !self.geometries.is_empty();
        for (i, c) in self.natural_clusters.iter().enumerate() {
            let resolved = self.resolved_advance(i as i32, c);
            let shift = if has_geometries {
                self.geometries
                    .get(&(i as i32))
                    .map_or(0., |g| g.glyph_inline_shift)
            } else {
                0.
            };
            if resolved == c.advance && shift == 0. {
                out.push(c.clone());
            } else {
                let mut cluster = c.clone();
                cluster.advance = resolved;
                cluster.glyph_inline_shift += shift;
                out.push(cluster);
            }
        }
    }
    pub fn with_inline_box_advances(&self, advance: &HashMap<i32, f32>) -> Self {
        if advance.is_empty() {
            self.clone()
        } else {
            let mut out = self.clone();
            out.inline_box_advance_by_cluster = advance.clone();
            out
        }
    }
    pub(crate) fn apply_inline_box_advances(&mut self, advance: &HashMap<i32, f32>) {
        if !advance.is_empty() {
            self.inline_box_advance_by_cluster = advance.clone();
        }
    }
    pub fn consume_trailing_by_cluster(&self, consumption: &HashMap<i32, f32>) -> Self {
        let mut out = self.clone();
        out.consume_trailing_in_place(consumption);
        out
    }
    pub(crate) fn consume_trailing_in_place(&mut self, consumption: &HashMap<i32, f32>) {
        if consumption.is_empty() {
            return;
        }
        let mut changed = false;
        for (i, &amount) in consumption {
            if amount > 0.
                && let Some(b) = self.budgets.get(i)
                && (b.trailing_consumed + amount).min(b.trailing_natural) != b.trailing_consumed
            {
                changed = true;
                break;
            }
        }
        if !changed {
            return;
        }
        let budgets = Arc::make_mut(&mut self.budgets);
        for (i, &amount) in consumption {
            if amount > 0.
                && let Some(b) = budgets.get_mut(i)
            {
                b.trailing_consumed = (b.trailing_consumed + amount).min(b.trailing_natural);
            }
        }
    }
    pub fn consume_leading_by_cluster(&self, consumption: &HashMap<i32, f32>) -> Self {
        let mut out = self.clone();
        out.consume_leading_in_place(consumption);
        out
    }
    pub(crate) fn consume_leading_in_place(&mut self, consumption: &HashMap<i32, f32>) {
        if consumption.is_empty() {
            return;
        }
        let mut changed = false;
        for (i, &amount) in consumption {
            if amount > 0.
                && let Some(b) = self.budgets.get(i)
                && (b.leading_consumed + amount).min(b.leading_natural) != b.leading_consumed
            {
                changed = true;
                break;
            }
        }
        if !changed {
            return;
        }
        let budgets = Arc::make_mut(&mut self.budgets);
        for (i, &amount) in consumption {
            if amount > 0.
                && let Some(b) = budgets.get_mut(i)
            {
                b.leading_consumed = (b.leading_consumed + amount).min(b.leading_natural);
            }
        }
    }
    pub fn glue_capacities(&self) -> HashMap<i32, GlueCapacity> {
        self.budgets
            .iter()
            .filter_map(|(i, b)| {
                let l = b.leading_remaining();
                let t = b.trailing_remaining();
                (l > 0. || t > 0.).then(|| {
                    (
                        *i,
                        GlueCapacity {
                            leading: l,
                            trailing: t,
                            paired: self.geometries.get(i).and_then(|g| g.anchor)
                                == Some(PunctuationAnchor::Center),
                        },
                    )
                })
            })
            .collect()
    }
    pub fn add_justification_deltas(&self, delta: &HashMap<i32, f32>) -> Self {
        let mut out = self.clone();
        out.apply_justification_deltas(delta);
        out
    }
    pub(crate) fn apply_justification_deltas(&mut self, delta: &HashMap<i32, f32>) {
        if !delta.is_empty() {
            self.justification_delta_by_cluster = delta.clone();
        } else {
            self.justification_delta_by_cluster.clear();
        }
    }
    pub fn with_ruby_spread(&self, spread: &HashMap<i32, f32>) -> Self {
        if spread.is_empty() {
            self.clone()
        } else {
            let mut out = self.clone();
            out.ruby_spread_by_cluster = spread.clone();
            out
        }
    }
    pub(crate) fn apply_ruby_spread(&mut self, spread: &HashMap<i32, f32>) {
        if !spread.is_empty() {
            self.ruby_spread_by_cluster = spread.clone();
        }
    }
    pub fn with_raw_edge_trims(&self, trims: &HashMap<i32, f32>) -> Self {
        if trims.is_empty() {
            return self.clone();
        }
        let mut out = self.clone();
        out.apply_raw_edge_trims(trims);
        out
    }
    pub(crate) fn apply_raw_edge_trims(&mut self, trims: &HashMap<i32, f32>) {
        if trims.is_empty() {
            return;
        }
        for (i, a) in trims {
            *self.raw_edge_trim_by_cluster.entry(*i).or_insert(0.) += a;
        }
    }
    /** `AttachedInlineVirtualPunctuationBoundary`：attached run 在决定 punctuation spacing 时被略过；两侧按 prose cluster 相邻重新计算，右标点保留自身必要 leading glue，其余由 attached run trailing edge 拥有。 */
    pub fn resolve_attached_inline_punctuation_boundaries(
        &self,
        attachments: &[InlineAttachment],
        atoms: &[PunctuationAtom],
        em: f32,
    ) -> AttachedInlinePunctuationBoundaryResult {
        self.clone()
            .into_attached_inline_punctuation_boundaries(attachments, atoms, em)
    }

    /// 消耗当前几何表并解析 attached inline 标点边界，避免无 attached 场景下克隆整张预算表。
    pub(crate) fn into_attached_inline_punctuation_boundaries(
        mut self,
        attachments: &[InlineAttachment],
        atoms: &[PunctuationAtom],
        em: f32,
    ) -> AttachedInlinePunctuationBoundaryResult {
        if self.budgets.is_empty() || !attachments.contains(&InlineAttachment::Previous) {
            return AttachedInlinePunctuationBoundaryResult {
                geometry: self,
                trailing_glue_by_cluster: HashMap::new(),
                decisions: Vec::new(),
            };
        }
        let mut budgets = (*self.budgets).clone();
        let mut glue = HashMap::new();
        let mut decisions = Vec::new();
        for b in resolve_attached_inline_virtual_boundaries(
            &attachments[..attachments.len().min(self.natural_clusters.len())],
        ) {
            let prev = b.previous_cluster_index;
            let end = b.attached_cluster_range.1;
            let previous_budget = budgets.get(&prev).copied();
            let left = previous_budget.map_or(0., |x| x.trailing_remaining());
            let next = b
                .next_cluster_index
                .filter(|n| !self.is_mandatory_break(*n));
            let next_budget = next.and_then(|n| budgets.get(&n).copied());
            let right = next_budget.map_or(0., |x| x.leading_remaining());
            let left_atom = atoms
                .iter()
                .rev()
                .find(|a| inside(a.range, self.natural_clusters[prev as usize].range));
            let right_atom = next.and_then(|n| {
                atoms
                    .iter()
                    .find(|a| inside(a.range, self.natural_clusters[n as usize].range))
            });
            let next_char =
                next.and_then(|n| self.natural_clusters[n as usize].text.chars().next());
            let natural = left + right;
            let adjusted = if next.is_none() {
                0.
            } else if (left_atom.is_some() && right_atom.is_some())
                || (left_atom.is_some_and(|a| a.punctuation_class == PunctuationClass::Closing)
                    && next_char.is_some_and(
                        super::super::clreq::clreq_profile::clreq_punctuation_policies::is_ascii_point_mark,
                    ))
            {
                (natural - em / 2.).max(0.)
            } else {
                natural
            };
            if let Some(mut p) = previous_budget {
                p.trailing_consumed = p.trailing_natural;
                budgets.insert(prev, p);
            }
            let kept = right.min(adjusted);
            if let (Some(n), Some(mut nb)) = (next, next_budget)
                && kept < right
            {
                nb.leading_consumed = nb.leading_natural - kept;
                budgets.insert(n, nb);
            }
            let target = (adjusted - kept).max(0.);
            if target > 0. {
                glue.insert(end, target);
            }
            if left > 0. || right != adjusted {
                let p = &self.natural_clusters[prev as usize];
                let nc = next.map(|n| &self.natural_clusters[n as usize]);
                let case = if next.is_none() {
                    AttachedInlineBoundaryCase::LineEnd
                } else if left_atom.is_some() && right_atom.is_some() {
                    AttachedInlineBoundaryCase::AdjacentPunctuation
                } else if left_atom.is_some_and(|a| a.punctuation_class == PunctuationClass::Closing)
                    && next_char.is_some_and(
                        super::super::clreq::clreq_profile::clreq_punctuation_policies::is_ascii_point_mark,
                    )
                {
                    AttachedInlineBoundaryCase::AsciiPointMark
                } else {
                    AttachedInlineBoundaryCase::Natural
                };
                decisions.push(SpacingDecisionInfo {
                    range: TextRange::new(
                        p.range.start(),
                        nc.map_or(self.natural_clusters[end as usize].range.end(), |c| {
                            c.range.end()
                        }),
                    ),
                    left_char: p.text.chars().next_back().unwrap_or('\0'),
                    right_char: nc.and_then(|c| c.text.chars().next()).unwrap_or('\0'),
                    natural_inner_glue: natural,
                    adjusted_inner_glue: adjusted,
                    reduction: natural - adjusted,
                    reduction_target_range: p.range,
                    reason: SpacingReason::AttachedInlineVirtualPunctuationBoundary(case),
                });
            }
        }
        self.budgets = Arc::new(budgets);
        for (i, a) in &glue {
            let old = self
                .attached_inline_trailing_glue_by_cluster
                .get(i)
                .copied()
                .unwrap_or(0.);
            self.attached_inline_trailing_glue_by_cluster
                .insert(*i, old.max(*a));
        }
        AttachedInlinePunctuationBoundaryResult {
            geometry: self,
            trailing_glue_by_cluster: glue,
            decisions,
        }
    }
    pub fn consume_line_edge_glue(
        &self,
        lines: &[super::line_breaker::LineCandidate],
        force_line_end_half_width: bool,
    ) -> LineEdgeTrimResult {
        let mut geometry = self.clone();
        let decisions = geometry.consume_line_edge_glue_in_place(lines, force_line_end_half_width);
        LineEdgeTrimResult {
            geometry,
            decisions,
        }
    }
    pub(crate) fn consume_line_edge_glue_in_place(
        &mut self,
        lines: &[super::line_breaker::LineCandidate],
        force_line_end_half_width: bool,
    ) -> Vec<LineEdgeTrimDecisionInfo> {
        if lines.is_empty() || self.budgets.is_empty() {
            return Vec::new();
        }
        let mut lead = HashMap::new();
        let mut trail = HashMap::new();
        let mut decisions = Vec::new();
        for line in lines {
            if line.cluster_range.is_empty() {
                continue;
            }
            if force_line_end_half_width {
                self.schedule_edge(
                    line,
                    line.cluster_range.last(),
                    PunctuationLineEdge::End,
                    &mut lead,
                    &mut trail,
                    &mut decisions,
                );
            }
            self.schedule_edge(
                line,
                line.cluster_range.first(),
                PunctuationLineEdge::Start,
                &mut lead,
                &mut trail,
                &mut decisions,
            );
        }
        self.consume_leading_in_place(&lead);
        self.consume_trailing_in_place(&trail);
        decisions
    }
    fn schedule_edge(
        &self,
        line: &super::line_breaker::LineCandidate,
        index: i32,
        edge: PunctuationLineEdge,
        lead: &mut HashMap<i32, f32>,
        trail: &mut HashMap<i32, f32>,
        decisions: &mut Vec<LineEdgeTrimDecisionInfo>,
    ) {
        let Some(b) = self.budgets.get(&index) else {
            return;
        };
        let l = (b.leading_remaining() - lead.get(&index).copied().unwrap_or(0.)).max(0.);
        let t = (b.trailing_remaining() - trail.get(&index).copied().unwrap_or(0.)).max(0.);
        let paired =
            self.geometries.get(&index).and_then(|g| g.anchor) == Some(PunctuationAnchor::Center);
        let side = if paired { l.min(t) } else { 0. };
        let la = if paired {
            side
        } else if edge == PunctuationLineEdge::Start {
            l
        } else {
            0.
        };
        let ta = if paired {
            side
        } else if edge == PunctuationLineEdge::End {
            t
        } else {
            0.
        };
        let total = la + ta;
        if total <= 0. {
            return;
        }
        if la > 0. {
            *lead.entry(index).or_insert(0.) += la;
        }
        if ta > 0. {
            *trail.entry(index).or_insert(0.) += ta;
        }
        decisions.push(LineEdgeTrimDecisionInfo {
            line_range: line.source_range,
            cluster_range: self.natural_clusters[index as usize].range,
            side: if paired {
                LineEdgeTrimSide::Both
            } else {
                edge.trim_side()
            },
            trim_amount: total,
            consumed_before: if paired {
                b.leading_consumed + b.trailing_consumed
            } else if edge == PunctuationLineEdge::Start {
                b.leading_consumed
            } else {
                b.trailing_consumed
            },
            natural_glue: if paired {
                b.leading_natural + b.trailing_natural
            } else if edge == PunctuationLineEdge::Start {
                b.leading_natural
            } else {
                b.trailing_natural
            },
            reason: if paired {
                if edge == PunctuationLineEdge::Start {
                    LineEdgeTrimReason::LineStartCenteredPunctuationPairedCompression
                } else {
                    LineEdgeTrimReason::LineEndCenteredPunctuationPairedCompression
                }
            } else if edge == PunctuationLineEdge::Start {
                LineEdgeTrimReason::LineStartHalfWidthPunctuation
            } else {
                LineEdgeTrimReason::LineEndHalfWidthPunctuation
            },
        })
    }
    pub fn to_decision_info(&self) -> Vec<ClusterGeometryDecisionInfo> {
        if self.geometries.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(self.geometries.len());
        for (index, cluster) in self.natural_clusters.iter().enumerate() {
            let i = index as i32;
            let Some(g) = self.geometries.get(&i) else {
                continue;
            };
            let b = self.budgets[&i];
            out.push(ClusterGeometryDecisionInfo {
                range: g.range,
                base_advance: g.base_advance,
                body_width: g.body_width,
                leading_glue_natural: b.leading_natural,
                leading_glue_consumed: b.leading_consumed,
                trailing_glue_natural: b.trailing_natural,
                trailing_glue_consumed: b.trailing_consumed,
                justification_delta: map_f32(&self.justification_delta_by_cluster, i),
                ruby_spread: map_f32(&self.ruby_spread_by_cluster, i),
                glyph_inline_shift: g.glyph_inline_shift,
                resolved_advance: self.resolved_advance(i, cluster),
                source: "PunctuationGeometryLedger",
                reason: g.reason,
                #[cfg(feature = "debug-info")]
                debug: ClusterGeometryDebugInfo {
                    source_text: cluster.text.clone(),
                    display_text: cluster.display_text.clone(),
                    glyph_placement_reason: g.glyph_placement_reason.clone(),
                },
            });
        }
        out
    }
    /// 产出运行时消费的 cluster 几何。
    ///
    /// 与 `to_decision_info()` 各自独立：后者带 `source_text`、`display_text`、
    /// `glyph_placement_reason`、`reason` 等诊断字段，这里只保留几何数值。
    pub fn to_resolved_geometry(&self) -> Vec<ResolvedClusterGeometry> {
        let mut out = Vec::new();
        self.to_resolved_geometry_into(&mut out);
        out
    }

    /// 将运行时 cluster 几何写入可复用缓冲区；无几何时清空并返回。
    pub(crate) fn to_resolved_geometry_into(&self, out: &mut Vec<ResolvedClusterGeometry>) {
        out.clear();
        if self.geometries.is_empty() {
            return;
        }
        if out.capacity() < self.geometries.len() {
            out.reserve_exact(self.geometries.len() - out.len());
        }
        for (index, cluster) in self.natural_clusters.iter().enumerate() {
            let i = index as i32;
            let Some(g) = self.geometries.get(&i) else {
                continue;
            };
            let b = self.budgets[&i];
            out.push(ResolvedClusterGeometry {
                range: g.range,
                base_advance: g.base_advance,
                body_width: g.body_width,
                leading_glue: GlueSpan {
                    natural: b.leading_natural,
                    consumed: b.leading_consumed,
                },
                trailing_glue: GlueSpan {
                    natural: b.trailing_natural,
                    consumed: b.trailing_consumed,
                },
                justification_delta: map_f32(&self.justification_delta_by_cluster, i),
                ruby_spread: map_f32(&self.ruby_spread_by_cluster, i),
                glyph_inline_shift: g.glyph_inline_shift,
                resolved_advance: self.resolved_advance(i, cluster),
            });
        }
    }
    fn consume_spacing(mut self, plan: &PunctuationSpacingCompressionResult) -> Self {
        self.budgets = Arc::new(consume_by_range(
            &self.budgets,
            &self.natural_clusters,
            &self.geometries,
            &plan.adjustments,
        ));
        self
    }
    fn resolved_advance(&self, i: i32, c: &Cluster) -> f32 {
        let raw = map_f32(&self.raw_edge_trim_by_cluster, i);
        let spread = map_f32(&self.ruby_spread_by_cluster, i);
        let geometry = if self.geometries.is_empty() {
            None
        } else {
            self.geometries.get(&i)
        };
        let Some(g) = geometry else {
            return (c.advance
                + map_f32(&self.justification_delta_by_cluster, i)
                + spread
                + map_f32(&self.attached_inline_trailing_glue_by_cluster, i)
                - raw)
                .max(0.);
        };
        let inline = map_f32(&self.inline_box_advance_by_cluster, i);
        let Some(b) = self.budgets.get(&i) else {
            return (g.body_width
                + inline
                + map_f32(&self.justification_delta_by_cluster, i)
                + spread
                - raw)
                .max(0.);
        };
        (g.body_width
            + b.leading_remaining()
            + b.trailing_remaining()
            + map_f32(&self.justification_delta_by_cluster, i)
            + spread
            - raw
            + inline
            + map_f32(&self.attached_inline_trailing_glue_by_cluster, i))
        .max(0.)
    }
    fn is_mandatory_break(&self, index: i32) -> bool {
        let c = &self.natural_clusters[index as usize];
        c.synthetic_kind
            == Some(super::super::core::layout_model::SyntheticClusterKind::MandatoryBreak)
            && c.display_text.is_empty()
    }
}
#[inline]
fn map_f32(map: &HashMap<i32, f32>, key: i32) -> f32 {
    if map.is_empty() {
        0.
    } else {
        map.get(&key).copied().unwrap_or(0.)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttachedInlinePunctuationBoundaryResult {
    pub geometry: PunctuationGeometryLedger,
    pub trailing_glue_by_cluster: HashMap<i32, f32>,
    pub decisions: Vec<SpacingDecisionInfo>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct PunctuationClusterGeometry {
    pub range: TextRange,
    pub base_advance: f32,
    pub body_width: f32,
    pub leading_glue_natural: f32,
    pub trailing_glue_natural: f32,
    pub leading_glue_initially_consumed: f32,
    pub trailing_glue_initially_consumed: f32,
    pub glyph_inline_shift: f32,
    #[cfg(feature = "debug-info")]
    pub glyph_placement_reason: Option<String>,
    pub anchor: Option<PunctuationAnchor>,
    /// 该 cluster 的几何证据来源。
    pub reason: PunctuationGeometrySource,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlueBudget {
    pub leading_natural: f32,
    pub leading_consumed: f32,
    pub trailing_natural: f32,
    pub trailing_consumed: f32,
}
impl GlueBudget {
    pub fn leading_remaining(self) -> f32 {
        (self.leading_natural - self.leading_consumed).max(0.)
    }
    pub fn trailing_remaining(self) -> f32 {
        (self.trailing_natural - self.trailing_consumed).max(0.)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct LineEdgeTrimResult {
    pub geometry: PunctuationGeometryLedger,
    pub decisions: Vec<LineEdgeTrimDecisionInfo>,
}
#[derive(Clone, Copy, PartialEq)]
enum PunctuationLineEdge {
    Start,
    End,
}
impl PunctuationLineEdge {
    fn trim_side(self) -> LineEdgeTrimSide {
        if self == Self::Start {
            LineEdgeTrimSide::Leading
        } else {
            LineEdgeTrimSide::Trailing
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlueCapacity {
    pub leading: f32,
    pub trailing: f32,
    pub paired: bool,
}
pub fn cluster_index_range_for(
    clusters: &[Cluster],
    source_range: TextRange,
) -> Option<(i32, i32)> {
    let first = clusters.partition_point(|cluster| cluster.range.start() < source_range.start());
    let last_exclusive = first
        + clusters[first..].partition_point(|cluster| cluster.range.end() <= source_range.end());
    (first < last_exclusive).then_some((first as i32, last_exclusive as i32 - 1))
}
fn build_geometries(
    clusters: &[Cluster],
    atoms: &[PunctuationAtom],
) -> HashMap<i32, PunctuationClusterGeometry> {
    let mut out = HashMap::new();
    for (i, c) in clusters.iter().enumerate() {
        let v: Vec<_> = atoms.iter().filter(|a| inside(a.range, c.range)).collect();
        if v.is_empty() {
            continue;
        }
        let one = (v.len() == 1).then(|| v[0]);
        out.insert(
            i as i32,
            PunctuationClusterGeometry {
                range: c.range,
                base_advance: c.advance,
                body_width: v.iter().map(|a| a.body_width).sum(),
                leading_glue_natural: v[0].leading_glue.natural,
                trailing_glue_natural: v[v.len() - 1].trailing_glue.natural,
                leading_glue_initially_consumed: v[0].leading_glue_initially_consumed,
                trailing_glue_initially_consumed: v[v.len() - 1].trailing_glue_initially_consumed,
                glyph_inline_shift: one.map_or(0., |a| a.glyph_inline_shift),
                #[cfg(feature = "debug-info")]
                glyph_placement_reason: one.and_then(|a| a.glyph_placement_reason.clone()),
                anchor: one.map(|a| a.anchor),
                reason: v[0].geometry_source,
            },
        );
    }
    out
}
fn inside(r: TextRange, o: TextRange) -> bool {
    r.start() >= o.start() && r.end() <= o.end()
}
fn consume_by_range(
    source: &HashMap<i32, GlueBudget>,
    clusters: &[Cluster],
    geometry: &HashMap<i32, PunctuationClusterGeometry>,
    adjustments: &[PunctuationSpacingAdjustment],
) -> HashMap<i32, GlueBudget> {
    let mut out = source.clone();
    for a in adjustments {
        let target = clusters
            .iter()
            .position(|c| inside(a.reduction_target_range, c.range));
        let Some(i) = target else { continue };
        let key = i as i32;
        let Some(mut b) = out.get(&key).copied() else {
            continue;
        };
        if geometry.get(&key).and_then(|g| g.anchor) == Some(PunctuationAnchor::Center) {
            let p = (a.reduction / 2.)
                .min(b.leading_remaining())
                .min(b.trailing_remaining());
            b.leading_consumed += p;
            b.trailing_consumed += p;
        } else if b.trailing_remaining() >= b.leading_remaining() {
            b.trailing_consumed = (b.trailing_consumed + a.reduction).min(b.trailing_natural)
        } else {
            b.leading_consumed = (b.leading_consumed + a.reduction).min(b.leading_natural)
        }
        out.insert(key, b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clreq::clreq_profile::{PunctuationGluePlacement, PunctuationWidthPolicy};
    use crate::common::Arc;
    use crate::core::font_face::FontFaceId;
    use crate::core::geometry::text_range;
    use crate::core::text::Text;
    use crate::layout::punctuation_geometry_stage::punctuation_atoms;
    use crate::layout::punctuation_model::{
        PunctuationAtomBuilder, PunctuationSpacingCompressionResult,
    };
    use alloc::{vec, vec::Vec};

    #[test]
    fn derived_ledger_shares_geometry_and_preserves_original_budget() {
        let clusters = vec![Cluster::new(
            text_range(0, 1),
            Text::from("「"),
            FontFaceId::with_resource_id("cjk"),
            16.0,
        )];
        let atoms = punctuation_atoms(
            &clusters[0],
            16.0,
            &PunctuationAtomBuilder::default(),
            &[],
            PunctuationGluePlacement::MainlandSimplified,
            PunctuationWidthPolicy::default(),
        );
        let ledger = PunctuationGeometryLedger::from(
            clusters,
            &atoms,
            &PunctuationSpacingCompressionResult::new(Vec::new()),
        );
        let original = ledger.resolve_clusters();
        let budget = ledger.budgets[&0];
        let derived = ledger
            .consume_leading_by_cluster(&HashMap::from([(0, 100.0)]))
            .consume_trailing_by_cluster(&HashMap::from([(0, 100.0)]));
        assert!(ledger.natural_clusters.ptr_eq(&derived.natural_clusters));
        assert!(Arc::ptr_eq(&ledger.geometries, &derived.geometries));
        assert_eq!(ledger.resolve_clusters(), original);
        assert_eq!(ledger.budgets[&0], budget);
        assert_eq!(derived.budgets[&0].leading_remaining(), 0.0);
        assert_eq!(derived.budgets[&0].trailing_remaining(), 0.0);
        assert!(derived.resolve_clusters()[0].advance < original[0].advance);
    }

    #[test]
    fn geometry_without_budget_falls_back_to_body_width() {
        let clusters = vec![
            Cluster::new(
                text_range(0, 1),
                Text::from("「"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("中"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ];
        let builder = PunctuationAtomBuilder::default();
        let atoms = punctuation_atoms(
            &clusters[0],
            16.0,
            &builder,
            &[],
            PunctuationGluePlacement::MainlandSimplified,
            PunctuationWidthPolicy::default(),
        );
        let mut ledger = PunctuationGeometryLedger::from(
            clusters,
            &atoms,
            &PunctuationSpacingCompressionResult::new(Vec::new()),
        );
        Arc::make_mut(&mut ledger.budgets).clear();
        assert_eq!(8.0, ledger.resolve_clusters()[0].advance);

        let decorated = ledger
            .add_justification_deltas(&HashMap::from([(0, 1.0)]))
            .with_ruby_spread(&HashMap::from([(0, 2.0)]))
            .with_raw_edge_trims(&HashMap::from([(0, 1.0)]));
        assert_eq!(10.0, decorated.resolve_clusters()[0].advance);
    }

    #[test]
    fn attached_boundary_records_null_characters_for_empty_text_clusters() {
        let textless_next = vec![
            Cluster::new(
                text_range(0, 1),
                Text::from("」"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("r"),
                FontFaceId::with_resource_id("latin"),
                16.0,
            ),
            Cluster::with_display_text(
                text_range(2, 2),
                Text::from(""),
                Text::from("a"),
                FontFaceId::with_resource_id("latin"),
                16.0,
            ),
        ];
        let builder = PunctuationAtomBuilder::default();
        let atoms = punctuation_atoms(
            &textless_next[0],
            16.0,
            &builder,
            &[],
            PunctuationGluePlacement::MainlandSimplified,
            PunctuationWidthPolicy::default(),
        );
        let ledger = PunctuationGeometryLedger::from(
            textless_next,
            &atoms,
            &PunctuationSpacingCompressionResult::new(Vec::new()),
        );
        let result = ledger.resolve_attached_inline_punctuation_boundaries(
            &[
                InlineAttachment::None,
                InlineAttachment::Previous,
                InlineAttachment::None,
            ],
            &atoms,
            16.0,
        );
        assert_eq!('\0', result.decisions[0].right_char);
        assert_eq!(
            SpacingReason::AttachedInlineVirtualPunctuationBoundary(
                AttachedInlineBoundaryCase::Natural
            ),
            result.decisions[0].reason
        );
        assert_eq!(8.0, result.trailing_glue_by_cluster[&1]);

        let textless_previous = vec![
            Cluster::with_display_text(
                text_range(0, 0),
                Text::from(""),
                Text::from("」"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
            Cluster::new(
                text_range(0, 1),
                Text::from("r"),
                FontFaceId::with_resource_id("latin"),
                16.0,
            ),
            Cluster::new(
                text_range(1, 2),
                Text::from("「"),
                FontFaceId::with_resource_id("cjk"),
                16.0,
            ),
        ];
        let previous_atoms: Vec<_> = textless_previous
            .iter()
            .flat_map(|cluster| {
                punctuation_atoms(
                    cluster,
                    16.0,
                    &builder,
                    &[],
                    PunctuationGluePlacement::MainlandSimplified,
                    PunctuationWidthPolicy::default(),
                )
            })
            .collect();
        let ledger = PunctuationGeometryLedger::from(
            textless_previous,
            &previous_atoms,
            &PunctuationSpacingCompressionResult::new(Vec::new()),
        );
        let result = ledger.resolve_attached_inline_punctuation_boundaries(
            &[
                InlineAttachment::None,
                InlineAttachment::Previous,
                InlineAttachment::None,
            ],
            &previous_atoms,
            16.0,
        );
        assert_eq!('\0', result.decisions[0].left_char);
        assert_eq!(
            SpacingReason::AttachedInlineVirtualPunctuationBoundary(
                AttachedInlineBoundaryCase::AdjacentPunctuation
            ),
            result.decisions[0].reason
        );
    }
}
