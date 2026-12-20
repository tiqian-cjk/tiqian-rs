# 2026-12-20 Generation 公开递增入口

> 状态：已完成
>
> 分类：feat
>
> 关联设计：[PlainEditor 与 IME](../adr/R0014-plain-editor-and-ime.md)

## 目标

让上层编辑器能够复用 tiqian `Generation` 作为统一的状态变化代号，而不需要维护平行的状态版本类型。

## 设计

`Generation` 新增公开方法：

```rust
pub fn bump(&mut self)
```

实现复用内部 `nudge`，递增规则与既有行为一致。`PlainEditor` 自身的状态更新仍使用原递增路径。

## 兼容性

- 仅新增公开方法，不改变现有 `Generation` 的比较语义与递增时机；
- 布局输出、字形与 fixture golden 不变；
- 回滚方式：移除 `Generation::bump` 与调用方使用处。

## 验证

1. `cargo test --all-targets`：全部通过，`tiqian-tests` 集成测试 1418 项。
2. huozi 侧使用该入口的富文本编辑器与布局缓存测试全部通过。
3. `git diff --check`：通过。
