use tiqian::common::HashSet;

use tiqian::core::font_face::FontFaceId;
use tiqian::core::geometry::text_range;
use tiqian::core::int_range::IntRange;
use tiqian::core::layout_model::{Cluster, LineEndReason};
use tiqian::core::text::Text;
use tiqian::layout::kinsoku_rule::KinsokuRule;
use tiqian::layout::line_breaker::{GreedyLineBreaker, LineBreaker, LineBreakerConfig};
use tiqian::layout::line_optimization::{RepairKind, RepairOption, RepairRejection};
use tiqian::layout::progressive_break_decisions::{ShrinkChannel, ShrinkOpportunity};

fn cluster(start: i32, end: i32, text: &str, advance: f32) -> Cluster {
    Cluster::new(
        text_range(start, end),
        Text::from(text),
        FontFaceId::with_resource_id("test"),
        advance,
    )
}

fn break_lines(
    clusters: &[Cluster],
    max_width: f32,
    config: LineBreakerConfig,
) -> tiqian::layout::line_optimization::LineSolution {
    GreedyLineBreaker::default().break_lines(clusters, clusters, max_width, &config)
}

#[test]
fn empty_input_produces_no_lines() {
    let solution = break_lines(&[], 100.0, LineBreakerConfig::default());
    assert!(solution.lines.is_empty());
}

#[test]
fn single_cluster_fits_on_one_line() {
    let clusters = vec![cluster(0, 1, "中", 16.0)];
    let solution = break_lines(&clusters, 64.0, LineBreakerConfig::default());

    assert_eq!(1, solution.lines.len());
    let line = &solution.lines[0];
    assert_eq!(IntRange::new(0, 0), line.cluster_range);
    assert_eq!(text_range(0, 1), line.source_range);
    assert_eq!(16.0, line.natural_width);
    assert_eq!(16.0, line.adjusted_width);
}

#[test]
fn fills_line_until_overflow_then_starts_new_line() {
    let clusters: Vec<_> = (0..5)
        .map(|index| cluster(index, index + 1, "x", 16.0))
        .collect();
    let solution = break_lines(&clusters, 48.0, LineBreakerConfig::default());

    assert_eq!(2, solution.lines.len());
    assert_eq!(IntRange::new(0, 2), solution.lines[0].cluster_range);
    assert_eq!(48.0, solution.lines[0].adjusted_width);
    assert_eq!(IntRange::new(3, 4), solution.lines[1].cluster_range);
    assert_eq!(32.0, solution.lines[1].adjusted_width);
}

#[test]
fn natural_and_adjusted_widths_track_independently() {
    let natural = vec![cluster(0, 1, "，", 16.0), cluster(1, 2, "。", 16.0)];
    let adjusted = vec![cluster(0, 1, "，", 16.0), cluster(1, 2, "。", 12.0)];
    let solution = GreedyLineBreaker::default().break_lines(
        &natural,
        &adjusted,
        64.0,
        &LineBreakerConfig::default(),
    );

    assert_eq!(32.0, solution.lines[0].natural_width);
    assert_eq!(28.0, solution.lines[0].adjusted_width);
}

#[test]
fn cluster_wider_than_max_width_gets_its_own_line_rather_than_stalling() {
    let clusters = vec![cluster(0, 1, "中", 16.0), cluster(1, 8, "English", 112.0)];
    let solution = break_lines(&clusters, 80.0, LineBreakerConfig::default());

    assert_eq!(2, solution.lines.len());
    assert_eq!(IntRange::new(0, 0), solution.lines[0].cluster_range);
    assert_eq!(IntRange::new(1, 1), solution.lines[1].cluster_range);
    assert_eq!(112.0, solution.lines[1].adjusted_width);
}

#[test]
fn kinsoku_carries_previous_when_push_in_capacity_cannot_cover_overflow() {
    let clusters = vec![
        cluster(0, 1, "a", 16.0),
        cluster(1, 2, "b", 16.0),
        cluster(2, 3, "c", 16.0),
        cluster(3, 4, "。", 16.0),
    ];
    let config = LineBreakerConfig {
        shrink_opportunities: vec![ShrinkOpportunity::new(
            3,
            6,
            4.0,
            ShrinkChannel::TrailingGlue,
        )],
        ..Default::default()
    };
    let solution = break_lines(&clusters, 59.0, config);

    assert_eq!(2, solution.lines.len());
    assert_eq!(IntRange::new(0, 1), solution.lines[0].cluster_range);
    assert_eq!(IntRange::new(2, 3), solution.lines[1].cluster_range);
    assert!(matches!(
        solution.lines[1].repair,
        Some(RepairOption::CarryPrevious { .. })
    ));
    assert_eq!(2, solution.lines[1].repair_candidates.len());
    assert_eq!(
        RepairKind::PushIn,
        solution.lines[1].repair_candidates[0].kind
    );
    assert!(!solution.lines[1].repair_candidates[0].accepted);
    assert_eq!(
        Some(RepairRejection::InsufficientCapacity),
        solution.lines[1].repair_candidates[0].rejection_reason
    );
    assert_eq!(
        RepairKind::CarryPrevious,
        solution.lines[1].repair_candidates[1].kind
    );
    assert!(solution.lines[1].repair_candidates[1].accepted);
}

#[test]
fn kinsoku_pushes_forbidden_punctuation_into_previous_line_when_glue_covers_overflow() {
    let clusters = vec![
        cluster(0, 1, "a", 16.0),
        cluster(1, 2, "b", 16.0),
        cluster(2, 3, "c", 16.0),
        cluster(3, 4, "。", 16.0),
    ];
    let config = LineBreakerConfig {
        shrink_opportunities: vec![ShrinkOpportunity::new(
            3,
            6,
            4.0,
            ShrinkChannel::TrailingGlue,
        )],
        ..Default::default()
    };
    let solution = break_lines(&clusters, 60.0, config);

    assert_eq!(1, solution.lines.len());
    let line = &solution.lines[0];
    assert_eq!(IntRange::new(0, 3), line.cluster_range);
    assert_eq!(64.0, line.natural_width);
    assert_eq!(60.0, line.adjusted_width);
    let Some(RepairOption::PushIn {
        offender_cluster_index,
        total_shrink,
        total_available_capacity,
        allocations,
        ..
    }) = &line.repair
    else {
        panic!("expected PushIn repair")
    };
    assert_eq!(3, *offender_cluster_index);
    assert_eq!(4.0, *total_shrink);
    assert_eq!(4.0, *total_available_capacity);
    assert_eq!(
        vec![3],
        allocations
            .iter()
            .map(|allocation| allocation.cluster_index)
            .collect::<Vec<_>>()
    );
    assert_eq!(2.0, solution.total_badness);
}

#[test]
fn leave_ragged_when_carry_previous_would_overflow() {
    let clusters = vec![
        cluster(0, 1, "a", 16.0),
        cluster(1, 2, "b", 16.0),
        cluster(2, 3, "c", 16.0),
        cluster(3, 4, "d", 16.0),
        cluster(4, 5, "。", 16.0),
        cluster(5, 6, "e", 16.0),
        cluster(6, 7, "f", 16.0),
        cluster(7, 8, "g", 16.0),
    ];
    let solution = break_lines(&clusters, 64.0, LineBreakerConfig::default());

    assert_eq!(IntRange::new(4, 7), solution.lines[1].cluster_range);
    assert!(matches!(
        solution.lines[1].repair,
        Some(RepairOption::LeaveRagged { .. })
    ));
    assert_eq!(3, solution.lines[1].repair_candidates.len());
    assert_eq!(
        Some(RepairRejection::CarryOverflows),
        solution.lines[1].repair_candidates[1].rejection_reason
    );
    assert_eq!(20.0, solution.total_badness);
}

#[test]
fn kinsoku_leave_ragged_when_prev_line_is_single_cluster() {
    let clusters = vec![cluster(0, 7, "English", 112.0), cluster(7, 8, "。", 16.0)];
    let solution = break_lines(&clusters, 64.0, LineBreakerConfig::default());

    assert_eq!(2, solution.lines.len());
    assert!(matches!(
        solution.lines[1].repair,
        Some(RepairOption::LeaveRagged { .. })
    ));
    assert_eq!(20.0, solution.total_badness);
}

struct NeverForbiddenKinsoku;

impl KinsokuRule for NeverForbiddenKinsoku {
    fn forbidden_at_line_start(&self, _: &Cluster) -> bool {
        false
    }

    fn forbidden_at_line_end(&self, _: &Cluster) -> bool {
        false
    }
}

#[test]
fn custom_kinsoku_rule_overrides_default() {
    let breaker = GreedyLineBreaker::new(Box::new(NeverForbiddenKinsoku), 2, 10, 20);
    let clusters = vec![
        cluster(0, 1, "a", 16.0),
        cluster(1, 2, "b", 16.0),
        cluster(2, 3, "c", 16.0),
        cluster(3, 4, "。", 16.0),
    ];
    let solution = breaker.break_lines(&clusters, &clusters, 48.0, &LineBreakerConfig::default());

    assert_eq!(2, solution.lines.len());
    assert_eq!(None, solution.lines[1].repair);
    assert_eq!(0.0, solution.total_badness);
}

#[test]
fn misaligned_cluster_lists_use_the_common_prefix() {
    let natural = vec![cluster(0, 1, "中", 16.0), cluster(1, 2, "文", 16.0)];
    let adjusted = vec![cluster(0, 1, "中", 16.0)];
    let solution = GreedyLineBreaker::default().break_lines(
        &natural,
        &adjusted,
        100.0,
        &LineBreakerConfig::default(),
    );
    assert_eq!(1, solution.lines.len());
    assert_eq!(IntRange::new(0, 1), solution.lines[0].cluster_range);
}

#[test]
fn hangs_pause_stop_past_measure_when_enabled_and_push_in_cannot_fit() {
    let clusters = vec![
        cluster(0, 1, "a", 16.0),
        cluster(1, 2, "b", 16.0),
        cluster(2, 3, "c", 16.0),
        cluster(3, 4, "d", 16.0),
        cluster(4, 5, "。", 16.0),
    ];
    let config = LineBreakerConfig {
        hangable_clusters: HashSet::from([4]),
        ..Default::default()
    };
    let solution = break_lines(&clusters, 64.0, config);

    assert_eq!(1, solution.lines.len());
    assert_eq!(IntRange::new(0, 4), solution.lines[0].cluster_range);
    assert_eq!(Some(4), solution.lines[0].hanging_cluster_index());
    assert_eq!(64.0, solution.lines[0].adjusted_width);
    assert!(matches!(
        solution.lines[0].repair,
        Some(RepairOption::Hang { .. })
    ));
}

#[test]
fn does_not_hang_when_disabled() {
    let clusters = vec![
        cluster(0, 1, "a", 16.0),
        cluster(1, 2, "b", 16.0),
        cluster(2, 3, "c", 16.0),
        cluster(3, 4, "d", 16.0),
        cluster(4, 5, "。", 16.0),
    ];
    let solution = break_lines(&clusters, 64.0, LineBreakerConfig::default());

    assert_eq!(2, solution.lines.len());
    assert_eq!(None, solution.lines[0].hanging_cluster_index());
    assert!(matches!(
        solution.lines[1].repair,
        Some(RepairOption::CarryPrevious { .. })
    ));
}

#[test]
fn push_in_still_preferred_over_hang_when_glue_covers() {
    let clusters = vec![
        cluster(0, 1, "a", 16.0),
        cluster(1, 2, "b", 16.0),
        cluster(2, 3, "c", 16.0),
        cluster(3, 4, "。", 16.0),
    ];
    let config = LineBreakerConfig {
        shrink_opportunities: vec![ShrinkOpportunity::new(
            3,
            6,
            8.0,
            ShrinkChannel::TrailingGlue,
        )],
        hangable_clusters: HashSet::from([3]),
        ..Default::default()
    };
    let solution = break_lines(&clusters, 60.0, config);

    assert_eq!(1, solution.lines.len());
    assert_eq!(None, solution.lines[0].hanging_cluster_index());
    assert!(matches!(
        solution.lines[0].repair,
        Some(RepairOption::PushIn { .. })
    ));
}

#[test]
fn retreats_break_so_line_does_not_end_on_opening_mark() {
    let clusters = vec![
        cluster(0, 1, "中", 16.0),
        cluster(1, 2, "中", 16.0),
        cluster(2, 3, "（", 16.0),
        cluster(3, 4, "中", 16.0),
        cluster(4, 5, "中", 16.0),
    ];
    let config = LineBreakerConfig {
        forbidden_line_end_clusters: HashSet::from([2]),
        ..Default::default()
    };
    let solution = break_lines(&clusters, 48.0, config);

    assert_eq!(IntRange::new(0, 1), solution.lines[0].cluster_range);
    assert_eq!(IntRange::new(2, 4), solution.lines[1].cluster_range);
    assert!(matches!(
        solution.lines[0].repair,
        Some(RepairOption::CarryNext {
            moved_cluster_index: 2,
            ..
        })
    ));
}

#[test]
fn keeps_opener_at_line_end_when_it_is_the_line_sole_cluster() {
    let clusters = vec![
        cluster(0, 1, "（", 16.0),
        cluster(1, 2, "中", 16.0),
        cluster(2, 3, "中", 16.0),
    ];
    let config = LineBreakerConfig {
        forbidden_line_end_clusters: HashSet::from([0]),
        ..Default::default()
    };
    let solution = break_lines(&clusters, 16.0, config);

    assert_eq!(IntRange::new(0, 0), solution.lines[0].cluster_range);
    assert_eq!(None, solution.lines[0].repair);
}

#[test]
fn push_in_consumes_word_space_before_mid_line_punct_glue() {
    let clusters = vec![
        cluster(0, 1, "A", 32.0),
        cluster(1, 2, " ", 16.0),
        cluster(2, 3, "B", 32.0),
        cluster(3, 4, "、", 16.0),
        cluster(4, 5, "中", 16.0),
        cluster(5, 6, "。", 16.0),
    ];
    let config = LineBreakerConfig {
        shrink_opportunities: vec![
            ShrinkOpportunity::new(1, 2, 12.0, ShrinkChannel::RawAdvance),
            ShrinkOpportunity::new(3, 6, 8.0, ShrinkChannel::TrailingGlue),
            ShrinkOpportunity::new(5, 4, 8.0, ShrinkChannel::TrailingGlue),
        ],
        ..Default::default()
    };
    let solution = break_lines(&clusters, 112.0, config);

    assert_eq!(1, solution.lines.len());
    let Some(RepairOption::PushIn {
        total_shrink,
        allocations,
        ..
    }) = &solution.lines[0].repair
    else {
        panic!("expected PushIn repair")
    };
    assert_eq!(16.0, *total_shrink);
    assert_eq!(
        vec![5, 1],
        allocations
            .iter()
            .map(|allocation| allocation.cluster_index)
            .collect::<Vec<_>>()
    );
    assert_eq!(8.0, allocations[0].shrink);
    assert_eq!(8.0, allocations[1].shrink);
    assert_eq!(ShrinkChannel::RawAdvance, allocations[1].channel);
    assert!(
        allocations
            .iter()
            .all(|allocation| allocation.cluster_index != 3)
    );
}

#[test]
fn mandatory_break_closes_line_and_preserves_trailing_empty_line() {
    let clusters = vec![
        cluster(0, 1, "中", 16.0),
        Cluster::with_display_text(
            text_range(1, 2),
            Text::from("\n"),
            Text::new(),
            FontFaceId::with_resource_id("test"),
            0.0,
        ),
    ];
    let config = LineBreakerConfig {
        hard_break_after_clusters: HashSet::from([1]),
        ..Default::default()
    };
    let solution = break_lines(&clusters, 160.0, config);

    assert_eq!(2, solution.lines.len());
    assert_eq!(IntRange::new(0, 1), solution.lines[0].cluster_range);
    assert_eq!(LineEndReason::MandatoryBreak, solution.lines[0].end_reason);
    assert_eq!(text_range(2, 2), solution.lines[1].source_range);
    assert_eq!(LineEndReason::ParagraphEnd, solution.lines[1].end_reason);
}

#[test]
fn mandatory_break_blocks_kinsoku_repair_across_boundary() {
    let clusters = vec![
        cluster(0, 1, "中", 16.0),
        Cluster::with_display_text(
            text_range(1, 2),
            Text::from("\n"),
            Text::new(),
            FontFaceId::with_resource_id("test"),
            0.0,
        ),
        cluster(2, 3, "。", 16.0),
    ];
    let config = LineBreakerConfig {
        hard_break_after_clusters: HashSet::from([1]),
        ..Default::default()
    };
    let solution = break_lines(&clusters, 160.0, config);

    assert_eq!(2, solution.lines.len());
    assert_eq!(IntRange::new(0, 1), solution.lines[0].cluster_range);
    assert_eq!(IntRange::new(2, 2), solution.lines[1].cluster_range);
    assert_eq!(None, solution.lines[1].repair);
}
