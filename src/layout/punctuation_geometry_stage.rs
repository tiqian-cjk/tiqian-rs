// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/layout/PunctuationGeometryStage.kt

use super::super::clreq::clreq_profile::{
    AutoSpaceMode, AutoSpacePolicy, KinsokuLevel, PunctuationGluePlacement, PunctuationWidthPolicy,
    clreq_punctuation_policies,
};
use super::super::core::east_asian_spacing::{EastAsianSpacingEdges, EastAsianSpacingValue};
use super::super::core::geometry::{Rect, TextRange};
use super::super::core::layout_model::{
    AutoSpaceBoundaryRole, AutoSpaceDecisionInfo, AutoSpaceSide, Cluster,
    ContextualKinsokuDecisionInfo, ContextualKinsokuRule, Glyph, InlineBoxDecisionInfo,
    KinsokuForbiddenPosition,
};
use super::super::core::text_model::{InlineAttachment, InlineBoxSpan};
use super::super::font::font_policy::FontRole;
use super::kinsoku_rule::KinsokuRule;
use super::punctuation_geometry_ledger::cluster_index_range_for;
use super::punctuation_model::{PunctuationAtom, PunctuationAtomBuilder, PunctuationInkInput};
use super::unicode_punctuation_boundary_resolver::resolve_attached_inline_virtual_boundaries;
use crate::common::{HashMap, HashSet};
#[cfg(feature = "debug-info")]
use alloc::borrow::ToOwned;
use alloc::{vec, vec::Vec};

const MISSING_EAST_ASIAN_SPACING_EDGES: EastAsianSpacingEdges = EastAsianSpacingEdges {
    leading: EastAsianSpacingValue::Other,
    trailing: EastAsianSpacingValue::Other,
    contains_wide: false,
};

#[derive(Clone, Debug, PartialEq)]
pub struct ContextualKinsoku {
    pub forbidden_line_start_clusters: HashSet<i32>,
    pub unbreakable_ranges: Vec<(i32, i32)>,
    pub impossible_measure_hang_eligible_clusters: HashSet<i32>,
    pub extendable_hang_ranges: Vec<(i32, i32)>,
    pub decisions: Vec<ContextualKinsokuDecisionInfo>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineObjectAttachedMark {
    pub object_cluster_index: i32,
    pub separator_cluster_indices: Vec<i32>,
    pub mark_cluster_index: i32,
}
/** `InlineObjectPunctuationSeparatorSpaceCollapse`：识别 inline object 与后续 prose punctuation 间的作者 ASCII separator，使 layout 折叠其视觉 advance，并将 kinsoku 施加于第一可见 mark。 */
pub fn inline_object_attached_marks(
    clusters: &[Cluster],
    roles: &[FontRole],
    level: KinsokuLevel,
    rule: &dyn KinsokuRule,
) -> Vec<InlineObjectAttachedMark> {
    if level == KinsokuLevel::None {
        return Vec::new();
    }
    let mut out = Vec::new();
    for mark in 1..clusters.len() {
        let c = &clusters[mark];
        let cjk =
            roles.get(mark) == Some(&FontRole::CjkPunctuation) && rule.forbidden_at_line_start(c);
        let ascii = roles.get(mark) == Some(&FontRole::WesternText)
            && c.text
                .chars()
                .next()
                .is_some_and(clreq_punctuation_policies::is_ascii_point_mark);
        if !cjk && !ascii {
            continue;
        }
        let mut previous = mark as i32 - 1;
        let mut separators = Vec::new();
        while previous >= 0
            && (is_space_run(&clusters[previous as usize])
                || (clusters[previous as usize].synthetic_kind
                    == Some(super::super::core::layout_model::SyntheticClusterKind::WhiteSpace)
                    && clusters[previous as usize].display_text.is_empty()))
            && clusters[previous as usize].range.end()
                == clusters[previous as usize + 1].range.start()
        {
            separators.push(previous);
            previous -= 1;
        }
        if previous < 0
            || !is_inline_object_cluster(&clusters[previous as usize])
            || clusters[previous as usize].range.end()
                != clusters[previous as usize + 1].range.start()
        {
            continue;
        }
        separators.reverse();
        out.push(InlineObjectAttachedMark {
            object_cluster_index: previous,
            separator_cluster_indices: separators,
            mark_cluster_index: mark as i32,
        });
    }
    out
}
/** `InlineObjectAttachedKinsoku`：inline object 无 glyph display text，仍是 attached mark 前的可见 base；pair 若能容纳则不可拆，若自身超 measure 则仅允许 hang 作最后回退。 */
pub fn inline_object_attached_kinsoku(
    clusters: &[Cluster],
    attachments: &[InlineObjectAttachedMark],
    line_break: &[Cluster],
    level: KinsokuLevel,
    body: f32,
    first: f32,
) -> ContextualKinsoku {
    if level == KinsokuLevel::None {
        return empty_contextual();
    }
    let mut starts = HashSet::new();
    let mut ranges = Vec::new();
    let mut hang = HashSet::new();
    let mut extend = Vec::new();
    let mut decisions = Vec::new();
    for a in attachments {
        let prev = a.object_cluster_index;
        let index = a.mark_cluster_index;
        let Some(mark) = clusters.get(index as usize) else {
            log::warn!("attached inline mark is outside cluster range; skipping mark");
            continue;
        };
        let ascii = mark
            .text
            .chars()
            .next()
            .is_some_and(clreq_punctuation_policies::is_ascii_point_mark);
        for x in &a.separator_cluster_indices {
            starts.insert(*x);
        }
        starts.insert(index);
        let width: f32 = (prev..=index)
            .filter_map(|i| {
                let cluster = clusters.get(i as usize)?;
                Some(
                    line_break
                        .get(i as usize)
                        .unwrap_or_else(|| {
                            log::warn!("missing line-break cluster; using natural cluster");
                            cluster
                        })
                        .advance,
                )
            })
            .sum();
        let available = if prev == 0 { first } else { body };
        if width <= available {
            ranges.push((prev, index));
        } else {
            let may = mark.display_text.chars().count() == 1
                && matches!(mark.display_text.chars().next(), Some('、' | '，' | '。'))
                || ascii;
            if may {
                for x in &a.separator_cluster_indices {
                    hang.insert(*x);
                }
                hang.insert(index);
                extend.push((prev, index));
            }
        }
        decisions.push(ContextualKinsokuDecisionInfo::new(
            mark.range,
            mark.text.clone(),
            index,
            KinsokuForbiddenPosition::LineStart,
            if a.separator_cluster_indices.is_empty() {
                ContextualKinsokuRule::InlineObjectAttachedKinsoku
            } else {
                ContextualKinsokuRule::InlineObjectAttachedKinsokuAcrossCollapsedSeparatorSpace
            },
        ));
    }
    ContextualKinsoku {
        forbidden_line_start_clusters: starts,
        unbreakable_ranges: ranges,
        impossible_measure_hang_eligible_clusters: hang,
        extendable_hang_ranges: extend,
        decisions,
    }
}
/** `AttachedAsciiPointMarkKinsoku`：直接接触的 ASCII `, . : ; ! ?` 保持 Latin proportional glyph，但不得开始自动换行；连续 point cluster 为同一 protected run。 */
pub fn attached_ascii_point_mark_kinsoku(
    clusters: &[Cluster],
    roles: &[FontRole],
    line_break: &[Cluster],
    level: KinsokuLevel,
    body: f32,
    first: f32,
) -> ContextualKinsoku {
    if level == KinsokuLevel::None {
        return empty_contextual();
    }
    let (mut starts, mut ranges, mut hang, mut extend, mut decisions) = (
        HashSet::new(),
        Vec::new(),
        HashSet::new(),
        Vec::new(),
        Vec::new(),
    );
    let mut index = 1;
    while index < clusters.len() {
        let c = &clusters[index];
        let p = &clusters[index - 1];
        let begins = roles.get(index) == Some(&FontRole::WesternText)
            && c.text
                .chars()
                .next()
                .is_some_and(clreq_punctuation_policies::is_ascii_point_mark)
            && !p.display_text.is_empty()
            && !p.text.is_empty()
            && !p.text.chars().next_back().is_some_and(char::is_whitespace)
            && p.range.end() == c.range.start();
        if !begins {
            index += 1;
            continue;
        }
        let start = index;
        let mut end = index;
        while end + 1 < clusters.len()
            && roles.get(end + 1) == Some(&FontRole::WesternText)
            && clusters[end + 1]
                .text
                .chars()
                .next()
                .is_some_and(clreq_punctuation_policies::is_ascii_point_mark)
            && clusters[end].range.end() == clusters[end + 1].range.start()
        {
            end += 1;
        }
        for (i, cluster) in clusters.iter().enumerate().take(end + 1).skip(start) {
            starts.insert(i as i32);
            decisions.push(ContextualKinsokuDecisionInfo::new(
                cluster.range,
                cluster.text.clone(),
                i as i32,
                KinsokuForbiddenPosition::LineStart,
                ContextualKinsokuRule::AttachedAsciiPointMarkKinsoku,
            ));
        }
        ranges.push((start as i32 - 1, end as i32));
        let width: f32 = (start - 1..=end)
            .map(|i| {
                line_break
                    .get(i)
                    .unwrap_or_else(|| {
                        log::warn!("missing line-break cluster; using natural cluster");
                        &clusters[i]
                    })
                    .advance
            })
            .sum();
        if width > if start - 1 == 0 { first } else { body } {
            for i in start..=end {
                hang.insert(i as i32);
            }
            extend.push((start as i32 - 1, end as i32));
        }
        index = end + 1;
    }
    ContextualKinsoku {
        forbidden_line_start_clusters: starts,
        unbreakable_ranges: ranges,
        impossible_measure_hang_eligible_clusters: hang,
        extendable_hang_ranges: extend,
        decisions,
    }
}
pub fn punctuation_atoms(
    cluster: &Cluster,
    em: f32,
    builder: &PunctuationAtomBuilder,
    glyphs: &[Glyph],
    glue: PunctuationGluePlacement,
    width: PunctuationWidthPolicy,
) -> Vec<PunctuationAtom> {
    if cluster.display_text.is_empty() {
        return Vec::new();
    }
    cluster
        .display_text
        .chars()
        .enumerate()
        .filter_map(|(i, c)| {
            builder.build(
                c,
                display_char_source_range(cluster, i),
                em,
                punctuation_ink_input_for(cluster, i, glyphs),
                glue,
                width,
            )
        })
        .collect()
}
/** `MissingInkBoundsFallback` 的记录侧：仅完全没有 shaping 信息时返回 None；有 shaping 但无法归属 ink 时返回带 reason 的 input。 */
fn punctuation_ink_input_for(
    c: &Cluster,
    index: usize,
    glyphs: &[Glyph],
) -> Option<PunctuationInkInput> {
    if glyphs.is_empty() {
        return None;
    }
    let glyph = if glyphs.len() == c.display_text.chars().count() {
        let mut g = glyphs.get(index)?.clone();
        g.x -= glyphs[..index].iter().map(|x| x.advance).sum::<f32>();
        Some(g)
    } else if c.display_text.chars().count() == 1 {
        union_as_single_glyph(glyphs)
    } else {
        None
    };
    let Some(g) = glyph else {
        let input = PunctuationInkInput::builder(0.).ink_bounds(None);
        #[cfg(feature = "debug-info")]
        let input =
            input.bounds_fallback_reason(Some("glyph-cluster-mapping-ambiguous".to_owned()));
        return Some(input.build());
    };
    let bounds = g.bounds.map(|b| Rect {
        left: b.left + g.x,
        top: b.top + g.y,
        right: b.right + g.x,
        bottom: b.bottom + g.y,
    });
    let input = PunctuationInkInput::builder(g.advance)
        .ink_bounds(bounds)
        .halt_advance(g.halt_advance)
        .halt_placement_x(g.halt_placement_x);
    #[cfg(feature = "debug-info")]
    let input = input.bounds_fallback_reason(
        g.bounds
            .is_none()
            .then(|| "shaper-no-ink-bounds".to_owned()),
    );
    Some(input.build())
}
fn union_as_single_glyph(glyphs: &[Glyph]) -> Option<Glyph> {
    let mut first = glyphs.first()?.clone();
    let b: Vec<Rect> = glyphs
        .iter()
        .filter_map(|g| {
            g.bounds.map(|x| Rect {
                left: x.left + g.x,
                top: x.top + g.y,
                right: x.right + g.x,
                bottom: x.bottom + g.y,
            })
        })
        .collect();
    if b.is_empty() {
        return Some(first);
    }
    first.advance = glyphs.iter().map(|g| g.advance).sum();
    first.x = 0.;
    first.y = 0.;
    first.halt_advance = None;
    first.halt_placement_x = None;
    first.bounds = Some(Rect {
        left: b.iter().map(|x| x.left).fold(f32::INFINITY, f32::min),
        top: b.iter().map(|x| x.top).fold(f32::INFINITY, f32::min),
        right: b.iter().map(|x| x.right).fold(f32::NEG_INFINITY, f32::max),
        bottom: b.iter().map(|x| x.bottom).fold(f32::NEG_INFINITY, f32::max),
    });
    Some(first)
}
pub fn apply_auto_space_policy(
    clusters: &[Cluster],
    edges: &[EastAsianSpacingEdges],
    attachments: &[InlineAttachment],
    policy: AutoSpacePolicy,
    font_size: f32,
    narrow_leading: &HashSet<i32>,
    narrow_trailing: &HashSet<i32>,
) -> AutoSpaceApplicationResult {
    if clusters.is_empty() {
        return AutoSpaceApplicationResult {
            clusters: Vec::new(),
            decisions: Vec::new(),
        };
    }
    let gap = policy.gap_em * font_size;
    let mut decisions = Vec::new();
    let virtuals = resolve_attached_inline_virtual_boundaries(
        &attachments[..attachments.len().min(clusters.len())],
    );
    let mut suppressed = HashSet::new();
    let mut virtual_gap = vec![false; clusters.len()];
    for b in virtuals {
        suppressed.insert(b.previous_cluster_index);
        if let Some(next) = b.next_cluster_index {
            suppressed.insert(b.attached_cluster_range.1);
            let p = b.previous_cluster_index as usize;
            let n = next as usize;
            if !is_space_run(&clusters[n]) && !is_mandatory_break_cluster(&clusters[n]) {
                let narrow = if spacing_edges_at(edges, p).trailing == EastAsianSpacingValue::Wide
                    && spacing_edges_at(edges, n).leading == EastAsianSpacingValue::Narrow
                {
                    clusters[n].text.chars().next()
                } else if spacing_edges_at(edges, p).trailing == EastAsianSpacingValue::Narrow
                    && spacing_edges_at(edges, n).leading == EastAsianSpacingValue::Wide
                {
                    clusters[p].text.chars().next_back()
                } else {
                    None
                };
                virtual_gap[b.attached_cluster_range.1 as usize] = mode_for_narrow(narrow, policy)
                    .is_some_and(|mode| mode != AutoSpaceMode::Disabled);
            }
        }
    }
    // 有效邻居随源顺序单调前进；跳过隐藏空白，不分配逐 cluster 邻接表。
    let mut effective = clusters
        .iter()
        .enumerate()
        .filter(|(_, cluster)| {
            !(cluster.synthetic_kind
                == Some(super::super::core::layout_model::SyntheticClusterKind::WhiteSpace)
                && cluster.display_text.is_empty())
        })
        .map(|(index, _)| index)
        .peekable();
    let mut previous = None;
    let updated = clusters
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if c.synthetic_kind
                == Some(super::super::core::layout_model::SyntheticClusterKind::WhiteSpace)
                && c.display_text.is_empty()
            {
                return c.clone();
            }
            effective.next();
            let next_index = effective.peek().copied();
            let previous_index = previous.replace(i);
            let prev = previous_index.map(|x| spacing_edges_at(edges, x).trailing);
            let next = next_index.map(|x| spacing_edges_at(edges, x).leading);
            if is_space_run(c) {
                let narrow = if prev == Some(EastAsianSpacingValue::Wide)
                    && next == Some(EastAsianSpacingValue::Narrow)
                {
                    next_index.and_then(|index| clusters[index].text.chars().next())
                } else if prev == Some(EastAsianSpacingValue::Narrow)
                    && next == Some(EastAsianSpacingValue::Wide)
                {
                    previous_index.and_then(|index| clusters[index].text.chars().next_back())
                } else {
                    None
                };
                if c.display_text != " "
                    || mode_for_narrow(narrow, policy) != Some(AutoSpaceMode::Replace)
                    || c.advance == gap
                {
                    return c.clone();
                }
                let reduction = c.advance - gap;
                decisions.push(AutoSpaceDecisionInfo {
                    cluster_range: c.range,
                    side: AutoSpaceSide::Gap,
                    boundary_role: AutoSpaceBoundaryRole::EastAsianSpacingWide,
                    mode: AutoSpaceMode::Replace,
                    characters_affected: 1,
                    reduction_per_char: reduction,
                    total_reduction: reduction,
                    reason: "TextAutoSpaceReplace:east-asian-spacing-W-space-N",
                });
                let mut x = c.clone();
                x.advance = gap;
                x
            } else {
                let mut add = 0.;
                let leading = prev == Some(EastAsianSpacingValue::Wide)
                    && spacing_edges_at(edges, i).leading == EastAsianSpacingValue::Narrow
                    && mode_for_narrow(c.text.chars().next(), policy)
                        .is_some_and(|mode| mode != AutoSpaceMode::Disabled)
                    && !previous_index.is_some_and(|index| suppressed.contains(&(index as i32)));
                if leading {
                    add += gap;
                    decisions.push(auto_decision(
                        c,
                        AutoSpaceSide::Leading,
                        if narrow_leading.contains(&(i as i32)) {
                            AutoSpaceBoundaryRole::InlineBoxNarrow
                        } else {
                            AutoSpaceBoundaryRole::EastAsianSpacingWide
                        },
                        if narrow_leading.contains(&(i as i32)) {
                            "InlineBoxOuterAutoSpace:leading-W-N"
                        } else {
                            "TextAutoSpaceInsert:east-asian-spacing-W-N"
                        },
                        -gap,
                    ));
                }
                let normal = next == Some(EastAsianSpacingValue::Wide)
                    && spacing_edges_at(edges, i).trailing == EastAsianSpacingValue::Narrow
                    && mode_for_narrow(c.text.chars().next_back(), policy)
                        .is_some_and(|mode| mode != AutoSpaceMode::Disabled)
                    && !suppressed.contains(&(i as i32));
                if normal || virtual_gap[i] {
                    add += gap;
                    decisions.push(auto_decision(
                        c,
                        AutoSpaceSide::Trailing,
                        if narrow_trailing.contains(&(i as i32)) {
                            AutoSpaceBoundaryRole::InlineBoxNarrow
                        } else if virtual_gap[i] {
                            AutoSpaceBoundaryRole::InlineAttachmentPrevious
                        } else {
                            AutoSpaceBoundaryRole::EastAsianSpacingWide
                        },
                        if narrow_trailing.contains(&(i as i32)) {
                            "InlineBoxOuterAutoSpace:trailing-N-W"
                        } else if virtual_gap[i] {
                            "AttachedInlineVirtualAutoSpace:east-asian-spacing-W-N"
                        } else {
                            "TextAutoSpaceInsert:east-asian-spacing-W-N"
                        },
                        -gap,
                    ));
                }
                if add == 0. {
                    c.clone()
                } else {
                    let mut x = c.clone();
                    x.advance += add;
                    x
                }
            }
        })
        .collect();
    AutoSpaceApplicationResult {
        clusters: updated,
        decisions,
    }
}
pub fn is_east_asian_spacing_boundary_at(
    right: usize,
    clusters: &[Cluster],
    edges: &[EastAsianSpacingEdges],
) -> bool {
    if right == 0 || right >= clusters.len() {
        return false;
    }
    let left = right - 1;
    if wide_narrow(
        spacing_edges_at(edges, left).trailing,
        spacing_edges_at(edges, right).leading,
    ) {
        return true;
    }
    (is_space_run(&clusters[right])
        && spacing_edges_at(edges, left).trailing == EastAsianSpacingValue::Wide
        && edges
            .get(right + 1)
            .is_some_and(|x| x.leading == EastAsianSpacingValue::Narrow))
        || (is_space_run(&clusters[left])
            && spacing_edges_at(edges, right).leading == EastAsianSpacingValue::Wide
            && left > 0
            && spacing_edges_at(edges, left - 1).trailing == EastAsianSpacingValue::Narrow)
}
/** `AttachedAsciiPointMarkOverridesConditionalEastAsianSpacing`：直接附着 ASCII point mark 已受 Chinese kinsoku 约束，不能再次按 C→N 插入 gap；独立 `%`、`#` 等仍遵循 Unicode Conditional。 */
pub fn is_attached_ascii_point_mark_at(clusters: &[Cluster], index: usize) -> bool {
    index > 0
        && clusters[index]
            .text
            .chars()
            .next()
            .is_some_and(clreq_punctuation_policies::is_ascii_point_mark)
        && !clusters[index - 1].display_text.is_empty()
        && !clusters[index - 1].text.is_empty()
        && !clusters[index - 1]
            .text
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace)
        && clusters[index - 1].range.end() == clusters[index].range.start()
}
#[derive(Clone, Debug, PartialEq)]
pub struct AutoSpaceApplicationResult {
    pub clusters: Vec<Cluster>,
    pub decisions: Vec<AutoSpaceDecisionInfo>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct InlineBoxApplicationResult {
    pub clusters: Vec<Cluster>,
    pub advance_by_cluster: HashMap<i32, f32>,
    pub decisions: Vec<InlineBoxDecisionInfo>,
}
pub fn apply_inline_box_spans(
    clusters: &[Cluster],
    spans: &[InlineBoxSpan],
) -> InlineBoxApplicationResult {
    if clusters.is_empty() || spans.is_empty() {
        return InlineBoxApplicationResult {
            clusters: clusters.to_vec(),
            advance_by_cluster: HashMap::new(),
            decisions: Vec::new(),
        };
    }
    let (mut lead, mut trail, mut decisions) = (HashMap::new(), HashMap::new(), Vec::new());
    for s in spans {
        if s.range.start() >= s.range.end() {
            continue;
        }
        let Some((f, l)) = cluster_index_range_for(clusters, s.range) else {
            continue;
        };
        let inline_start = if s.inline_start.is_finite() {
            s.inline_start
        } else {
            log::warn!("invalid inline box start edge; using zero edge");
            0.
        };
        let inline_end = if s.inline_end.is_finite() {
            s.inline_end
        } else {
            log::warn!("invalid inline box end edge; using zero edge");
            0.
        };
        if inline_start != 0. {
            *lead.entry(f).or_insert(0.) += inline_start;
        }
        if inline_end != 0. {
            *trail.entry(l).or_insert(0.) += inline_end;
        }
        decisions.push(InlineBoxDecisionInfo {
            range: s.range,
            inline_start,
            inline_end,
            outer_spacing: s.outer_spacing,
            first_cluster_index: f,
            last_cluster_index: l,
            reason: "InlineBoxBoundaryAdvance",
        });
    }
    let mut advances = HashMap::new();
    let resolved = clusters
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let a = lead.get(&(i as i32)).copied().unwrap_or(0.);
            let b = trail.get(&(i as i32)).copied().unwrap_or(0.);
            let structural = a + b;
            if structural != 0. {
                advances.insert(i as i32, structural);
            }
            if structural == 0. && a == 0. {
                c.clone()
            } else {
                let mut x = c.clone();
                x.advance = (x.advance + structural).max(0.);
                x.leading_layout_advance += a;
                x
            }
        })
        .collect();
    InlineBoxApplicationResult {
        clusters: resolved,
        advance_by_cluster: advances,
        decisions,
    }
}
fn empty_contextual() -> ContextualKinsoku {
    ContextualKinsoku {
        forbidden_line_start_clusters: HashSet::new(),
        unbreakable_ranges: Vec::new(),
        impossible_measure_hang_eligible_clusters: HashSet::new(),
        extendable_hang_ranges: Vec::new(),
        decisions: Vec::new(),
    }
}
fn is_space_run(c: &Cluster) -> bool {
    !c.text.is_empty() && !c.display_text.is_empty() && c.display_text.chars().all(|x| x == ' ')
}
fn is_inline_object_cluster(c: &Cluster) -> bool {
    c.synthetic_kind == Some(super::super::core::layout_model::SyntheticClusterKind::InlineObject)
}
fn is_mandatory_break_cluster(c: &Cluster) -> bool {
    c.synthetic_kind == Some(super::super::core::layout_model::SyntheticClusterKind::MandatoryBreak)
        && c.display_text.is_empty()
}
fn display_char_source_range(c: &Cluster, i: usize) -> TextRange {
    if c.display_text.scalar_len() == c.text.scalar_len() {
        let start = i as i32;
        let end = start + c.display_text.chars().nth(i).map_or(0, |_| 1);
        TextRange::new(c.range.start() + start, c.range.start() + end)
    } else {
        c.range
    }
}
pub(crate) fn mode_for_narrow(c: Option<char>, p: AutoSpacePolicy) -> Option<AutoSpaceMode> {
    c.map(|x| {
        if x.is_ascii_digit() {
            p.cjk_digit
        } else {
            p.cjk_latin
        }
    })
}
fn wide_narrow(a: EastAsianSpacingValue, b: EastAsianSpacingValue) -> bool {
    matches!(
        (a, b),
        (EastAsianSpacingValue::Wide, EastAsianSpacingValue::Narrow)
            | (EastAsianSpacingValue::Narrow, EastAsianSpacingValue::Wide)
    )
}
fn spacing_edges_at(edges: &[EastAsianSpacingEdges], index: usize) -> EastAsianSpacingEdges {
    edges.get(index).copied().unwrap_or_else(|| {
        log::warn!("missing East Asian spacing edge; using neutral edge");
        MISSING_EAST_ASIAN_SPACING_EDGES
    })
}
fn auto_decision(
    c: &Cluster,
    side: AutoSpaceSide,
    role: AutoSpaceBoundaryRole,
    reason: &'static str,
    total: f32,
) -> AutoSpaceDecisionInfo {
    AutoSpaceDecisionInfo {
        cluster_range: c.range,
        side,
        boundary_role: role,
        mode: AutoSpaceMode::Insert,
        characters_affected: 0,
        reduction_per_char: 0.,
        total_reduction: total,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clreq::clreq_profile::{PunctuationGluePlacement, PunctuationWidthPolicy};
    use crate::core::font_face::FontFaceId;
    use crate::core::geometry::text_range;
    use crate::core::text::Text;

    fn textless_display_cluster(display_text: &str, range: TextRange) -> Cluster {
        Cluster::with_display_text(
            range,
            Text::from(""),
            Text::from(display_text),
            FontFaceId::with_resource_id("latin"),
            16.0,
        )
    }

    #[test]
    fn source_empty_display_nonempty_defensive_paths_keep_non_punctuation_safe() {
        let empty = textless_display_cluster("x", text_range(0, 0));
        assert!(!is_space_run(&empty));
        let atoms = punctuation_atoms(
            &empty,
            16.0,
            &PunctuationAtomBuilder::default(),
            &[],
            PunctuationGluePlacement::MainlandSimplified,
            PunctuationWidthPolicy::default(),
        );
        assert!(atoms.is_empty());
    }

    #[test]
    fn source_empty_display_punctuation_uses_cluster_range_for_atom() {
        let mark = textless_display_cluster("，", text_range(4, 4));
        let atoms = punctuation_atoms(
            &mark,
            16.0,
            &PunctuationAtomBuilder::default(),
            &[],
            PunctuationGluePlacement::MainlandSimplified,
            PunctuationWidthPolicy::default(),
        );
        assert_eq!(1, atoms.len());
        assert_eq!(text_range(4, 4), atoms[0].range);
    }

    #[test]
    fn space_run_requires_non_empty_all_space_text() {
        assert!(is_space_run(&Cluster::new(
            text_range(0, 1),
            Text::from(" "),
            FontFaceId::with_resource_id("latin"),
            16.0,
        )));
        assert!(is_space_run(&Cluster::new(
            text_range(0, 2),
            Text::from("  "),
            FontFaceId::with_resource_id("latin"),
            16.0,
        )));
        assert!(!is_space_run(&textless_display_cluster(
            " ",
            text_range(0, 0)
        )));
        assert!(!is_space_run(&Cluster::new(
            text_range(0, 3),
            Text::from("a b"),
            FontFaceId::with_resource_id("latin"),
            16.0,
        )));
        assert!(!is_space_run(&Cluster::new(
            text_range(0, 1),
            Text::from("中"),
            FontFaceId::with_resource_id("cjk"),
            16.0,
        )));
    }
}
