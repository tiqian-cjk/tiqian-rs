# 2026-12-20 编辑能力审查修复

> 状态：已完成
>
> 分类：bugfix
>
> 关联设计：[纯文本编辑与光标能力 roadmap](../roadmap/text-editing.md)、
> [总览](../iteration/2026-12-20-feat-text-editing.md)

## 目标

对 `89d6aba`、`83ea178`、`acad94d`、`7db0660` 四个实现提交逐项审查后，修复确认的正确性与性能问题，
记录经判断后不采纳的建议。

## 采纳并修复

### 核心几何与索引

| 问题 | 修复 |
| --- | --- |
| 选区行范围通过光标的最近边界吸附确定，CRLF 内部起始偏移可能跳过本应产生占位的行 | `selection_boxes` 按原始 range 与行范围的重叠确定首尾行；补 CRLF 内部偏移回归测试 |
| 单行选区几何每次都重新构建全文 `TextInteractionIndex` | `selection_box_for_line` 接收调用方已有的 `TextInteractionIndex`，索引入口传入缓存 |
| 每个被选换行重复解析 `TextStyle` 并扫描全部字体度量 | 使用样式引用而非克隆；一次选区查询内按相同字体度量样式缓存换行占位宽度 |
| `caret_x_for_line` 线性查找 cluster | 按 cluster source range 末尾二分查找，保持缺失 cluster 的失败语义 |
| `offset_for_x` 线性查找 `source_stops` | 单调 stops 二分查找，保持等距取前、重复值与非常规浮点行为 |
| 最近 cluster 二分对连续零宽 cluster 改变了等距取首个的语义 | 对左侧等距平台回退到该 `right` 值的首个 cluster；补连续零宽 cluster 测试 |

### PlainEditor 与 IME

| 问题 | 修复 |
| --- | --- |
| 插入/删除使光标落在新形成的 CRLF 或组合字素内部后，删除会拆开字素 | 删除前将 focus 吸附到交互边界，再按原子单元删除；补 CRLF 与组合字素回归测试 |
| 等长替换跨越 compose 边界时提前返回，未映射 compose 端点 | 移除等长提前返回，统一走端点重叠映射；补等长替换回归测试 |
| 末尾逐字符输入与尾端 `text()` 每次从头扫描标量到字节 | `scalar_to_byte` 对首尾 O(1)，按距离选择正向或反向扫描 |
| 布局干净时删除仍临时复制全文并重建完整索引 | 布局未待更新时直接复用 `interaction_index.text` |
| 纯状态编辑后的选区可能落在字素内部 | 布局刷新时用新交互索引规范化选区端点 |

## 经判断不采纳

- **显式换行边界方向键卡住**：未复现。新增文档末尾 `"\n"` 的左右往返测试通过，保留现有实现。
- **跨软换行选区折叠错误**：选区折叠按 `(top, left)` 视觉顺序比较，软换行两侧行顶不同；没有可复现的
  错误路径，未改。
- **越界/重叠行内对象分类异常**：越界对象的裁剪端点仍被原对象范围包含并归类为 `Single`；重叠对象属于
  调用方错误输入，按仓库不增加运行时校验的取舍不处理。
- **行内对象查询逐次线性扫描与构建 O(mn)**：段落内对象数量通常很小，当前改动收益不足以引入额外索引
  结构；保留现有实现。
- **`LayoutInteractionIndex` 平铺与逐行 cluster 双份存储**：与原 replay 索引模型一致，且便于调用方按行
  直接访问；暂不调整。
- **纯状态连续删除时的全文边界扫描**：布局干净时已复用缓存；布局待更新时仍需按当前缓冲扫描 UAX 边界，
  作为段落编辑场景的可接受开销保留。

## 兼容性与回滚

- 不改变布局输出、字形与 fixture golden；不改变公开函数签名或公开类型。
- 新增 6 项回归/等价测试（CRLF 内部选区、零宽 cluster、显式换行往返、编辑器字素内部光标删除、
  等长替换 compose 映射等）。
- 回滚方式：撤销本轮修复与新增测试；文档同步回退该记录。

## 验证

1. `cargo test --all-targets`：全部通过（`tiqian-tests` 集成测试 1415 项）。
2. `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 通过。
3. `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过。
4. `cargo test -p tiqian-tests --no-default-features --features no-std`：全部通过（1415 项）。
5. `cargo test -p tiqian-tests --no-default-features --features std`（关闭 editing）：1390 项通过。
6. `git diff --check`：通过。

## 性能回归（editing 开关与基准对照）

测量条件：默认关闭 `debug-info`，宽度 672，每页 47 次布局、82 行、1890 clusters、2579 glyphs。
编辑能力开启/关闭与改动前基线分别使用独立 release 二进制，在同一时间窗口交替运行；耗时取多次运行中位数，
分配为确定性中位数。

- 基线：`57a0571`（改动前提交），二进制保存于 `target/release/paragraph-layout-bench-pre-editing.exe`
- 热路径耗时：`--widths 672 --warmup 30 --iterations 300`
- 热路径分配：`--count-allocations --widths 672 --warmup 10 --iterations 30`
- 冷路径耗时：`--annotation-cold --widths 672 --warmup 5 --iterations 50`
- 冷路径分配：`--annotation-cold --count-allocations --widths 672 --warmup 2 --iterations 5`

| 场景 | layout min (ms/页) | layout median (ms/页) | result_drop min (ms/页) | alloc_calls | realloc_calls | allocated_bytes (B) | window_live_bytes (B) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 热路径 · 基准 `57a0571` | 0.310 | 0.316 | 0.040 | 4,097 | 417 | 1,339,445 | 519,727 |
| 热路径 · 当前 editing 关闭 | 0.321 | 0.326 | 0.041 | 4,097 | 417 | 1,339,445 | 519,727 |
| 热路径 · 当前 editing 开启 | 0.319 | 0.323 | 0.041 | 4,097 | 417 | 1,339,445 | 519,727 |
| 冷路径 · 基准 `57a0571` | 2.387 | 2.421 | 0.041 | 41,596 | 2,426 | 5,833,941 | 2,671,082 |
| 冷路径 · 当前 editing 关闭 | 2.406 | 2.428 | 0.041 | 41,596 | 2,426 | 5,833,941 | 2,671,082 |
| 冷路径 · 当前 editing 开启 | 2.430 | 2.463 | 0.042 | 41,596 | 2,426 | 5,833,941 | 2,671,082 |

> `window_live_bytes` 是布局窗口内的净存活分配下界，不代表进程常驻内存。

结论：

- 分配指标在基准、editing 关闭、editing 开启三者之间完全一致，无内存分配回归。
- 热路径与冷路径耗时差异约 1–2%，落在多次运行的波动范围内（同一配置的 min 波动约 ±0.01 ms
  热路径、±0.05 ms 冷路径），未见稳定性能退化。
