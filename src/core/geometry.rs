// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/core/Geometry.kt

use core::fmt;
use core::ops::{Add, AddAssign, Sub, SubAssign};

/// 从 source text 起点开始的 Unicode scalar 数量。
///
/// 此类型不表示 UTF-8 byte offset 或容器下标。转换到 Rust 容器边界时应显式使用
/// [`Self::value`] 并转换为 `usize`。
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScalarOffset(i32);

impl ScalarOffset {
    pub const ZERO: Self = Self(0);

    pub fn new(value: i32) -> Self {
        if value < 0 {
            log::warn!("negative scalar offset; using zero");
            Self::ZERO
        } else {
            Self(value)
        }
    }

    pub const fn value(self) -> i32 {
        self.0
    }

    pub const fn checked_sub(self, amount: i32) -> Option<Self> {
        if amount < 0 || self.0 < amount {
            None
        } else {
            Some(Self(self.0 - amount))
        }
    }
}

/// 从裸整数构造 Unicode scalar source offset。
#[inline]
pub fn scalar_offset(value: i32) -> ScalarOffset {
    ScalarOffset::new(value)
}

impl fmt::Display for ScalarOffset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl Add<i32> for ScalarOffset {
    type Output = Self;

    fn add(self, right: i32) -> Self::Output {
        Self::new(self.0 + right)
    }
}

impl AddAssign<i32> for ScalarOffset {
    fn add_assign(&mut self, right: i32) {
        *self = *self + right;
    }
}

impl Sub<i32> for ScalarOffset {
    type Output = Self;

    fn sub(self, right: i32) -> Self::Output {
        Self::new(self.0 - right)
    }
}

impl SubAssign<i32> for ScalarOffset {
    fn sub_assign(&mut self, right: i32) {
        *self = *self - right;
    }
}

impl Sub for ScalarOffset {
    type Output = i32;

    fn sub(self, right: Self) -> Self::Output {
        self.0 - right.0
    }
}

/// Source text 的半开 scalar 区间 `[start, end)`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextRange {
    start: ScalarOffset,
    end: ScalarOffset,
}

impl TextRange {
    pub fn new(start: ScalarOffset, end: ScalarOffset) -> Self {
        if start > end {
            log::warn!("reversed text range; ordering endpoints");
            Self {
                start: end,
                end: start,
            }
        } else {
            Self { start, end }
        }
    }

    pub fn start(self) -> ScalarOffset {
        self.start
    }

    pub fn end(self) -> ScalarOffset {
        self.end
    }

    pub fn length(self) -> i32 {
        self.end - self.start
    }

    pub fn is_empty(self) -> bool {
        self.length() == 0
    }
}

/// 从裸整数构造半开 scalar source range `[start, end)`。
#[inline]
pub fn text_range(start: i32, end: i32) -> TextRange {
    TextRange::new(scalar_offset(start), scalar_offset(end))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }
}

/// 段落以外的续文状态，只参与块省略判断，不占用本段原文坐标。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockContinuation {
    /// 文档到此结束。
    #[default]
    None,
    /// 后面还有段落；本段用完行数或高度时省略。
    Following,
    /// 后段首行已确定放不下，即使仍有余高也要省略。
    Hidden,
}

/// 段落宽度与可见行限制。最多输出 `max_lines` 行。开启块省略时只输出完整行，
/// 否则保留顶边低于 `max_height` 的末行及其完整几何，由渲染器裁剪。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutConstraints {
    max_width: f32,
    max_height: f32,
    max_lines: i32,
    block_continuation: BlockContinuation,
}

impl LayoutConstraints {
    /// 只限制宽度，高度与行数均不限。
    pub fn with_defaults(max_width: f32) -> Self {
        Self::new(max_width, f32::INFINITY, i32::MAX)
    }

    pub fn with_max_height(max_width: f32, max_height: f32) -> Self {
        Self::new(max_width, max_height, i32::MAX)
    }

    pub fn with_max_lines(max_width: f32, max_lines: i32) -> Self {
        Self::new(max_width, f32::INFINITY, max_lines)
    }

    pub fn new(max_width: f32, max_height: f32, max_lines: i32) -> Self {
        let max_width = if max_width > 0.0 {
            max_width
        } else {
            log::warn!("non-positive layout max width; using zero");
            0.0
        };
        let max_height = if max_height > 0.0 {
            max_height
        } else {
            log::warn!("non-positive layout max height; using zero");
            0.0
        };
        let max_lines = if max_lines > 0 {
            max_lines
        } else {
            log::warn!("non-positive layout max lines; using zero");
            0
        };

        Self {
            max_width,
            max_height,
            max_lines,
            block_continuation: BlockContinuation::None,
        }
    }

    pub fn with_block_continuation(mut self, continuation: BlockContinuation) -> Self {
        self.block_continuation = continuation;
        self
    }

    pub fn block_continuation(self) -> BlockContinuation {
        self.block_continuation
    }

    /// 当前段已全部放下时，判断后段是否仍有可用的行数和高度。
    pub(crate) fn hides_continuation(self, lines: usize, bottom: f32) -> bool {
        match self.block_continuation {
            BlockContinuation::None => false,
            BlockContinuation::Following => {
                lines >= self.max_lines as usize || bottom >= self.max_height
            }
            BlockContinuation::Hidden => true,
        }
    }

    pub fn max_width(self) -> f32 {
        self.max_width
    }

    pub fn max_height(self) -> f32 {
        self.max_height
    }

    pub fn max_lines(self) -> i32 {
        self.max_lines
    }
}
