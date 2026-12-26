# 纯文本编辑与光标能力任务清单

> 关联设计基线：[text-editing.md](text-editing.md)
>
> 状态：阶段 0、1、2、3 已完成，阶段 4 已完成
>
> 使用方式：每完成一项更新状态与验证记录；范围或决策变化先改设计基线，再改本清单。

## 阶段 0：底层选区与光标几何修复（已完成）

- [x] 复现并记录 `selection_boxes` 的缺失：
  - [x] 只选中显式 `\n` / CRLF 时无矩形；
  - [x] 跨显式换行选择时上一行缺少换行占位；
  - [x] 空行（仅有换行 cluster）被选中时无几何。
- [x] 在 core 统一选区高亮几何实现，明确 `selection_boxes` 与 `get_bounding_boxes` 的语义边界：
  - [x] 显式换行被选中时按解析字体高度生成占位矩形（比例常量 0.25）；
  - [x] 软换行不生成换行占位；
  - [x] 保持逐行连续片段、多 scalar cluster 内端点切分、ruby 重分配几何等现有行为。
- [x] 统一光标几何实现并支持传入宽度；新增 `get_cursor_rect_with_width` / `cursor_rect_with_width`，
  保留 1.0 宽度包装。
- [x] 消除 `layout_queries` 与 `LayoutResultReplayIndex` 选区/光标几何的重复实现，让两者共享行级算法。
- [x] 补充 core 回归测试：显式换行只选换行、跨换行、空行、CRLF、软换行、实际引擎布局，并保持既有
  ruby 重分配几何回归通过。

验证记录：

- `cargo test --all-targets`：全部通过（其中 `tiqian-tests` 集成测试 1385 项）；
- `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 非更新验证通过；
- `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过；
- 文档：ADR R0011、`docs/iteration/2026-12-20-bugfix-selection-break-geometry.md`、`docs/key-differences.md`。

## 阶段 1：core 交互索引与纯文本边界能力（已完成）

- [x] 新增轻量交互索引 `LayoutInteractionIndex`：
  - [x] 每行 positioned clusters；
  - [x] 缓存的字素交互边界（含行内对象），支持二分查找；
  - [x] 词单元/词边界分类缓存；
  - [x] 按 offset / y 的行定位与 offset / x 互查；
  - [x] 不包含编辑无关的富文本/装饰缓存。
- [x] 让 `LayoutResultReplayIndex` 复用或内嵌该索引，避免重复计算 cluster 几何。
- [x] 现有无状态查询函数内部共享索引算法；保留现有公开签名与行为（除阶段 0 的选区几何修复）。
- [x] 把纯文本层的字素与词单元分类移到 core，可在没有 `LayoutResult` 时用于删除与边界判断。
- [x] 性能验证：重复选词、命中测试、连续移动路径不再每次分配边界数组或全文扫描；行/簇查找为二分或更优。
- [x] 等价性测试：索引结果与现有查询函数结果一致（含行内对象、emoji ZWJ、组合字符、表意文字、标点、空白）。

验证记录：

- `cargo test --all-targets`：全部通过（`tiqian-tests` 集成测试 1388 项）；
- `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 通过；
- `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过；
- 文档：ADR R0012、`docs/iteration/2026-12-20-feat-core-interaction-index.md`、`docs/key-differences.md`。

## 阶段 2：editing feature 与 Cursor / Selection（已完成）

- [x] Cargo feature `editing`：默认开启，只依赖 `alloc`，进入 `default`（`std,editing`）与 `no-std` 预设；
  模块 `src/editing/`。
- [x] `Cursor` / `Affinity`：
  - [x] scalar offset + Affinity；无 RTL 分支；
  - [x] 从 offset / point 创建，含软换行与显式换行的定位规则；
  - [x] 左右（跨行）、上下（保持 `h_pos`）、按词、行首尾、硬换行首尾、文档首尾移动；
  - [x] 光标几何（传入宽度）。
- [x] `Selection`：
  - [x] anchor / focus / collapsed / text_range / 选择粒度 / `h_pos`；
  - [x] 所有移动对应的 `extend` 版本；
  - [x] 点击定位、Shift 点击、双击/三击、拖拽扩展、按粒度扩展；
  - [x] 选区几何调用阶段 0 的 core 结果。
- [x] 移动语义测试：
  - [x] 字素簇、组合字符、emoji ZWJ、CRLF 作为整体；
  - [x] 拉丁连字/比例字距内按字素移动；
  - [x] 软换行边界 Affinity 前后位置；
  - [x] 显式换行前后光标位置；
  - [x] 按词移动跳过连续空白并停在词单元首尾，标点 fallback；
  - [x] 空行、段落首尾、越界情况。

验证记录：

- `cargo test --all-targets`：全部通过（`tiqian-tests` 集成测试 1400 项）；
- `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 通过；
- `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过；
- `cargo test -p tiqian-tests --no-default-features --features no-std`：全部通过（1400 项）；
- `cargo check -p tiqian --no-default-features --features std`：关闭 `editing` 时通过；
- 文档：ADR R0013、`docs/iteration/2026-12-20-feat-cursor-selection.md`、`docs/key-differences.md`。

## 阶段 3：PlainEditor 与 IME（已完成）

- [x] `PlainEditor` 状态与布局协调：
  - [x] 文本缓冲、样式、布局参数、选区、compose、缓存 `LayoutResult`、交互索引、`Generation`；
  - [x] 纯状态编辑方法（不需要 engine），字素/词删除不依赖重排；
  - [x] 交互方法接收 `&mut ParagraphLayoutEngine`，内部按需刷新布局；
  - [x] `editor.layout(&mut engine)` 返回只读 `EditorLayout` 视图，暴露 `result()`、`selection_geometry()`、
    `cursor_geometry(width)`、`ime_cursor_area()`；不引入 Driver；引擎由调用方持有并可共享；
  - [x] 内容/选区变化更新 `Generation`，仅 `h_pos` 变化不更新。
- [x] `PlainEditor` 文本与选区能力：
  - [x] `set_text`、`insert_or_replace_selection`、`delete_selection`、`delete`、`backdelete`、`delete_word`、
    `backdelete_word`；
  - [x] `text` / `raw_text` / `selected_text` / `raw_selection` / `raw_compose` / `compose_range` /
    `is_composing` / `generation`；
  - [x] 选区文本与复制投影（`EditorLayout::text_for_copy` / `selected_text_for_copy` 复用 `get_text_for_copy`）。
- [x] IME：
  - [x] `set_compose(text, Option<(usize, usize)>)`（preedit cursor 为 byte offset，内部转 scalar）；
  - [x] `clear_compose`、`finish_compose`；
  - [x] 编辑后 compose 区间自动追踪；
  - [x] `text()` 排除 preedit 的零分配分段视图，`raw_text()` 包含；
  - [x] `show_cursor` 隐藏光标与 `ime_cursor_area()`；
  - [x] preedit 默认下划线通过 `LayoutInput::rich_text` 生成，同时暴露 `compose_range()`。
- [x] 测试：
  - [x] 插入/替换/删除/退格/按词删除、空选区与非空选区；
  - [x] 各种编辑与 IME compose 区间重叠情形；
  - [x] 布局刷新与只读视图在重排前后的一致性；
  - [x] 连续移动/拖拽不重复构建交互索引（布局未变化时不重建缓存，交互测试覆盖连续移动）。

验证记录：

- `cargo test --all-targets`：全部通过（`tiqian-tests` 集成测试 1410 项）；
- `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 通过；
- `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过；
- `cargo test -p tiqian-tests --no-default-features --features no-std`：全部通过（1410 项）；
- `cargo check -p tiqian --no-default-features --features std`：关闭 `editing` 时通过；
- 文档：ADR R0014、`docs/iteration/2026-12-20-feat-plain-editor-ime.md`、`docs/key-differences.md`。

## 阶段 4：文档、验证与收尾（已完成）

- [x] 创建 `docs/iteration/2026-12-20-feat-text-editing.md`，记录目标、范围、设计、兼容性、验证、回滚。
- [x] ADR R0011–R0014 覆盖 feature 边界、Affinity/坐标、底层交互索引与选区几何、PlainEditor 视图接口。
- [x] 更新 `README.md` / `README_EN.md` 的 feature 与能力说明（未改 `docs/tracking*`）。
- [x] 验证矩阵：
  - [x] 默认 feature 测试；
  - [x] `--no-default-features --features no-std` 且包含 `editing` 的构建/测试；
  - [x] 关闭 `editing` 时既有能力与测试不受影响；
  - [x] 既有 fixture golden 中性；
  - [x] `git diff --check` / 相关测试命令通过；
  - [x] `cargo fmt --all -- --check` 已报告本次迭代文件格式差异；用户确认自行处理格式化，不纳入本迭代。
- [x] 回滚方案：`editing` feature 可独立关闭；阶段 0/1 的底层修复与编辑 feature 分开提交，便于分别回退。

## 决策/变更日志

| 日期 | 变更 | 说明 |
| --- | --- | --- |
| 2026-12-20 | 建立设计基线与任务清单 | 汇总已确认的范围、决策、底层修复与 PlainEditor 接口方向；尚未开始编码 |
| 2026-12-20 | 完成阶段 0 | 修复显式换行/空行选区几何，统一切分行级几何，新增可变宽度光标入口；记录 ADR R0011 与 key-differences 差异 |
| 2026-12-20 | 完成阶段 1 | 新增 `TextInteractionIndex` 与 `LayoutInteractionIndex`，replay 复用索引，行/簇查找二分；记录 ADR R0012 与 key-differences 差异 |
| 2026-12-20 | 完成阶段 2 | 新增 `editing` feature 与 `Cursor`/`Selection` 状态模型，补单元原子行内对象与选择测试；记录 ADR R0013 与 key-differences 差异 |
| 2026-12-20 | 完成阶段 3 | 新增 `PlainEditor`、`EditorLayout`、纯文本编辑/删除、`Generation` 与 IME preedit 行为；记录 ADR R0014 与 key-differences 差异 |
| 2026-12-20 | 完成阶段 4 | 新增总览迭代文档与 README 能力说明，完成默认、no-std、关闭 editing 与 golden 验证矩阵；`cargo fmt` 交由用户处理 |
| 2026-12-20 | 完成审查修复 | 按提交逐个顾问审查；修复 CRLF 选区/删除、compose 等长替换、缓存复用与二分查找/零宽 cluster 语义；记录于 `docs/iteration/2026-12-20-bugfix-editing-review-fixes.md` |
