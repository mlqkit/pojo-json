# POJO JSON

OpenIDEA 插件：在 Java/Kotlin 类里右键，把类导出为 **JSON** 或 **JSON Schema**；
也可以把 JSON / JSON Schema 反向生成 **Java POJO 或 Kotlin data class**，按需加上
Lombok、Record、注释与 Jackson 注解。

## 安装

- 在 OpenIDEA 的 **设置 › 插件 › Marketplace** 搜索 **POJO JSON**（`mlqk.pojo-json`）
- 或从 [Releases](https://github.com/mlqkit/pojo-json/releases) 下载 `.oiplugin`，
  用 **设置 › 插件 › 从磁盘安装** 选择

## 快速开始

1. 在 Java/Kotlin 类中右键 → `POJO ⇄ JSON` → `Copy as JSON` / `Copy as JSON Schema`
2. 按 `Alt+S` 打开转换对话框，粘贴 JSON 或 JSON Schema，选择语言、注释样式、Lombok
3. 点「生成预览」，再点「写入新文件」或「插入编辑器」；新建文件默认在当前目录，
   目录可从项目的源码目录树里选

## 功能

- **类 → JSON**：编辑器右键 `POJO ⇄ JSON` ▸ `POJO: Copy as JSON`，按字段类型生成
  示例 JSON 并复制到剪贴板。
- **类 → JSON Schema**：同一子菜单里的 `Copy as JSON Schema`，生成
  draft 2020-12 的 Schema，包含 `properties`、`required`、`format`、枚举，
  以及类与字段的 Javadoc/KDoc `description`。
- **JSON / JSON Schema → POJO**：`POJO: JSON / JSON Schema to POJO…`（默认 `Alt+S`）
  打开对话框，粘贴内容、指定类名，预览后写入。
- **目标语言**：对话框里直接切换 **Java / Kotlin**；Kotlin 生成 `data class`，
  可空字段带 `?` 和 `= null`。
- **注释**：可开关，并可选 **文档注释**（多行 `/** … */`）或 **单行注释**（`//`）；
  JSON Schema 的类/字段 `description` 会写进注释。
- **Lombok**：多选 `@Data`、`@Getter`、`@Setter`、`@Value`、`@NoArgsConstructor`、
  `@AllArgsConstructor`、`@Builder`；一个都不选时生成纯 getter/setter（仅 Java）。
- **构造方法**：可选无参 / 全参构造，生成了就放在类体最上方；与 Lombok 的构造注解
  互斥，选了 Lombok 注解就不再重复生成。
- **序列化**：可选 `implements Serializable`（Java 附带 `serialVersionUID`；
  Kotlin 为 `: java.io.Serializable`）。
- **输出位置**：默认新建文件；文件名取类名，目录用**分层树**从当前项目内已有的源码
  目录中选择（像 IDE 的包选择器），默认「当前目录」（当前文件所在目录）。也可切换为
  插入当前编辑器。
- **界面语言**：可切换中文 / English（默认中文）；类名、输入类型、语言、注释样式、
  Lombok、构造、序列化、输出位置、目录和界面语言都会记住，下次打开自动恢复。
- **Record**：Java 16+ 的 `record` 形式。
- **Jackson**：字段名与 JSON 名不同时生成 `@JsonProperty`；导出时识别
  `@JsonProperty` 与 `@JsonIgnore`。

## 识别范围

导出一侧（读当前文件）：

- Java 类、record、enum、嵌套类；Kotlin 类的属性与主构造器 `val`/`var`。
- 字段修饰符与集合/泛型：`List`、`Set`、`Map`、数组、`Optional`。
- 常用类型：基本类型、`BigDecimal`、`String`、`UUID`、`LocalDate`、
  `LocalTime`、`LocalDateTime`、`Instant`、`Date`。
- 静态字段、`transient` 字段、`@JsonIgnore` 字段不会导出。

生成一侧：

- JSON 推断嵌套对象、对象数组（合并键，缺失键变为可空）、整数/小数/布尔/字符串。
- JSON Schema 读取 `type`、`properties`、`required`、`items`、`$defs`/
  `definitions`、本地 `$ref`、`allOf` 与常见 `format`。
- `BigDecimal`、`java.time`、`UUID` 会按需生成 import。

## 设置

`设置 › 工具 › POJO JSON`（或命令 `POJO: Open Settings`）：

| 设置 | 默认 | 说明 |
| --- | --- | --- |
| `Target language` | Java | Java 或 Kotlin；对话框里可临时切换 |
| `Dialog language` | 中文 | 对话框界面语言，也可在对话框里切换 |
| `Generate comments` | 是 | 把 Schema 的 `description` 生成为注释 |
| `Comment style` | 文档注释 | `/** */` 或 `//` |
| `New file directory` | 空 | 新建文件的默认目录；对话框里从项目源码目录下拉选择 |
| `No-argument constructor` | 是 | Java；与 `@NoArgsConstructor` 互斥 |
| `All-arguments constructor` | 是 | Java；与 `@AllArgsConstructor` 互斥 |
| `implements Serializable` | 否 | Java 加 `serialVersionUID`；Kotlin 实现 `java.io.Serializable` |
| `Lombok` | 仅 `@Data` | 复选框多选；全不选时生成普通 getter/setter |
| `Generate Java records` | 否 | 用 record 代替类 |
| `Package name` | 空 | 生成的 `package` 声明 |
| `Indent width` | 4 | 2 或 4 个空格 |
| `Use BigDecimal for decimals` | 是 | 否则用 `double` |
| `Add @JsonProperty` | 是 | JSON 名与字段名不同时加注解 |
| `Nested classes` | 是 | 相关类作为静态嵌套类放在同一文件 |

## 权限

- `editor.read`：读取当前文件与光标位置。
- `project.read`：按类名读取项目中同名的其他源文件（字段类型、父类），让导出结果不再只有 `null`。
- `clipboard`：复制生成结果。
- `editor.write`（可选）：把 POJO 插入当前编辑器；未授权时自动改为复制。
- `project.write`（可选）：在当前文件同目录新建 `.java` / `.kt`；未授权或拒绝时改为复制。
  只写用户点「写入新文件」时指定的那一个文件，不会改写已有文件（同名已存在会直接报错）。
- `storage`：记住对话框里的选择（界面语言、类名、输入类型、目标语言、注释、Lombok、输出位置），
  只保存在插件自己的存储里，不上传。

不申请网络、进程、项目写文件或剪贴板读取；插件只读当前编辑器，不联网、不改项目文件。

## 已知限制

- 导出会按类名到项目里查找字段类型与父类；找不到的类型导出为 `null`/`{}`。
- Kotlin 生成使用 `data class`；Lombok、Record、getter/setter 设置只对 Java 生效。
- Kotlin 插入到已有文件时同样会省略 `package`/`import`，需要自行补 import。
- 「新建文件」只在当前文件所在目录创建，文件名取类名；同名文件存在时不会覆盖。
- JSON Schema 的复杂组合（`oneOf` 分支合并、条件 schema）只取第一个可用分支。
- 数组根节点生成的是「单个元素」的类，文件顶部会注明。
- 插入到非空文件时只插入类声明，`package` 与 `import` 行会被省略，需要按 IDE
  的提示自行补全；空文件则插入完整代码。

## 开发

```sh
cargo test
openidea-plugin build
openidea-plugin pack . --key ../../keys/mlqk.key --publisher mlqk
```

`plugin.toml` 在仓库根目录；SDK 是 `sdk/openidea-plugin` 的 vendored 副本，
见 `NOTICE.md`。

## 关于

- 只读当前编辑器与项目源码；不联网、不执行程序、不读项目外文件。
- 写文件只在用户点「写入新文件」时发生，且只创建目标文件；同名已存在时拒绝，
  不会覆盖已有文件。
- 对话框的选择（语言、类名、注释、Lombok、构造、序列化、目录等）保存在插件自己的
  `storage` 里，不上传。

## 许可证

Apache-2.0，全文见 [LICENSE](LICENSE)。随仓库的 OpenIDEA SDK 来源见
[NOTICE.md](NOTICE.md)。
