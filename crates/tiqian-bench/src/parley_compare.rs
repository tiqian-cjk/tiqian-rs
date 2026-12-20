//! 直接比较 `tiqian` 与 crates.io `parley` 的等价基准核心。
//!
//! 计时通过 `parley-compare-bench` 运行，分配统计通过 `parley-compare-count` 运行，
//! 避免分配器计数干扰正式耗时。

use std::alloc::{GlobalAlloc, Layout as AllocLayout, System};
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parley::fontique::{Blob, Collection, CollectionOptions, FontInfoOverride, SourceCache};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, Layout, LayoutContext, LineHeight,
    StyleProperty,
};
use tiqian::api::{ParagraphBuilder, ParagraphLayoutEngine, ParagraphLayoutEngineBuilder};
use tiqian::core::font_face::FontFaceId;
use tiqian::core::geometry::LayoutConstraints;
use tiqian::core::layout_model::LayoutResult;
use tiqian::core::text_model::{LayoutInput, LineLengthGrid, ParagraphStyle, TextStyle};
use tiqian::core::units::Ic;
use tiqian::font::font_metrics::FontMetricsRequest;
use tiqian::font::font_policy::RawFontMetrics;
use tiqian::layout::line_breaker::GreedyLineBreaker;
use tiqian::shaping::font_backend::{FontBackend, FontBackendRequest, FontBackendShapingResult};
use tiqian::shaping::replayable_font_backend::{
    FontBackendCapabilityReport, ReplayableFontCatalog, ReplayableFontFaceDescriptor,
};
use tiqian_demo::font_backend::DemoFontCatalog;

const FONT_SIZE: f32 = 16.0;
const LINE_HEIGHT: f32 = 26.0;
const BASE_WIDTH: f32 = 480.0;
const RESIZE_WIDTHS: [f32; 3] = [320.0, 640.0, 480.0];
const ROUNDS: usize = 4;
const BATCHES: usize = 7;
const TARGET_BATCH: Duration = Duration::from_millis(3);

const CJK_BYTES: &[u8] = include_bytes!("../../tiqian-demo/resources/fonts/SourceHanSansSC-VF.otf");
const LATIN_BYTES: &[u8] = include_bytes!("../../tiqian-demo/resources/fonts/InterVariable.ttf");
const BODY: &str = include_str!("../fixtures/m4-body.txt");

// ---------------------------------------------------------------------------
// 仅在计数二进制中安装的全局分配器
// ---------------------------------------------------------------------------

static ALLOC_CALLS: AtomicUsize = AtomicUsize::new(0);
static REALLOC_CALLS: AtomicUsize = AtomicUsize::new(0);
static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);
static FREED_BYTES: AtomicUsize = AtomicUsize::new(0);
static LIVE_BYTES: AtomicIsize = AtomicIsize::new(0);
static PEAK_BYTES: AtomicIsize = AtomicIsize::new(0);

/// 统计 Rust 全局分配器的分配器；计时二进制不安装它，直接使用系统分配器。
pub struct CountingAllocator;

fn record_alloc(size: usize) {
    ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
    ALLOCATED_BYTES.fetch_add(size, Ordering::Relaxed);
    let live = LIVE_BYTES.fetch_add(size as isize, Ordering::Relaxed) + size as isize;
    PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
}

fn record_free(size: usize) {
    FREED_BYTES.fetch_add(size, Ordering::Relaxed);
    LIVE_BYTES.fetch_sub(size as isize, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: AllocLayout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            record_alloc(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: AllocLayout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            record_alloc(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: AllocLayout) {
        record_free(layout.size());
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: AllocLayout, new_size: usize) -> *mut u8 {
        REALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        let result = unsafe { System.realloc(ptr, layout, new_size) };
        if !result.is_null() {
            ALLOCATED_BYTES.fetch_add(new_size, Ordering::Relaxed);
            FREED_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
            let delta = new_size as isize - layout.size() as isize;
            let live = LIVE_BYTES.fetch_add(delta, Ordering::Relaxed) + delta;
            PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
        }
        result
    }
}

#[derive(Clone, Copy)]
struct AllocWindow {
    live_before: isize,
}

struct AllocDelta {
    alloc_calls: usize,
    realloc_calls: usize,
    allocated_bytes: usize,
    window_live_bytes: usize,
    peak_bytes: isize,
    net_bytes: isize,
}

fn begin_alloc_window() -> AllocWindow {
    let live_before = LIVE_BYTES.load(Ordering::Relaxed);
    ALLOC_CALLS.store(0, Ordering::Relaxed);
    REALLOC_CALLS.store(0, Ordering::Relaxed);
    ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    FREED_BYTES.store(0, Ordering::Relaxed);
    PEAK_BYTES.store(live_before, Ordering::Relaxed);
    AllocWindow { live_before }
}

fn finish_alloc_window(window: AllocWindow) -> AllocDelta {
    let live_after = LIVE_BYTES.load(Ordering::Relaxed);
    let peak = PEAK_BYTES.load(Ordering::Relaxed).max(window.live_before);
    let allocated_bytes = ALLOCATED_BYTES.load(Ordering::Relaxed);
    let freed_bytes = FREED_BYTES.load(Ordering::Relaxed);
    AllocDelta {
        alloc_calls: ALLOC_CALLS.load(Ordering::Relaxed),
        realloc_calls: REALLOC_CALLS.load(Ordering::Relaxed),
        allocated_bytes,
        window_live_bytes: allocated_bytes.saturating_sub(freed_bytes),
        peak_bytes: peak - window.live_before,
        net_bytes: live_after - window.live_before,
    }
}

// ---------------------------------------------------------------------------
// tiqian 字体后端包装：只用于计数，统计 shape / metrics 调用次数
// ---------------------------------------------------------------------------

#[derive(Default)]
struct BackendCounts {
    shapes: AtomicUsize,
    metrics: AtomicUsize,
}

impl BackendCounts {
    fn reset(&self) {
        self.shapes.store(0, Ordering::Relaxed);
        self.metrics.store(0, Ordering::Relaxed);
    }

    fn read(&self) -> (usize, usize) {
        (
            self.shapes.load(Ordering::Relaxed),
            self.metrics.load(Ordering::Relaxed),
        )
    }
}

struct ObservedBackend {
    inner: DemoFontCatalog,
    counts: Arc<BackendCounts>,
}

impl ObservedBackend {
    fn new(inner: DemoFontCatalog, counts: Arc<BackendCounts>) -> Self {
        Self { inner, counts }
    }
}

impl ReplayableFontCatalog for ObservedBackend {
    fn faces(&self) -> &[ReplayableFontFaceDescriptor] {
        self.inner.faces()
    }

    fn capability_report(&self) -> &FontBackendCapabilityReport {
        self.inner.capability_report()
    }

    fn face(&self, id: &FontFaceId) -> Option<&ReplayableFontFaceDescriptor> {
        self.inner.face(id)
    }
}

impl FontBackend for ObservedBackend {
    fn shape(&self, request: &FontBackendRequest) -> FontBackendShapingResult {
        self.counts.shapes.fetch_add(1, Ordering::Relaxed);
        self.inner.shape(request)
    }

    fn metrics(&self, request: &FontMetricsRequest) -> RawFontMetrics {
        self.counts.metrics.fetch_add(1, Ordering::Relaxed);
        self.inner.metrics(request)
    }
}

// ---------------------------------------------------------------------------
// 输入与两侧运行时
// ---------------------------------------------------------------------------

struct Case {
    name: &'static str,
    text: String,
    parley_family: &'static str,
    tiqian_families: Vec<&'static str>,
    latin_ranges: Vec<std::ops::Range<usize>>,
}

fn build_cases() -> Vec<Case> {
    let body = BODY.trim();
    let long = body.repeat(4);
    let latin = "The quick brown fox jumps over the lazy dog. ".repeat(10);
    let tabbed = format!("中\t{body}");
    // 正文中的可打印 ASCII 按 DemoFontCatalog 的西文角色使用 Inter。
    let latin_ranges = |text: &str| {
        let mut ranges = Vec::new();
        let mut start = None;
        for (index, ch) in text.char_indices().chain([(text.len(), '\0')]) {
            if (' '..='~').contains(&ch) {
                start.get_or_insert(index);
            } else if let Some(first) = start.take() {
                ranges.push(first..index);
            }
        }
        ranges
    };
    let fallback = "中文Rust排版".to_owned();
    vec![
        Case {
            name: "label",
            latin_ranges: Vec::new(),
            text: "开始游戏".to_owned(),
            parley_family: "Source Han Sans SC",
            tiqian_families: vec!["Source Han Sans SC"],
        },
        Case {
            name: "quote",
            latin_ranges: Vec::new(),
            text: "他说：“今天的天气真不错。”".to_owned(),
            parley_family: "Source Han Sans SC",
            tiqian_families: vec!["Source Han Sans SC"],
        },
        Case {
            name: "body",
            latin_ranges: latin_ranges(body),
            text: body.to_owned(),
            parley_family: "Source Han Sans SC",
            tiqian_families: vec!["Source Han Sans SC"],
        },
        Case {
            name: "long",
            latin_ranges: latin_ranges(&long),
            text: long,
            parley_family: "Source Han Sans SC",
            tiqian_families: vec!["Source Han Sans SC"],
        },
        Case {
            name: "latin",
            latin_ranges: Vec::new(),
            text: latin,
            parley_family: "Inter",
            tiqian_families: vec!["Inter"],
        },
        Case {
            name: "tab",
            latin_ranges: latin_ranges(&tabbed),
            text: tabbed,
            parley_family: "Source Han Sans SC",
            tiqian_families: vec!["Source Han Sans SC"],
        },
        Case {
            name: "fallback",
            latin_ranges: Vec::new(),
            text: fallback,
            parley_family: "Inter, 'Source Han Sans SC'",
            tiqian_families: vec!["Inter", "Source Han Sans SC"],
        },
    ]
}

fn tiqian_text_style(case: &Case) -> TextStyle {
    TextStyle::builder()
        .font_families(
            case.tiqian_families
                .iter()
                .map(|family| (*family).to_owned())
                .collect(),
        )
        .font_size(FONT_SIZE)
        .locale("zh-Hans".to_owned())
        .build()
}

fn tiqian_paragraph_style() -> ParagraphStyle {
    ParagraphStyle::builder()
        .line_height(Some(LINE_HEIGHT))
        .first_line_indent(Some(Ic::ZERO))
        .line_length_grid(LineLengthGrid::with_enabled(false))
        .build()
}

fn build_tiqian_input(
    case: &Case,
    style: &TextStyle,
    paragraph_style: &ParagraphStyle,
    width: f32,
) -> LayoutInput {
    let mut builder = ParagraphBuilder::new(LayoutConstraints::with_defaults(width));
    builder.text_style(style.clone());
    builder.paragraph_style(paragraph_style.clone());
    builder.push(&case.text);
    builder
        .build()
        .expect("benchmark paragraph input must be valid")
}

struct TiqianRuntime {
    style: TextStyle,
    paragraph_style: ParagraphStyle,
    resize_templates: [LayoutInput; 3],
    base: LayoutInput,
    zero: LayoutInput,
    unbounded: LayoutInput,
}

impl TiqianRuntime {
    fn new(case: &Case) -> Self {
        let style = tiqian_text_style(case);
        let paragraph_style = tiqian_paragraph_style();
        let resize_templates =
            RESIZE_WIDTHS.map(|width| build_tiqian_input(case, &style, &paragraph_style, width));
        let base = build_tiqian_input(case, &style, &paragraph_style, BASE_WIDTH);
        let zero = build_tiqian_input(case, &style, &paragraph_style, 0.0);
        let unbounded = build_tiqian_input(case, &style, &paragraph_style, f32::MAX);
        Self {
            style,
            paragraph_style,
            resize_templates,
            base,
            zero,
            unbounded,
        }
    }

    fn template(&self, phase: Phase, step: usize) -> &LayoutInput {
        match phase {
            Phase::Resize => &self.resize_templates[step % RESIZE_WIDTHS.len()],
            Phase::Same | Phase::Reuse | Phase::First => &self.base,
            Phase::Zero => &self.zero,
            Phase::Unbounded => &self.unbounded,
        }
    }
}

fn plain_tiqian_engine(catalog: &DemoFontCatalog) -> ParagraphLayoutEngine {
    ParagraphLayoutEngineBuilder::new(Box::new(catalog.clone()))
        .line_breaker(Box::new(GreedyLineBreaker::default()))
        .build()
}

fn observed_tiqian_engine(
    catalog: &DemoFontCatalog,
    counts: Arc<BackendCounts>,
) -> ParagraphLayoutEngine {
    ParagraphLayoutEngineBuilder::new(Box::new(ObservedBackend::new(catalog.clone(), counts)))
        .line_breaker(Box::new(GreedyLineBreaker::default()))
        .build()
}

struct ParleyEnv {
    font_cx: FontContext,
    layout_cx: LayoutContext<()>,
}

impl ParleyEnv {
    fn new() -> Self {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        collection.register_fonts(
            Blob::from(CJK_BYTES.to_vec()),
            Some(FontInfoOverride {
                family_name: Some("Source Han Sans SC"),
                ..Default::default()
            }),
        );
        collection.register_fonts(
            Blob::from(LATIN_BYTES.to_vec()),
            Some(FontInfoOverride {
                family_name: Some("Inter"),
                ..Default::default()
            }),
        );
        assert!(collection.family_id("Source Han Sans SC").is_some());
        assert!(collection.family_id("Inter").is_some());
        let font_cx = FontContext {
            collection,
            source_cache: SourceCache::default(),
        };
        Self {
            font_cx,
            layout_cx: LayoutContext::new(),
        }
    }

    fn build_layout(&mut self, case: &Case, width: f32) -> Layout<()> {
        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, &case.text, 1.0, true);
        builder.push_default(StyleProperty::FontFamily(FontFamily::from(
            case.parley_family,
        )));
        builder.push_default(StyleProperty::FontSize(FONT_SIZE));
        builder.push_default(StyleProperty::LineHeight(LineHeight::Absolute(LINE_HEIGHT)));
        builder.push_default(StyleProperty::Locale(Some(
            "zh-Hans".parse().expect("valid locale"),
        )));
        for range in &case.latin_ranges {
            builder.push(
                StyleProperty::FontFamily(FontFamily::from("Inter")),
                range.clone(),
            );
        }
        let mut layout = builder.build(&case.text);
        Self::reflow_layout(&mut layout, width);
        layout
    }

    fn reflow_layout(layout: &mut Layout<()>, width: f32) {
        layout.break_all_lines(Some(width));
        layout.align(Alignment::Start, AlignmentOptions::default());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    First,
    Resize,
    Same,
    Reuse,
    Zero,
    Unbounded,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Resize => "resize",
            Self::Same => "same",
            Self::Reuse => "reuse",
            Self::Zero => "zero",
            Self::Unbounded => "unbounded",
        }
    }
}

fn phases_for(case: &Case) -> &'static [Phase] {
    if case.name == "body" {
        &[
            Phase::First,
            Phase::Resize,
            Phase::Same,
            Phase::Reuse,
            Phase::Zero,
            Phase::Unbounded,
        ]
    } else {
        &[Phase::First, Phase::Resize, Phase::Same]
    }
}

// ---------------------------------------------------------------------------
// 几何检查与签名
// ---------------------------------------------------------------------------

type LineSignature = Vec<(usize, u32)>;

fn tiqian_signature(result: &LayoutResult) -> LineSignature {
    result
        .lines
        .iter()
        .map(|line| {
            (
                line.range.end().value() as usize,
                line.visual_width.to_bits(),
            )
        })
        .collect()
}

fn parley_signature(layout: &Layout<()>) -> LineSignature {
    layout
        .lines()
        .map(|line| (line.text_range().end, line.metrics().advance.to_bits()))
        .collect()
}

fn tiqian_glyph_count(result: &LayoutResult) -> usize {
    result
        .glyph_runs
        .iter()
        .map(|run| run.glyphs.len())
        .sum::<usize>()
}

fn parley_glyph_count(layout: &Layout<()>) -> usize {
    let mut count = 0usize;
    for line in layout.lines() {
        for run in line.runs() {
            for cluster in run.visual_clusters() {
                count += cluster.glyphs().count();
            }
        }
    }
    count
}

fn verify_tiqian(result: &LayoutResult, expected_scalars: usize, label: &str) {
    let mut end = 0usize;
    for line in &result.lines {
        assert_eq!(
            line.range.start().value() as usize,
            end,
            "tiqian line coverage gap in {label}"
        );
        end = line.range.end().value() as usize;
    }
    assert_eq!(
        end, expected_scalars,
        "tiqian did not cover all scalars in {label}"
    );
    eprintln!(
        "verify tiqian {label} scalars={} lines={} clusters={} glyphs={} width={:.3} height={:.3}",
        expected_scalars,
        result.lines.len(),
        result.clusters.len(),
        tiqian_glyph_count(result),
        result.size.width,
        result.size.height
    );
}

fn verify_parley(layout: &Layout<()>, expected_bytes: usize, label: &str) {
    let mut end = 0usize;
    for line in layout.lines() {
        assert_eq!(
            line.text_range().start,
            end,
            "parley line coverage gap in {label}"
        );
        end = line.text_range().end;
    }
    assert_eq!(
        end, expected_bytes,
        "parley did not cover all bytes in {label}"
    );
    eprintln!(
        "verify parley {label} bytes={} lines={} glyphs={} width={:.3} height={:.3}",
        expected_bytes,
        layout.len(),
        parley_glyph_count(layout),
        layout.width(),
        layout.height()
    );
}

fn warm_and_verify(
    case: &Case,
    runtime: &TiqianRuntime,
    tiqian_engine: &mut ParagraphLayoutEngine,
    parley_layout: &mut Layout<()>,
) -> (LineSignature, LineSignature) {
    let initial_tiqian = tiqian_engine.layout(black_box(runtime.base.clone()));
    // 对照真实命中的字体，避免只核对注册表就假定混排字体一致。
    let text = &initial_tiqian.input.content.text;
    let mut faces = vec![None; case.text.len()];
    for run in &initial_tiqian.glyph_runs {
        let start = text.utf8_byte_index_at(run.range.start()).unwrap();
        let end = text.utf8_byte_index_at(run.range.end()).unwrap();
        faces[start..end].fill(Some(run.font_face.resource_id()));
    }
    for line in parley_layout.lines() {
        for run in line.runs() {
            let face = match run.font().data.len() {
                n if n == LATIN_BYTES.len() => "demo-latin",
                n if n == CJK_BYTES.len() => "demo-cjk",
                _ => panic!("unexpected font in {}", case.name),
            };
            for cluster in run.clusters() {
                let range = cluster.text_range();
                if &case.text[range.clone()] != "\t" {
                    assert!(
                        faces[range.clone()].iter().all(|f| *f == Some(face)),
                        "{} {range:?}: expected {face}, got {:?}",
                        case.name,
                        faces[range.start]
                    );
                }
            }
        }
    }
    let tiqian_sig = tiqian_signature(&initial_tiqian);
    verify_tiqian(
        &initial_tiqian,
        case.text.chars().count(),
        &format!("{}@480", case.name),
    );
    let mut reused = initial_tiqian;
    for template in &runtime.resize_templates {
        let result = tiqian_engine.layout(black_box(template.clone()));
        tiqian_engine.layout_into(template.clone(), &mut reused);
        assert_eq!(reused, result, "layout_into mismatch for {}", case.name);
    }
    tiqian_engine.layout_into(runtime.base.clone(), &mut reused);
    let restored_tiqian = tiqian_engine.layout(black_box(runtime.base.clone()));
    assert_eq!(reused, restored_tiqian);
    assert_eq!(
        tiqian_sig,
        tiqian_signature(&restored_tiqian),
        "tiqian resize did not restore 480 geometry for {}",
        case.name
    );
    drop(restored_tiqian);

    let parley_sig = parley_signature(parley_layout);
    verify_parley(
        parley_layout,
        case.text.len(),
        &format!("{}@480", case.name),
    );
    for width in RESIZE_WIDTHS {
        ParleyEnv::reflow_layout(parley_layout, width);
    }
    assert_eq!(
        parley_sig,
        parley_signature(parley_layout),
        "parley resize did not restore 480 geometry for {}",
        case.name
    );
    (tiqian_sig, parley_sig)
}

// ---------------------------------------------------------------------------
// 计时
// ---------------------------------------------------------------------------

struct BatchTiming {
    layout: Duration,
    drop: Duration,
}

impl BatchTiming {
    fn total(&self) -> Duration {
        self.layout + self.drop
    }
}

struct TimingRow {
    source: &'static str,
    round: usize,
    case: &'static str,
    phase: &'static str,
    batch: usize,
    operations: usize,
    layout_ns_per_op: f64,
    drop_ns_per_op: f64,
}

fn time_tiqian_batch(
    phase: Phase,
    operations: usize,
    catalog: &DemoFontCatalog,
    runtime: &TiqianRuntime,
    case: &Case,
    warm_engine: &mut ParagraphLayoutEngine,
) -> BatchTiming {
    if phase == Phase::Reuse {
        // 预先取得复用的结果容器，只测量后续 `layout_into` 覆盖写入。
        let mut reused = warm_engine.layout(black_box(runtime.base.clone()));
        warm_engine.layout_into(runtime.base.clone(), &mut reused);
        let mut layout_ns = 0u128;
        for index in 0..operations {
            let start = Instant::now();
            let input = runtime.template(phase, index).clone();
            warm_engine.layout_into(black_box(input), &mut reused);
            layout_ns += start.elapsed().as_nanos();
            black_box(&reused);
        }
        // 与 Parley 的持久结果一致，最终销毁放在测量窗口外。
        drop(reused);
        return BatchTiming {
            layout: Duration::from_nanos(layout_ns as u64),
            drop: Duration::ZERO,
        };
    }
    if phase == Phase::First {
        let mut engines: Vec<_> = (0..operations)
            .map(|_| plain_tiqian_engine(catalog))
            .collect();
        let mut layout_ns = 0u128;
        let mut drop_ns = 0u128;
        for engine in &mut engines {
            let start = Instant::now();
            let input =
                build_tiqian_input(case, &runtime.style, &runtime.paragraph_style, BASE_WIDTH);
            let result = engine.layout(black_box(input));
            layout_ns += start.elapsed().as_nanos();
            let drop_start = Instant::now();
            black_box(&result);
            drop(result);
            drop_ns += drop_start.elapsed().as_nanos();
        }
        drop(engines);
        return BatchTiming {
            layout: Duration::from_nanos(layout_ns as u64),
            drop: Duration::from_nanos(drop_ns as u64),
        };
    }
    let mut layout_ns = 0u128;
    let mut drop_ns = 0u128;
    for index in 0..operations {
        let start = Instant::now();
        let input = runtime.template(phase, index).clone();
        let result = warm_engine.layout(black_box(input));
        layout_ns += start.elapsed().as_nanos();
        let drop_start = Instant::now();
        black_box(&result);
        drop(result);
        drop_ns += drop_start.elapsed().as_nanos();
    }
    BatchTiming {
        layout: Duration::from_nanos(layout_ns as u64),
        drop: Duration::from_nanos(drop_ns as u64),
    }
}

fn time_parley_batch(
    phase: Phase,
    operations: usize,
    env: &mut ParleyEnv,
    case: &Case,
    warm_layout: &mut Layout<()>,
) -> BatchTiming {
    if phase == Phase::First {
        let mut layout_ns = 0u128;
        let mut drop_ns = 0u128;
        for _ in 0..operations {
            let start = Instant::now();
            let layout = env.build_layout(case, BASE_WIDTH);
            layout_ns += start.elapsed().as_nanos();
            let drop_start = Instant::now();
            black_box(&layout);
            drop(layout);
            drop_ns += drop_start.elapsed().as_nanos();
        }
        return BatchTiming {
            layout: Duration::from_nanos(layout_ns as u64),
            drop: Duration::from_nanos(drop_ns as u64),
        };
    }
    let start = Instant::now();
    for index in 0..operations {
        let width = match phase {
            Phase::Resize => RESIZE_WIDTHS[index % RESIZE_WIDTHS.len()],
            Phase::Same | Phase::Reuse => BASE_WIDTH,
            Phase::Zero => 0.0,
            Phase::Unbounded => f32::MAX,
            Phase::First => unreachable!(),
        };
        ParleyEnv::reflow_layout(warm_layout, width);
        black_box(&*warm_layout);
    }
    BatchTiming {
        layout: start.elapsed(),
        drop: Duration::ZERO,
    }
}

fn initial_operations(phase: Phase) -> usize {
    if phase == Phase::Resize { 3 } else { 1 }
}

fn calibrate_tiqian(
    phase: Phase,
    catalog: &DemoFontCatalog,
    runtime: &TiqianRuntime,
    case: &Case,
    warm_engine: &mut ParagraphLayoutEngine,
) -> usize {
    let mut operations = initial_operations(phase);
    loop {
        let elapsed = time_tiqian_batch(phase, operations, catalog, runtime, case, warm_engine);
        if elapsed.total() >= TARGET_BATCH {
            return operations;
        }
        operations *= 2;
    }
}

fn calibrate_parley(
    phase: Phase,
    env: &mut ParleyEnv,
    case: &Case,
    warm_layout: &mut Layout<()>,
) -> usize {
    let mut operations = initial_operations(phase);
    loop {
        let elapsed = time_parley_batch(phase, operations, env, case, warm_layout);
        if elapsed.total() >= TARGET_BATCH {
            return operations;
        }
        operations *= 2;
    }
}

#[allow(clippy::too_many_arguments)]
fn measure_phase_timing(
    case: &Case,
    phase: Phase,
    catalog: &DemoFontCatalog,
    runtime: &TiqianRuntime,
    warm_engine: &mut ParagraphLayoutEngine,
    env: &mut ParleyEnv,
    warm_layout: &mut Layout<()>,
    rows: &mut Vec<TimingRow>,
) {
    let tiqian_ops = calibrate_tiqian(phase, catalog, runtime, case, warm_engine);
    let parley_ops = calibrate_parley(phase, env, case, warm_layout);

    for round in 0..ROUNDS {
        let order = if round % 2 == 0 {
            ["tiqian", "parley"]
        } else {
            ["parley", "tiqian"]
        };
        for source in order {
            for batch in 0..BATCHES {
                let (operations, timing) = if source == "tiqian" {
                    let timing =
                        time_tiqian_batch(phase, tiqian_ops, catalog, runtime, case, warm_engine);
                    (tiqian_ops, timing)
                } else {
                    let timing = time_parley_batch(phase, parley_ops, env, case, warm_layout);
                    (parley_ops, timing)
                };
                rows.push(TimingRow {
                    source,
                    round,
                    case: case.name,
                    phase: phase.name(),
                    batch,
                    operations,
                    layout_ns_per_op: timing.layout.as_nanos() as f64 / operations as f64,
                    drop_ns_per_op: timing.drop.as_nanos() as f64 / operations as f64,
                });
            }
        }
    }
}

fn quantile(sorted: &[f64], fraction: f64) -> f64 {
    let last = sorted.len().saturating_sub(1);
    let position = last as f64 * fraction;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    let weight = position - lower as f64;
    sorted[lower] * (1.0 - weight) + sorted[upper] * weight
}

fn summarize(samples: &[f64]) -> (f64, f64, f64, f64) {
    let mut values = samples.to_vec();
    values.sort_by(f64::total_cmp);
    (
        values[0],
        quantile(&values, 0.25),
        quantile(&values, 0.5),
        quantile(&values, 0.75),
    )
}

fn write_raw_csv(path: &str, rows: &[TimingRow]) -> Result<(), String> {
    let mut output = String::from(
        "source,round,case,phase,batch,operations,layout_ns_per_operation,drop_ns_per_operation\n",
    );
    for row in rows {
        output.push_str(&format!(
            "{},{},{},{},{},{},{:.3},{:.3}\n",
            row.source,
            row.round,
            row.case,
            row.phase,
            row.batch,
            row.operations,
            row.layout_ns_per_op,
            row.drop_ns_per_op
        ));
    }
    std::fs::write(path, output).map_err(|error| format!("cannot write {path}: {error}"))
}

fn print_timing_summary(cases: &[Case], rows: &[TimingRow]) {
    println!(
        "case,phase,tiqian_layout_min_ns,tiqian_layout_median_ns,tiqian_layout_q1_ns,tiqian_layout_q3_ns,parley_layout_min_ns,parley_layout_median_ns,parley_layout_q1_ns,parley_layout_q3_ns,tiqian_drop_min_ns,tiqian_drop_median_ns,parley_drop_min_ns,parley_drop_median_ns,layout_ratio,tiqian_total_min_ns,tiqian_total_median_ns,parley_total_min_ns,parley_total_median_ns"
    );
    for case in cases {
        for &phase in phases_for(case) {
            let mut tiqian_layout = Vec::new();
            let mut parley_layout = Vec::new();
            let mut tiqian_drop = Vec::new();
            let mut parley_drop = Vec::new();
            for row in rows {
                if row.case == case.name && row.phase == phase.name() {
                    if row.source == "tiqian" {
                        tiqian_layout.push(row.layout_ns_per_op);
                        tiqian_drop.push(row.drop_ns_per_op);
                    } else if row.source == "parley" {
                        parley_layout.push(row.layout_ns_per_op);
                        parley_drop.push(row.drop_ns_per_op);
                    }
                }
            }
            let (tlmin, tlq1, tlmed, tlq3) = summarize(&tiqian_layout);
            let (plmin, plq1, plmed, plq3) = summarize(&parley_layout);
            let (tdmin, _, tdmed, _) = summarize(&tiqian_drop);
            let (pdmin, _, pdmed, _) = summarize(&parley_drop);
            // 同一批次先求和，再排序取分位数，保留布局与释放的相关性。
            let totals = |layout: &[f64], drop: &[f64]| {
                let samples: Vec<_> = layout.iter().zip(drop).map(|(l, d)| l + d).collect();
                summarize(&samples)
            };
            let (ttmin, _, ttmed, _) = totals(&tiqian_layout, &tiqian_drop);
            let (ptmin, _, ptmed, _) = totals(&parley_layout, &parley_drop);
            println!(
                "{},{},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.3},{ttmin:.2},{ttmed:.2},{ptmin:.2},{ptmed:.2}",
                case.name,
                phase.name(),
                tlmin,
                tlmed,
                tlq1,
                tlq3,
                plmin,
                plmed,
                plq1,
                plq3,
                tdmin,
                tdmed,
                pdmin,
                pdmed,
                tlmed / plmed
            );
        }
    }
}

fn run_timing_with_csv(csv_path: Option<&str>) -> Result<(), String> {
    if cfg!(debug_assertions) {
        eprintln!("Warning: debug build; use --release for performance comparisons.");
    }
    let catalog = DemoFontCatalog::load()?;
    let mut env = ParleyEnv::new();
    let cases = build_cases();
    let mut rows = Vec::new();
    eprintln!(
        "config: direct tiqian 0.11.0 vs parley 0.11.1; line_breaker=tiqian:greedy,parley:greedy; font={} px, line_height={} px, locale=zh-Hans",
        FONT_SIZE, LINE_HEIGHT
    );
    eprintln!(
        "timing: rounds={ROUNDS} batches={BATCHES} target_batch_ms={}; allocation counter not installed",
        TARGET_BATCH.as_millis()
    );
    for case in &cases {
        let runtime = TiqianRuntime::new(case);
        let mut warm_engine = plain_tiqian_engine(&catalog);
        let mut warm_layout = env.build_layout(case, BASE_WIDTH);
        let (tiqian_initial_sig, parley_initial_sig) =
            warm_and_verify(case, &runtime, &mut warm_engine, &mut warm_layout);
        for &phase in phases_for(case) {
            measure_phase_timing(
                case,
                phase,
                &catalog,
                &runtime,
                &mut warm_engine,
                &mut env,
                &mut warm_layout,
                &mut rows,
            );
        }

        let restored_tiqian = warm_engine.layout(black_box(runtime.base.clone()));
        assert_eq!(
            tiqian_initial_sig,
            tiqian_signature(&restored_tiqian),
            "tiqian final restore mismatch for {}",
            case.name
        );
        drop(restored_tiqian);
        ParleyEnv::reflow_layout(&mut warm_layout, BASE_WIDTH);
        assert_eq!(
            parley_initial_sig,
            parley_signature(&warm_layout),
            "parley final restore mismatch for {}",
            case.name
        );
    }
    if let Some(path) = csv_path {
        write_raw_csv(path, &rows)?;
    }
    print_timing_summary(&cases, &rows);
    Ok(())
}

pub fn run_timing() -> Result<(), String> {
    let mut csv_path: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--csv" => {
                let path = args
                    .next()
                    .ok_or_else(|| "--csv requires a path".to_owned())?;
                csv_path = Some(path);
            }
            "--count" => {
                return Err(
                    "use parley-compare-count for allocation counting (separate binary keeps timing unperturbed)"
                        .to_owned(),
                );
            }
            "--help" | "-h" => {
                println!("parley-compare-bench [--csv <path>]");
                println!("Times direct tiqian and parley layout; no system fonts or GUI.");
                return Ok(());
            }
            other => return Err(format!("unknown option: {other}")),
        }
    }
    run_timing_with_csv(csv_path.as_deref())
}

// ---------------------------------------------------------------------------
// 分配与后端调用计数
// ---------------------------------------------------------------------------

struct CountRow {
    source: &'static str,
    case: &'static str,
    phase: &'static str,
    step: usize,
    width: f32,
    alloc_calls: usize,
    realloc_calls: usize,
    allocated_bytes: usize,
    window_live_bytes: usize,
    peak_bytes: isize,
    net_bytes: isize,
    tiqian_shapes: Option<usize>,
    tiqian_metrics: Option<usize>,
}

fn print_count_row(row: &CountRow) {
    let shapes = row
        .tiqian_shapes
        .map_or_else(|| "-".to_owned(), |value| value.to_string());
    let metrics = row
        .tiqian_metrics
        .map_or_else(|| "-".to_owned(), |value| value.to_string());
    println!(
        "{},{},{},{},{:.1},{},{},{},{},{},{},{},{}",
        row.source,
        row.case,
        row.phase,
        row.step,
        row.width,
        row.alloc_calls,
        row.realloc_calls,
        row.allocated_bytes,
        row.window_live_bytes,
        row.peak_bytes,
        row.net_bytes,
        shapes,
        metrics
    );
}

fn width_for_phase(phase: Phase, step: usize) -> f32 {
    match phase {
        Phase::Resize => RESIZE_WIDTHS[step % RESIZE_WIDTHS.len()],
        Phase::Same | Phase::Reuse | Phase::First => BASE_WIDTH,
        Phase::Zero => 0.0,
        Phase::Unbounded => f32::MAX,
    }
}

fn count_tiqian_operation(
    phase: Phase,
    step: usize,
    catalog: &DemoFontCatalog,
    runtime: &TiqianRuntime,
    case: &Case,
    warm_engine: &mut ParagraphLayoutEngine,
    counts: &Arc<BackendCounts>,
) -> (AllocDelta, usize, usize) {
    if phase == Phase::First {
        let mut fresh = observed_tiqian_engine(catalog, Arc::clone(counts));
        counts.reset();
        let window = begin_alloc_window();
        let input = build_tiqian_input(case, &runtime.style, &runtime.paragraph_style, BASE_WIDTH);
        let result = fresh.layout(black_box(input));
        // 结果必须存活到窗口结束，避免将布局留存量测成结果释放后的净增。
        black_box(&result);
        let delta = finish_alloc_window(window);
        let (shapes, metrics) = counts.read();
        return (delta, shapes, metrics);
    }
    if phase == Phase::Reuse {
        // 计数窗口只覆盖复用已有结果容器后的 `layout_into` 覆盖写入。
        let mut reused = warm_engine.layout(black_box(runtime.base.clone()));
        if step > 0 {
            warm_engine.layout_into(runtime.base.clone(), &mut reused);
        }
        counts.reset();
        let window = begin_alloc_window();
        let input = runtime.template(phase, step).clone();
        warm_engine.layout_into(black_box(input), &mut reused);
        black_box(&reused);
        let delta = finish_alloc_window(window);
        let (shapes, metrics) = counts.read();
        drop(reused);
        return (delta, shapes, metrics);
    }
    counts.reset();
    let window = begin_alloc_window();
    let input = runtime.template(phase, step).clone();
    let result = warm_engine.layout(black_box(input));
    black_box(&result);
    let delta = finish_alloc_window(window);
    let (shapes, metrics) = counts.read();
    drop(result);
    (delta, shapes, metrics)
}

fn count_parley_operation(
    phase: Phase,
    step: usize,
    env: &mut ParleyEnv,
    case: &Case,
    warm_layout: &mut Layout<()>,
) -> AllocDelta {
    if phase == Phase::First {
        let window = begin_alloc_window();
        let layout = env.build_layout(case, BASE_WIDTH);
        black_box(&layout);
        return finish_alloc_window(window);
    }
    let width = width_for_phase(phase, step);
    let window = begin_alloc_window();
    ParleyEnv::reflow_layout(warm_layout, width);
    black_box(&*warm_layout);
    finish_alloc_window(window)
}

#[allow(clippy::too_many_arguments)]
fn emit_count_pair(
    phase: Phase,
    step: usize,
    case: &Case,
    catalog: &DemoFontCatalog,
    runtime: &TiqianRuntime,
    warm_engine: &mut ParagraphLayoutEngine,
    env: &mut ParleyEnv,
    warm_layout: &mut Layout<()>,
    counts: &Arc<BackendCounts>,
) {
    let width = width_for_phase(phase, step);
    let (tiqian_delta, shapes, metrics) =
        count_tiqian_operation(phase, step, catalog, runtime, case, warm_engine, counts);
    print_count_row(&CountRow {
        source: "tiqian",
        case: case.name,
        phase: phase.name(),
        step,
        width,
        alloc_calls: tiqian_delta.alloc_calls,
        realloc_calls: tiqian_delta.realloc_calls,
        allocated_bytes: tiqian_delta.allocated_bytes,
        window_live_bytes: tiqian_delta.window_live_bytes,
        peak_bytes: tiqian_delta.peak_bytes,
        net_bytes: tiqian_delta.net_bytes,
        tiqian_shapes: Some(shapes),
        tiqian_metrics: Some(metrics),
    });
    let parley_delta = count_parley_operation(phase, step, env, case, warm_layout);
    print_count_row(&CountRow {
        source: "parley",
        case: case.name,
        phase: phase.name(),
        step,
        width,
        alloc_calls: parley_delta.alloc_calls,
        realloc_calls: parley_delta.realloc_calls,
        allocated_bytes: parley_delta.allocated_bytes,
        window_live_bytes: parley_delta.window_live_bytes,
        peak_bytes: parley_delta.peak_bytes,
        net_bytes: parley_delta.net_bytes,
        tiqian_shapes: None,
        tiqian_metrics: None,
    });
}

pub fn run_counts() -> Result<(), String> {
    let catalog = DemoFontCatalog::load()?;
    let mut env = ParleyEnv::new();
    let cases = build_cases();
    println!(
        "source,case,phase,step,width,alloc_calls,realloc_calls,allocated_bytes,window_live_bytes,peak_bytes,net_bytes,tiqian_shapes,tiqian_metrics"
    );
    for case in &cases {
        let runtime = TiqianRuntime::new(case);
        let counts = Arc::new(BackendCounts::default());
        let mut warm_engine = observed_tiqian_engine(&catalog, Arc::clone(&counts));
        let mut warm_layout = env.build_layout(case, BASE_WIDTH);
        let (tiqian_initial_sig, parley_initial_sig) =
            warm_and_verify(case, &runtime, &mut warm_engine, &mut warm_layout);
        for &phase in phases_for(case) {
            if matches!(phase, Phase::Resize | Phase::Reuse | Phase::Zero) {
                // 第 0 步记录首次覆盖或首次零宽度，第 1 步对应计时的热状态。
                let steps = if phase == Phase::Resize {
                    RESIZE_WIDTHS.len()
                } else {
                    2
                };
                for step in 0..steps {
                    emit_count_pair(
                        phase,
                        step,
                        case,
                        &catalog,
                        &runtime,
                        &mut warm_engine,
                        &mut env,
                        &mut warm_layout,
                        &counts,
                    );
                }
            } else {
                emit_count_pair(
                    phase,
                    0,
                    case,
                    &catalog,
                    &runtime,
                    &mut warm_engine,
                    &mut env,
                    &mut warm_layout,
                    &counts,
                );
            }
        }
        let restored_tiqian = warm_engine.layout(black_box(runtime.base.clone()));
        assert_eq!(
            tiqian_initial_sig,
            tiqian_signature(&restored_tiqian),
            "tiqian count restore mismatch for {}",
            case.name
        );
        drop(restored_tiqian);
        ParleyEnv::reflow_layout(&mut warm_layout, BASE_WIDTH);
        assert_eq!(
            parley_initial_sig,
            parley_signature(&warm_layout),
            "parley count restore mismatch for {}",
            case.name
        );
    }
    Ok(())
}
