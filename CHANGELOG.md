# 更新日志

## 0.1.1 — 2026-12-04

- 修复 Java record 多字段时多出一个前导逗号的问题，生成结果可编译。
- 修复 Kotlin 空对象/空嵌套对象多出一个右花括号的问题。
- 增加对话框入口的回归测试，并用本地 `javac` 编译 record 输出。

## 0.1.0 — 2026-12-04

首个版本。

- 编辑器右键菜单 `POJO ⇄ JSON`：`Copy as JSON` / `Copy as JSON Schema` / 转换对话框。
- 从类生成 JSON 示例：字段类型、嵌套类、枚举、集合、`@JsonProperty`、`@JsonIgnore`。
- 从类生成 JSON Schema（draft 2020-12）：属性、必填、格式、枚举。
- 从 JSON / JSON Schema 生成 Java POJO：嵌套类、对象数组合并、`$defs`/`$ref`、`format`。
- Lombok `@Data` / `@Getter`+`@Setter` / `@Value`、Java record、纯 getter/setter。
- 设置页：包名、缩进、BigDecimal、Jackson 注解、嵌套类。
- 插入当前编辑器；`editor.write` 未授权时复制到剪贴板。
