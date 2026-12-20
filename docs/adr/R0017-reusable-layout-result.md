# ADR R0017：可复用的布局结果容器

- Status: Accepted
- Date: 2026-12-20
- Implementation: Completed 2026-12-20
- Relates: [2026-12-20 perf tiqian 与 Parley 布局性能对照与阶段记录](../iteration/2026-12-20-perf-tiqian-parley-layout.md)

## Context

`ParagraphLayoutEngine::layout` 每次返回新的 `LayoutResult`。调用方在连续改宽、同宽重排或
Bevy 重复测量时即使持有上一份结果，也只能丢弃后重新分配 `clusters`、`glyph_runs`、`lines`
和 `LayoutOutput` 内的大集合。P2 完成后，热重排仍产生约 170 次分配，其中相当一部分来自这些
结果容器的重复分配；同时调用方又需要保留现有 `layout()` 的签名和结果所有权语义。

如果由引擎内部缓存结果供后续调用复用，会引入跨调用的隐式别名、生命周期不清和历史结果无界增长；
如果改变 `LayoutResult` 字段类型（例如全部改为可复用槽位），又会直接破坏现有公开模型和消费者。

## Decision

### 1. 新增显式结果复用入口

在 `ParagraphLayoutEngine` 新增：

```rust
pub fn layout_into(&mut self, input: LayoutInput, result: &mut LayoutResult)
```

- 现有 `layout(LayoutInput) -> LayoutResult` 的签名和所有权行为保持不变，内部与 `layout_into`
  使用同一布局路径；
- 调用方持有 `LayoutResult` 缓冲区，缓冲生命周期和内存上限由调用方决定；引擎不保留历史结果；
- 复用会覆盖旧 `result`，调用方在调用后不能继续读取旧结果内容；输入所有权由本次布局接管。

### 2. 复用范围与实现边界

- `LayoutReuse` 在单次 `layout_into` 调用内从旧结果提取 `clusters`、`glyph_runs` 外层容器、
  `lines` 和 `LayoutOutput`。字形 run 按原位置覆盖并单独复用 glyph 容量，删除多余的 run；
- `LayoutOutput` 的 `clusters`、字体角色/度量、标点、间距、注音/装饰/行内对象、空白单元和
  行调整等大集合复用已有容量，`LayoutOutput.empty_line` 每次覆盖；
- `clusters` 解析、`resolved_clusters` 构造、行盒构造和字形 run 构造提供内部 `*_into`
  写入路径，保留原公开构造函数的兼容行为；
- 不改变 `LayoutResult` / `LayoutOutput` 字段类型；`debug-info` 开启和关闭时保持同一输出语义；
- 异常重试路径若丢弃已提取的缓冲，下一次尝试使用空缓冲，不保证复用命中但不影响正确性。

### 3. 与基准和文档的关系

基准新增 `body reuse` 场景，保留原有 `body same`（每次新建结果）用于历史阶段对照。`layout_into`
的 `layout` 时间包含覆盖写入时旧输入/旧结果的释放，而 `layout()` 的释放单独计入 `result_drop`，
因此按批次先计算 `layout + result_drop`，再取分位数。持久结果的最终销毁在窗口外。
计数窗口统计相对旧结果的净变化和增量峰值。

## Consequences

- 连续重排可以显著降低结果容器相关的分配次数、累计字节和峰值内存，且调用方继续使用同一
  `LayoutResult` 字段类型。
- `layout()` 路径不受旧结果覆盖语义影响；只需要一次性结果的调用方无需改变代码。
- `layout_into` 要求调用方将结果容器作为可变参数传入。布局完成后，原结果已被覆盖。
- 结果缓冲会按需扩容。较短输入可能沿用较大容量，调用方可释放结果。开启 `debug-info` 时仍会
  单独构造诊断所需的簇和全部行；重试和诊断路径均不承诺复用每个缓冲。

## Alternatives considered

- **在引擎内按输入哈希缓存结果。** 否决：会引入隐式别名、缓存淘汰和生命周期不清，且无法保证
  与字体、宽度和样式变化同步。
- **把 `LayoutResult` 的大集合改为可复用槽位并让 `layout()` 也复用。** 否决：会破坏公开字段
  类型和现有调用方的结果所有权，改动范围超出性能目标。
- **只优化 P0–P2 的局部暂存区，不提供结果复用。** 否决：无法减少返回结果容器本身在连续布局中的
  重复分配，也无法让调用方显式控制结果缓冲生命周期。

## Verification

1. `crates/tiqian-tests/tests/layout/layout_into_reuse_test.rs` 覆盖空文本、长文本截断、制表符/
   CRLF/emoji 回退、连续复用、旧行/旧簇/旧字形不残留，并与新建结果的 `size`、`clusters`、
   `glyph_runs`、`lines`、`layout` 及 `debug-info` 诊断逐项比较。
2. 主库测试、`debug-info` 开关、no-std 主库/集成测试、fixture golden 和基准几何校验通过。
3. `body reuse` 相对同轮 `body same`，逐批总时间 min / median 均下降约 4.2%，
   累计申请字节下降 64.9%，增量峰值下降 78.9%。具体定义见性能迭代文档。
