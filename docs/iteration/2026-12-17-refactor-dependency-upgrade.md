# 依赖版本升级与字体后端 API 迁移

## 目标与范围

将仓库当前可更新的直接依赖升级到最新稳定版本，并在升级 `tiqian-demo` 字体相关依赖时消除既有
`skrifa`、`read-fonts` 多版本依赖。本次不改变 `tiqian` 核心库的排版行为、公开 API、feature 组合
与 fixture golden。

目标版本矩阵：

| crate | 当前 | 目标 | 说明 |
| --- | --- | --- | --- |
| `hashbrown` | 0.17.1 | 0.17.2 | 仅更新 lockfile |
| `log` | 0.4.34 | 0.4.35 | 仅更新 lockfile |
| `portable-atomic-util` | 0.2.7 | 0.2.8 | 仅更新 lockfile |
| `harfrust` | 0.13.3 | 0.16.2 | `tiqian-demo`，存在 shaping API 迁移 |
| `skrifa` | 0.46.2 | 0.50.0 | `tiqian-demo` |
| `vello` | 0.10.0 | 0.12.1 | `tiqian-demo`，联动 `wgpu` 29 → 30 |
| `pollster` | 1.0.1 | 1.0.3 | 仅更新 lockfile |
| `winit` | 0.30.13 | 0.30.13 | 保持 0.30，不引入 0.31 beta |

`harfrust`、`skrifa`、`vello` 必须作为一组同时升级：

- `harfrust 0.16.2` 依赖 `read-fonts ^0.47.0`
- `skrifa 0.50.0` 依赖 `read-fonts ^0.47.0`
- `vello 0.12.1` 依赖 `skrifa ^0.50.0` 与 `wgpu ^30.0.0`
- `read-fonts 0.47.0` 依赖 `font-types ^0.12.7`

升级后 `skrifa`、`read-fonts`、`font-types` 均只应保留单版本。`harfrust` 的可选 `icu` feature
默认关闭；即使后续启用，其 `icu_properties ^2.3.0` 要求与主库 `2.4.0` 兼容。

## 设计

1. **依赖版本收敛**：修改 `crates/tiqian-demo/Cargo.toml` 中 `harfrust`、`skrifa`、`vello` 的
   版本约束，并通过 `cargo update` 刷新 lockfile；`tiqian` 主库仅刷新 lockfile 中的 patch 版本。
2. **harfrust 0.16 API 迁移**：调整 `crates/tiqian-demo/src/font_backend.rs`：
   - `FontRef` 改为 `Font::new(bytes, 0)`，校验失败仍映射为 demo 明确错误。
   - `ShaperData` / `ShaperInstance` 改为缓存基础 `harfrust::Font` 与按字重缓存的变体 `Font`；
     `harfrust::Font` 共享表布局缓存，`ShaperFont::new(&font)` 复用该缓存。不得在每次 shaping 时
     重新构造基础 `Font`，以免重新引入此前已消除的 GSUB/GPOS 重复解析开销。
   - `UnicodeBuffer` 改为 `harfrust::Buffer`；`Language` 改为 `Option<Language>` 设置；
     `ShaperFont` + `harfrust::shape(&shaper_font, &mut buffer, ShapeOptions)` 返回
     `Result<(), ShapeError>`，随后从 buffer 读取 glyph info 与 position。
   - `ShapePlan::new` 改为基于 `Font`、`Option<Script>`、`Option<&Language>` 与 features 构建；
     保留现有 `ShapePlan` 缓存键（字重、direction、script、locale、features），script 类型随
     0.16 调整为 `Option<Script>`。
   - `Variation` 使用 `harfrust::font::Variation` 或 `("wght", weight)` 传入变体构建器。
3. **skrifa / vello / wgpu 适配**：验证 `skrifa` 0.50 与 `vello` 0.12.1 现有调用兼容；如编译
   暴露签名或导出路径变化，按最小改动修正 demo 代码，不改动核心库。
4. **性能回归防护**：保持 `ShapePlan` 缓存、字重变体缓存和 `glyph_bounds` 缓存语义不变，并用
   `paragraph-layout-bench` 对比升级前后耗时与分配。

## 实施步骤

1. 记录基线：运行 `cargo tree -d --workspace` 保存当前重复依赖，构建 release bench 二进制并记录
   `paragraph-layout-bench` 基线（固定参数）。
2. 更新 `crates/tiqian-demo/Cargo.toml` 的 `harfrust`、`skrifa`、`vello` 版本与 lockfile，立即用
   `cargo tree -d --workspace` 确认 `skrifa` / `read-fonts` / `font-types` 已收敛为单版本。
3. 迁移 `crates/tiqian-demo/src/font_backend.rs` 到 harfrust 0.16 API，同时保留并审视字体加载、
   变体实例与 ShapePlan 缓存逻辑。
4. 修复 `tiqian-demo` 中 skrifa / vello / wgpu 升级带来的编译差异，确认 `tiqian` 主库无源码改动。
5. 运行完整验证、对比升级前后 bench 数据，并把结果写回本文档。
6. 按需更新持续维护文档；本次不涉及与 Kotlin 上游的行为同步，预计无需修改
   `docs/key-differences.md` / `docs/tracking.md` / ADR。

## 兼容性与回滚

- 核心库 `tiqian` 的依赖与 feature 不变，仅 lockfile 中 patch 版本变化。
- 整个升级以三个 demo 依赖同步变更为边界；若迁移或性能验证失败，回滚本文档对应的
  `Cargo.toml`、`Cargo.lock` 与 demo 源码改动即可恢复原有依赖组合。

## 验证

- `cargo check --all-targets`
- `cargo test --all-targets`
- `cargo test -p tiqian --lib --no-default-features --features no-std`
- `cargo test -p tiqian-tests --no-default-features --features no-std`
- `cargo tree -d --workspace`：确认 `skrifa`、`read-fonts`、`font-types` 均无重复版本。
- `cargo run -p tiqian-bench --release --bin paragraph-layout-bench -- --annotation-cold --widths 672 --warmup 5 --iterations 50`（升级前后对比；如环境不允许则记录未测量）
- `git diff --check`

## 实施记录

- 已同步更新 `crates/tiqian-demo/Cargo.toml` 中 `harfrust`、`skrifa`、`vello` 约束，并刷新 `Cargo.lock`。
- `tiqian` lockfile 中 `hashbrown`、`log`、`portable-atomic-util` 已升至最新 patch；`pollster` 随 lockfile 升至 `1.0.3`。
- `font_backend.rs` 完成 harfrust 0.16 迁移：基础 `Font` 与按字重变体缓存、`Buffer` 与
  `harfrust::shape` 新调用路径、基于 `Font` 的 `ShapePlan` 缓存；`skrifa` 0.50 调用保持兼容，
  无需改动。
- `app.rs` 仅随 wgpu 30 将 `surface_texture.present()` 调整为 `queue.present(surface_texture)`。

升级后 `cargo tree -d --workspace` 中 `skrifa`、`read-fonts`、`font-types`、`harfrust`、
`vello` 均只保留单版本；lockfile 摘要：`harfrust 0.16.2`、`skrifa 0.50.0`、
`read-fonts 0.47.0`、`font-types 0.12.7`、`vello 0.12.1`、`wgpu 30.0.2`。
剩余 `hashbrown` 0.16.1 仅来自 wgpu 生态的 `gpu-allocator 0.28.0`，与主库 `hashbrown 0.17.2`
不构成同一依赖链的新增重复。

## 验证记录

以下验证均通过：

- `cargo check --all-targets`
- `cargo test --all-targets`（1380 项核心/集成测试通过，含 demo 字体后端测试）
- `cargo test -p tiqian --lib --no-default-features --features no-std`（35 项通过）
- `cargo test -p tiqian-tests --no-default-features --features no-std`（1380 项通过）
- `cargo tree -d --workspace`：`skrifa` / `read-fonts` / `font-types` 无重复版本
- `git diff --check`

性能对比（默认关闭 `debug-info`，`paragraph-layout-bench --annotation-cold --widths 672
--warmup 5 --iterations 50`，升级前后交替计时）：

| 版本 | layout min (ms/页) | layout median (ms/页) |
| --- | ---: | ---: |
| 升级前 A1 | 2.681 | 2.714 |
| 升级后 B1 | 2.368 | 2.395 |
| 升级前 A2 | 2.644 | 2.676 |
| 升级后 B2 | 2.421 | 2.444 |

升级后 `layout` 中位数下降约 9%–12%，未出现回退；`--count-allocations` 固定参数运行下
`engine.layout` 的 `alloc_calls` 中位数升级前后均为 `46592`，分配计数无变化。

## 状态

实施与验证完成。
