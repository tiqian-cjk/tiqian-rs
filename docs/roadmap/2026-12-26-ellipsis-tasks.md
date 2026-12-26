# 文字溢出省略与高度限制任务清单

> 关联设计基线：[2026-12-26-ellipsis.md](2026-12-26-ellipsis.md)
>
> 状态：P1–P5 验证通过，决策已归档至 [R0018](../adr/R0018-line-end-ellipsis.md)
>
> 使用方式：按阶段推进，每完成一项更新状态与验证记录；范围或设计变化先改设计基线，再改本清单。

## 阶段 P0：调研与决策（已完成）

- [x] 核对 `LayoutConstraints`、断行、行内调整、行盒、结果装配与查询，确认 `max_height` 尚未参与可见行计算。
- [x] 核对 CSS Overflow 3/4、CSS Text 3 与 WPT 对齐用例，记录规范与本地差异。
- [x] 确认方案 C、offset 方案 B、边界方案 A、同一行优先级及极窄行规则，登记路线。
- [x] 复跑已有溢出相关测试，记录修改前基线。

验证记录（2026-12-26，HEAD `167b9e2`）：以下命令通过 10 项（1 + 1 + 8）。覆盖 `NoWrap`、隐藏行、悬挂、超宽 cluster、行数诊断与容器复用。既有零约束用例同时将三项限制设为零，无法单独证明高度限制生效。未运行新功能测试。

```shell
cargo test --offline -p tiqian-tests --test tiqian --test phase_four_white_space --test phase_three_white_space -- max_lines nowrap occupied_bounds_excludes_hidden_lines zero_layout_constraints_truncate layout_into_truncation overwide_single_cluster hanging_punctuation_fills_line cluster_wider_than_max_width
```

## 阶段 P1：修复 `max_height`（已完成）

- [x] 编码前在 `docs/iteration/` 新建本次 `feat` 迭代记录，包含目标、范围、兼容性、验证、回滚；记录下方基准的修改前数据。
- [x] 先写独立回归：宽度足够、行数不限，硬换行产生多行，`max_height` 分别为零、不足一行、等于首行底边、介于两行底边之间及无限。确认现状在有限高度下失败。
- [x] 在 `line_geometry_stage` 根据实际 `line_bottom` 选完整前缀；与 `max_lines` 取早，覆盖高度先到、行数先到、同时命中、刚好全部容纳。
- [x] 在 `layout_assembly_stage` 核对零可见行的高度、空输入编辑行盒、隐藏行注释与占用范围。诊断区分高度与行数，保留原行数诊断语义。
- [x] 增加 ruby、行内对象造成的变行高、末尾硬换行空行与 `layout_into` 高度变化用例；无限高度旧行为和 golden 不变。

验证记录（2026-12-26）：`cargo test -p tiqian-tests --test tiqian max_height_test` 的 3 项新增用例修复前均失败、修复后通过。V1、V2、V3 和 no-std 主库检查通过。原 V3 命令筛选出 0 项，改为独立测试目标后 57 份 golden 全部一致。性能与分配对照见[迭代记录](../iteration/2026-12-26-feat-ellipsis.md)。

## 阶段 P2：配置、测量和候选边界（已完成）

- [x] 在 `core/text_model.rs` 接入两份 `Option<Ellipsis>` 和便捷 Builder，核对公开导出与高层 `ParagraphBuilder` 透传。测试统一设置后单方向覆盖、不同 offset、独立关闭和显式空串。
- [x] 复用正文角色解析与 `FontBackend`，验证 `...`、`…`、`……`、混合文字、fallback、多 cluster 定位、空格和 CRLF 转单个空格。用实测 advance 和可重放字形核对结果。
- [x] 按保留的最后可见字符获取样式，覆盖跨字号、字重、基线、无可继承字符及标记自身过宽。相同上下文复用测量结果，脚本上下文变化重新测量。
- [x] 对照 `source_interaction_boundaries`、`line_measurement` 与断行机会，验证 inline 字素和 block 正常断点优先策略。覆盖超长西文单 cluster、组合字符、Emoji ZWJ、禁则与不可拆分对象。

验证记录（2026-12-26）：7 项 `ellipsis_test` 通过，包含 Builder 覆盖顺序、宽度无关缓存、marker newline 归一化、字体回退与 advance、样式继承、超宽西文 cluster、ruby、行内对象、正常断点和紧急断点优先级。`cargo check -p tiqian --features debug-info`、主库 36 项、集成 1433 项、no-std 主库与集成测试、40 项空白测试和 57 份 golden 均通过。关闭省略时分配基线仍为 2292 次分配、364 次重分配和 1,022,359 字节。

P3 的 `LineEllipsisGeometry` 仅作为内部暂存附着于 `LineBox`，公开绘制、查询和交互消费留给 P4。

## 阶段 P3：触发、截断与行尾调整（已完成）

- [x] 在最终行内调整前，复用 P1 的可见行前缀及原始行宽证据。未开启或未触发时不创建 marker 测量器。
- [x] 覆盖 `Wrap`、`NoWrap`、多硬换行、短行后有隐藏行、单方向与双方向配置及 block 优先级。仅挂起或字形墨迹越界不作为触发依据。
- [x] 验证 D3 offset 数值、正向预留、负向越界、marker 过宽、预算边界和 marker-only。截断后不重新选择可见行。
- [x] 目标行重算保留正文宽度、尾空白、Tab 与对齐范围，必要时局部 reshaping；保留行尾原因并去掉合成连字符。
- [x] 验证 `AutoWrap` 的正文两端调整、硬换行末行对齐和 offset 预算；marker 内部字形不参与拉伸。
- [x] 复查超长簇局部二分与邻域复核，验证保留范围、累计塑形长度和非单调宽度；检查配置、行解、标记字形复制及高度计算。

验证记录（2026-12-26）：`ellipsis_test` 21 项、resolver 29 项、主库 36 项、集成 1447 项、57 份 golden、debug-info 主库检查和 no-std 主库检查均通过。`git diff --check` 通过。P3 的 `LineEllipsisGeometry` 仅作为内部暂存附着于 `LineBox`，公开绘制、查询和交互消费留给 P4。

第一轮复查：新增 7 项测试，覆盖部分簇重塑的字体与字形坐标、标点几何、标点和空白悬挂、空格与 Tab、自动间距和对齐诊断。省略与高度专项 31 项通过，完整回归结果见[迭代记录](../iteration/2026-12-26-feat-ellipsis.md)。

第二轮复查：新增 3 项回归，覆盖超长簇的塑形量、局部非单调宽度和 `layout_into` 复用。省略与高度专项 34 项、V1–V4 通过。256 个希腊字母的累计重塑长度从 32639 降到 519。开启 inline 未触发时，样张的分配次数和字节数与关闭时一致。

## 阶段 P4：结果消费与实际绘制（已完成）

- [x] 输出可见正文及合成行尾内容，记录标记方向、截断位置、隐藏范围、样式来源和字形几何；原文与 scalar 坐标不变。检查有无 `debug-info` 时的运行时输出。
- [x] 在 `layout_queries`、`layout_interaction_index` 与 `layout_result_replay_index` 验证命中、光标、选区、链接、占用及墨迹。标记命中截断边界，隐藏内容无可见几何，允许多段隐藏。
- [x] 核对 ruby、注音、着重号、行内对象和富文本绘制层；标记继承视觉样式，不继承链接或注音。覆盖保留正文为空时的绘制。
- [x] 更新 `crates/tiqian-demo/src/renderer.rs`，用仓库字体验证多 run、不同字号、负 offset 和「展开」预留空间；保证渲染端无需再次 shaping。
- [x] 交替执行 `layout` / `layout_into`，切换宽高、开关、两方向样式和空文本；验证缓存命中、重试与复用后没有旧数据。
- [x] 增加独立的 `--ellipsis` 样张，验证窗口改宽、缩放和标记点击，保持默认样张与基准输入不变。
- [x] 运行 `cargo run -p tiqian-demo --release -- --ellipsis`，在桌面窗口人工检查标记绘制、点击和选择。用户确认未发现问题。

验证记录：V1–V4、工作区全目标检查与测试、demo release 构建通过。仓库字体的混排标记与仅标记场景已检查 Vello 场景中的字形和坐标。详见[迭代记录](../iteration/2026-12-26-feat-ellipsis.md)。

## 阶段 P5：回归、性能与归档

- [x] 执行完整验证矩阵，记录实际结果。核对既有 fixture 与 golden，逐项解释预期差异，不批量接受未知变化。
- [x] 比较关闭、开启未触发、实际触发三种路径；覆盖长西文、多样式、长标记和连续改宽，记录耗时、分配、shaping 次数与普通行内存变化。见[迭代记录](../iteration/2026-12-26-feat-ellipsis.md#p5回归性能与归档)。
- [x] 确认横排单次塑形的总 advance 非负。
- [x] 在局部重塑前排除已超预算的候选，验证零宽边界和多簇西文塑形次数，复测耗时和分配。
- [x] 更新公开用法及 `max_height` 行为说明；将稳定决策同步至本次迭代、相关 ADR 和 `docs/key-differences.md`，保留历史迭代原状。
- [x] 复核 D1–D6，更新设计基线与任务清单。
- [ ] 同步路线索引 `docs/roadmap/README.md` 中的两条状态（未跟踪文件，保留用户原稿）。

## 每阶段验证矩阵

| 阶段 | 最低验证 | 独立验收与回退边界 |
| --- | --- | --- |
| P0 | 上述 10 项基线 | 仅文档 |
| P1 | V1、V2、V3 | 高度修复可独立保留 |
| P2 | V1、V2、V4 | 配置与测量独立测试，尚不改变默认排版 |
| P3 | V1、V2、V3、V4 | 核对行范围与数值几何，可撤回省略接入 |
| P4 | V1–V5，另手工验证 demo | 查询、重放和布局同源；与 P3 逆序回退 |
| P5 | 全矩阵与性能对照 | 验收记录关联迭代文档 |

以下为实施时的验证计划，执行后按阶段回填结果。新增布局用例注册进 `tiqian` 集成测试目标。

```shell
# V1：核心单测和集成测试（含新用例）
cargo test -p tiqian --lib
cargo test -p tiqian-tests --test tiqian
# V2：空白、悬挂与硬换行
cargo test -p tiqian-tests --test phase_three_white_space --test phase_four_white_space --test phase_five_white_space
# V3：单独复核 golden
cargo test -p tiqian-tests --test layout_fixture_golden_test
# V4：no-std、关闭 editing 和普通生产路径
cargo test -p tiqian --lib --no-default-features --features no-std
cargo test -p tiqian-tests --no-default-features --features no-std
cargo check -p tiqian --no-default-features --features std
cargo build -p tiqian --release
# V5：工作区及示例
cargo check --workspace --all-targets
cargo test --workspace --all-targets
cargo run -p tiqian-demo --release
```

性能对照沿用[开发指南](../dev-guide.md)的同机交替测量方法。下列命令用于既有段落基准；新增省略场景须单独准备输入，在迭代记录注明参数。计时与分配分开，比较 `layout` 最小值及分配次数。关闭时不新增标记相关堆分配，未触发时无标记 shaping；若常规路径出现稳定回退，先定位再验收。

```shell
cargo run -p tiqian-bench --release --bin paragraph-layout-bench -- --iterations 1000 --warmup 50 --widths 672,360,960 --scale 1
cargo run -p tiqian-bench --release --bin paragraph-layout-bench -- --count-allocations --widths 672 --warmup 10 --iterations 30
```

## 决策/变更日志

| 日期 | 变更 | 说明 |
| --- | --- | --- |
| 2026-12-26 | 完成 P0，建立设计基线与任务清单 | 两方向独立配置，统一便捷入口；先按原约束触发，再应用 offset。10 项既有用例通过，尚未开始编码。 |
| 2026-12-26 | 完成 P1 | 实际行盒底边参与可见行限制，诊断区分两个限制，运行时过滤不可见对象。新增 3 项回归通过。 |
| 2026-12-26 | 完成 P2 | 接入两方向配置、marker shaping、样式继承和安全候选边界，专项与回归验证通过，关联当前 `feat` 迭代记录。 |
| 2026-12-26 | 完成 P3 | 接入触发判断、方向优先级、offset 预算、目标行截断与重测；公开绘制、查询和交互几何留待 P4。专项与完整集成验证通过。 |
| 2026-12-26 | P3 第二轮复查 | D4 明确超长簇内的二分与邻域复核，保留实测预算约束。复用断行配置、行解、标记字形和高度限制。 |
| 2026-12-26 | P4 自动化验证 | 行盒公开标记、隐藏范围和字形位置。查询、编辑光标、重放与 demo 接入，待人工验收。 |
| 2026-12-26 | P4 桌面样张 | `--ellipsis` 展示五种省略场景，保留默认文档与基准入口。 |
| 2026-12-26 | P4 验收与 P5 测量 | 用户完成窗口验收。V1–V5 通过，普通样张未触发时没有新增分配或塑形。西文标题和 URL 触发后有大量局部重塑。 |
| 2026-12-26 | P5 优化与复验 | 按 D4 在局部塑形前检查宽度下界。360px URL 塑形调用从 108 降到 6，标题从 61 降到 7。专项 44 项、完整集成 1467 项通过，57 份 golden 无变化。 |
