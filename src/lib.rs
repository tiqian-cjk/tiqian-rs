//! Strict Kotlin-to-Rust translation crate for Tiqian.
//!
//! Translation modules are added only after their corresponding Kotlin source
//! files and direct dependencies have been mapped.

#![cfg_attr(not(feature = "runtime-std"), no_std)]

extern crate alloc;

/// 根据主库实际启用的 `debug-info` feature，原样展开开启或关闭诊断时的表达式。
///
/// Cargo 可能跨 crate 合并主库的 feature，使主库与调用方自身的 feature 状态不同。
/// 由主库选择宏定义可保持调用表达式与主库 API 一致，未选中的表达式会被裁剪。
#[cfg(feature = "debug-info")]
#[macro_export]
macro_rules! with_debug_info {
    ($enabled_expr:expr, $disabled_expr:expr $(,)?) => {
        $enabled_expr
    };
}

/// 根据主库实际启用的 `debug-info` feature，原样展开开启或关闭诊断时的表达式。
///
/// Cargo 可能跨 crate 合并主库的 feature，使主库与调用方自身的 feature 状态不同。
/// 由主库选择宏定义可保持调用表达式与主库 API 一致，未选中的表达式会被裁剪。
#[cfg(not(feature = "debug-info"))]
#[macro_export]
macro_rules! with_debug_info {
    ($enabled_expr:expr, $disabled_expr:expr $(,)?) => {
        $disabled_expr
    };
}

#[path = "api/mod.rs"]
pub mod api;
pub mod common;

#[cfg(feature = "editing")]
pub mod editing;

pub mod core {
    pub mod east_asian_spacing;
    pub mod east_asian_spacing_data;
    pub mod fitted_line_pattern_geometry;
    pub mod font_face;
    pub mod geometry;
    pub mod int_range;
    pub mod layout_interaction_index;
    pub mod layout_model;
    pub mod layout_paint_bounds;
    pub mod layout_queries;
    pub mod layout_result_replay_index;
    pub mod source_interaction_boundaries;
    pub mod text;
    pub mod text_model;
    pub mod unicode_script_evidence;
    pub mod unicode_word_character;
    pub mod units;
}

pub mod clreq {
    pub mod bopomofo_reading;
    pub mod clreq_profile;
    pub mod number_symbol_cohesion;
}

pub mod font {
    pub mod font_metrics;
    pub mod font_policy;
    pub mod unicode_emoji_style_variation_data;
}

pub mod linebreak {
    pub mod english_hyphenation;
    pub mod hyphenation;
    pub mod line_break;
    pub mod uax14;
    pub mod unicode_punctuation_line_break;
}

pub mod shaping {
    pub mod font_backend;
    pub mod replayable_font_backend;
    pub mod text_shaper;
}

pub mod layout {
    pub mod annotation_geometry_stage;
    pub mod cluster_role_resolution;
    pub mod contextual_dash_ellipsis_role_resolver;
    pub mod contextual_quote_role_resolver;
    pub mod default_hyphenator;
    pub mod ellipsis;
    pub mod justifier;
    pub mod kinsoku_rule;
    pub mod layout_assembly_stage;
    #[cfg(feature = "debug-info")]
    pub mod layout_debug_assembly;
    pub mod line_adjustment_stage;
    pub mod line_break_planning_stage;
    pub mod line_breaker;
    pub mod line_geometry_stage;
    pub mod line_measurement;
    pub mod line_optimization;
    pub mod line_repair;
    pub mod paragraph_dp_line_breaker;
    pub mod paragraph_layout_engine;
    pub mod paragraph_shaping_stage;
    pub mod progressive_break_decisions;
    pub mod punctuation_geometry_ledger;
    pub mod punctuation_geometry_stage;
    pub mod punctuation_model;
    pub mod quote_pair_analyzer;
    pub mod unicode_punctuation_boundary_resolver;
    pub mod white_space;
    pub mod width_independent_annotation_cache;
}
