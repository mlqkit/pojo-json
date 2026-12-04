//! POJO JSON — exports a Java/Kotlin class as JSON or JSON Schema, and turns
//! JSON or JSON Schema back into Java POJOs.
//!
//! Two surfaces:
//! - editor context menu / commands: copy the class under the caret as JSON or
//!   JSON Schema to the clipboard;
//! - a modal dialog: paste JSON or JSON Schema, preview the generated POJOs,
//!   then insert them at the caret or copy them.

pub mod generate;
pub mod parse;

use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    Context, Error, Invocation, NotificationLevel, Plugin, Range, TextEdit, host, register_plugin,
};

const DIALOG_ID: &str = "convert";

#[derive(Default)]
pub struct PojoJson;

#[derive(Clone, Copy)]
enum Export {
    Json,
    Schema,
}

/// What the dialog remembers between openings: the user's choices, not the
/// pasted JSON itself.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DialogPrefs {
    ui_lang: String,
    class_name: String,
    kind: String,
    language: String,
    comments: Option<bool>,
    comment_style: String,
    lombok: Option<Vec<String>>,
    output: String,
    directory: String,
    ctor_no_args: Option<bool>,
    ctor_all_args: Option<bool>,
    serializable: Option<bool>,
}

impl DialogPrefs {
    fn sanitized(mut self) -> Self {
        if !matches!(self.ui_lang.as_str(), "zh" | "en") {
            self.ui_lang.clear();
        }
        if !matches!(self.kind.as_str(), "auto" | "json" | "schema") {
            self.kind = "auto".into();
        }
        if !matches!(self.language.as_str(), "java" | "kotlin") {
            self.language = "java".into();
        }
        if !matches!(self.output.as_str(), "current" | "file") {
            self.output = "file".into();
        }
        if !matches!(self.comment_style.as_str(), "javadoc" | "line") {
            self.comment_style.clear();
        }
        self.directory = self.directory.chars().take(300).collect();
        if let Some(values) = &mut self.lombok {
            values.retain(|value| {
                matches!(
                    value.as_str(),
                    "data" | "getter" | "setter" | "value" | "noargs" | "allargs" | "builder"
                )
            });
        }
        self.class_name = self.class_name.chars().take(120).collect();
        self
    }
}

const PREFS_KEY: &str = "dialog-prefs";

fn load_prefs() -> DialogPrefs {
    host::storage::get(PREFS_KEY)
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str::<DialogPrefs>(&text).ok())
        .unwrap_or_default()
}

fn save_prefs(prefs: &DialogPrefs) {
    if let Ok(text) = serde_json::to_string(prefs) {
        let _ = host::storage::set(PREFS_KEY, &text);
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DialogMsg {
    #[serde(default)]
    op: String,
    #[serde(default)]
    input: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    comments: Option<bool>,
    #[serde(default)]
    comment_style: String,
    #[serde(default)]
    lombok: Option<Vec<String>>,
    #[serde(default)]
    ctor_no_args: Option<bool>,
    #[serde(default)]
    ctor_all_args: Option<bool>,
    #[serde(default)]
    serializable: Option<bool>,
    #[serde(default)]
    directory: String,
    #[serde(default)]
    target: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    prefs: Option<DialogPrefs>,
}

impl PojoJson {
    fn export(&self, ctx: &Invocation, export: Export) -> Result<Option<String>, Error> {
        let (mut parsed, class) = current_class(ctx)?;
        // Fields often live in sibling classes (`TestSampleInfoBo`) and in a
        // shared base class; pull those files in so the export is complete.
        if let Some(project) = ctx.project() {
            expand_types(&mut parsed, &project);
        }
        let value = match export {
            Export::Json => generate::sample_json(&parsed, &class),
            Export::Schema => generate::schema_json(&parsed, &class),
        };
        let text = serde_json::to_string_pretty(&value)
            .map_err(|error| Error::Failed(error.to_string()))?;
        host::copy_to_clipboard(&text)?;
        let what = match export {
            Export::Json => "JSON",
            Export::Schema => "JSON Schema",
        };
        let fields = class
            .fields
            .iter()
            .filter(|field| !field.ignored && !field.is_static && !field.is_transient)
            .count();
        host::notify(
            NotificationLevel::Info,
            "POJO JSON",
            &format!("已复制 {} 的 {what}（{fields} 个字段）", class.name),
        );
        Ok(None)
    }

    fn options(&self, language: Option<generate::Language>) -> generate::Options {
        generate::Options {
            language: language.unwrap_or_else(|| {
                generate::Language::from_setting(host::setting_string("language").as_deref())
            }),
            comments: host::setting_bool("comments").unwrap_or(true),
            comment_style: generate::CommentStyle::from_setting(
                host::setting_string("commentStyle").as_deref(),
            ),
            lombok: generate::LombokOptions {
                data: host::setting_bool("lombokData").unwrap_or(true),
                getter: host::setting_bool("lombokGetter").unwrap_or(false),
                setter: host::setting_bool("lombokSetter").unwrap_or(false),
                value: host::setting_bool("lombokValue").unwrap_or(false),
                no_args: host::setting_bool("lombokNoArgs").unwrap_or(false),
                all_args: host::setting_bool("lombokAllArgs").unwrap_or(false),
                builder: host::setting_bool("lombokBuilder").unwrap_or(false),
            },
            use_record: host::setting_bool("useRecord").unwrap_or(false),
            ctor_no_args: host::setting_bool("ctorNoArgs").unwrap_or(true),
            ctor_all_args: host::setting_bool("ctorAllArgs").unwrap_or(true),
            serializable: host::setting_bool("serializable").unwrap_or(false),
            package: host::setting_string("packageName").unwrap_or_default().trim().to_string(),
            indent: host::setting_number("indent")
                .map(|value| value.clamp(1.0, 8.0) as usize)
                .unwrap_or(4),
            big_decimal: host::setting_bool("bigDecimal").unwrap_or(true),
            json_property: host::setting_bool("jsonProperty").unwrap_or(true),
            nested: host::setting_bool("nested").unwrap_or(true),
        }
    }

    fn settings_payload(&self, ctx: &Invocation) -> serde_json::Value {
        let (project_directories, current_directory) = project_directories(ctx);
        serde_json::json!({
            "projectDirectories": project_directories,
            "currentDirectory": current_directory,
            "type": "settings",
            "language": host::setting_string("language").unwrap_or_else(|| "java".into()),
            "uiLanguage": host::setting_string("uiLanguage").unwrap_or_else(|| "zh".into()),
            "comments": host::setting_bool("comments").unwrap_or(true),
            "commentStyle": host::setting_string("commentStyle").unwrap_or_else(|| "javadoc".into()),
            "outputDirectory": host::setting_string("outputDirectory").unwrap_or_default(),
            "ctorNoArgs": host::setting_bool("ctorNoArgs").unwrap_or(true),
            "ctorAllArgs": host::setting_bool("ctorAllArgs").unwrap_or(true),
            "serializable": host::setting_bool("serializable").unwrap_or(false),
            "lombokData": host::setting_bool("lombokData").unwrap_or(true),
            "lombokGetter": host::setting_bool("lombokGetter").unwrap_or(false),
            "lombokSetter": host::setting_bool("lombokSetter").unwrap_or(false),
            "lombokValue": host::setting_bool("lombokValue").unwrap_or(false),
            "lombokNoArgs": host::setting_bool("lombokNoArgs").unwrap_or(false),
            "lombokAllArgs": host::setting_bool("lombokAllArgs").unwrap_or(false),
            "lombokBuilder": host::setting_bool("lombokBuilder").unwrap_or(false),
            "useRecord": host::setting_bool("useRecord").unwrap_or(false),
            "packageName": host::setting_string("packageName").unwrap_or_default(),
            "indent": host::setting_number("indent").unwrap_or(4.0) as u32,
            "bigDecimal": host::setting_bool("bigDecimal").unwrap_or(true),
            "jsonProperty": host::setting_bool("jsonProperty").unwrap_or(true),
            "nested": host::setting_bool("nested").unwrap_or(true),
            "suggestedName": suggested_name(ctx),
            "locale": host::locale(),
            "prefs": load_prefs(),
        })
    }

    fn generate(&self, msg: &DialogMsg) -> Result<String, String> {
        let input = msg.input.trim();
        if input.is_empty() {
            return Err(tr(&msg.lang, "请先粘贴 JSON 或 JSON Schema", "Paste JSON or JSON Schema first"));
        }
        let value: serde_json::Value =
            serde_json::from_str(input).map_err(|error| format!("解析失败：{error}"))?;
        let schema = match msg.kind.as_str() {
            "schema" => true,
            "json" => false,
            _ => generate::detect_schema(&value),
        };
        let name = if msg.name.trim().is_empty() {
            "Root".to_string()
        } else {
            msg.name.trim().to_string()
        };
        let language = if msg.language.trim().is_empty() {
            None
        } else {
            Some(generate::Language::from_setting(Some(&msg.language)))
        };
        let mut options = self.options(language);
        if let Some(comments) = msg.comments {
            options.comments = comments;
        }
        if let Some(values) = &msg.lombok {
            options.lombok = generate::LombokOptions::from_annotations(values);
        }
        if !msg.comment_style.trim().is_empty() {
            options.comment_style =
                generate::CommentStyle::from_setting(Some(&msg.comment_style));
        }
        if let Some(value) = msg.ctor_no_args {
            options.ctor_no_args = value;
        }
        if let Some(value) = msg.ctor_all_args {
            options.ctor_all_args = value;
        }
        if let Some(value) = msg.serializable {
            options.serializable = value;
        }
        if schema {
            generate::from_schema(input, &name, &options)
        } else {
            generate::from_json(input, &name, &options)
        }
    }

    fn insert(&self, ctx: &Invocation, msg: &DialogMsg) -> Result<serde_json::Value, Error> {
        if msg.target == "file" {
            return self.write_new_file(ctx, msg);
        }
        let code = &msg.code;
        let Some(editor) = ctx.editor() else {
            return copied(
                code,
                &tr(&msg.lang, "没有打开的编辑器，已复制到剪贴板", "No editor is open; copied to the clipboard"),
            );
        };
        let document = editor.document()?;
        let position = editor
            .selections()
            .ok()
            .and_then(|ranges| ranges.first().map(|range| range.start))
            .unwrap_or_default();
        let text = for_insert(code, &document.text);
        let edit = TextEdit { range: Range::new(position, position), text };
        match editor.apply_edits(document.version, &[edit]) {
            Ok(_) => Ok(serde_json::json!({
                "type": "done",
                "action": "inserted",
                "message": tr(&msg.lang, "已插入到当前编辑器", "Inserted into the current editor"),
            })),
            Err(Error::Denied(_)) => copied(
                code,
                &tr(
                    &msg.lang,
                    "editor.write 未授权，已复制到剪贴板",
                    "editor.write is not granted; copied to the clipboard",
                ),
            ),
            Err(error) => Err(error),
        }
    }

    fn write_new_file(
        &self,
        ctx: &Invocation,
        msg: &DialogMsg,
    ) -> Result<serde_json::Value, Error> {
        let code = &msg.code;
        let Some(editor) = ctx.editor() else {
            return copied(
                code,
                &tr(
                    &msg.lang,
                    "没有打开的编辑器，无法确定新文件目录；已复制到剪贴板",
                    "No editor is open to choose a directory; copied to the clipboard",
                ),
            );
        };
        let Some(project) = ctx.project() else {
            return copied(
                code,
                &tr(
                    &msg.lang,
                    "没有打开的项目，无法创建文件；已复制到剪贴板",
                    "No project is open; copied to the clipboard",
                ),
            );
        };
        let name = generate::class_name(&msg.name);
        let extension = if generate::Language::from_setting(Some(&msg.language))
            == generate::Language::Kotlin
        {
            "kt"
        } else {
            "java"
        };
        let directory = msg.directory.trim().replace('\\', "/");
        let dir = if directory.is_empty() {
            let source = editor.path();
            let Some((dir, _)) = source.rsplit_once(['/', '\\']) else {
                return copied(
                    code,
                    &tr(
                        &msg.lang,
                        "当前文件没有目录，已复制到剪贴板",
                        "The current file has no directory; copied to the clipboard",
                    ),
                );
            };
            if dir.is_empty() {
                return copied(
                    code,
                    &tr(
                        &msg.lang,
                        "当前文件没有目录，已复制到剪贴板",
                        "The current file has no directory; copied to the clipboard",
                    ),
                );
            }
            dir.to_string()
        } else {
            if directory.starts_with('/') || directory.chars().nth(1) == Some(':') {
                return Ok(serde_json::json!({
                    "type": "error",
                    "message": tr(
                        &msg.lang,
                        "目录必须是项目相对路径",
                        "The directory must be relative to the project",
                    ),
                }));
            }
            let clean = directory.trim_matches('/').trim_end_matches('/');
            let root = project.root()?;
            let root = root.trim_end_matches(['/', '\\']);
            let candidate = format!("{root}/{clean}");
            if !project.exists(&candidate).unwrap_or(false) {
                return Ok(serde_json::json!({
                    "type": "error",
                    "message": if msg.lang == "en" {
                        format!("Directory does not exist: {clean}")
                    } else {
                        format!("目录不存在：{clean}")
                    },
                }));
            }
            candidate
        };
        let path = format!("{dir}/{name}.{extension}");
        if project.exists(&path).unwrap_or(false) {
            return Ok(serde_json::json!({
                "type": "error",
                "message": if msg.lang == "en" {
                    format!("The file already exists: {path}")
                } else {
                    format!("文件已存在：{path}")
                },
            }));
        }
        match project.write_file(&path, code) {
            Ok(()) => {
                let _ = host::open_location(&path, 0, 0);
                Ok(serde_json::json!({
                    "type": "done",
                    "action": "created",
                    "message": if msg.lang == "en" {
                        format!("Created {name}.{extension}")
                    } else {
                        format!("已创建 {name}.{extension}")
                    },
                }))
            }
            Err(Error::Denied(_)) => copied(
                code,
                &tr(
                    &msg.lang,
                    "project.write 未授权，已复制到剪贴板",
                    "project.write is not granted; copied to the clipboard",
                ),
            ),
            Err(error) => Err(error),
        }
    }
}

fn tr(lang: &str, zh: &str, en: &str) -> String {
    if lang == "en" { en.to_string() } else { zh.to_string() }
}

fn localize_error(message: String, lang: &str) -> String {
    if lang != "en" {
        return message;
    }
    for (zh, en) in [
        ("JSON 解析失败：", "Invalid JSON: "),
        ("JSON Schema 解析失败：", "Invalid JSON Schema: "),
        (
            "JSON 根节点必须是对象或对象数组",
            "The JSON root must be an object or an array of objects",
        ),
        (
            "无法从 JSON 推断根类型",
            "Cannot infer a class from the JSON root",
        ),
        (
            "Schema 的根类型必须是 object（或由 object 组成的 array）",
            "The schema root must be an object, or an array of objects",
        ),
        (
            "请先粘贴 JSON 或 JSON Schema",
            "Paste JSON or JSON Schema first",
        ),
    ] {
        if message == zh {
            return en.to_string();
        }
        if let Some(rest) = message.strip_prefix(zh) {
            return format!("{en}{rest}");
        }
    }
    message
}

fn copied(code: &str, message: &str) -> Result<serde_json::Value, Error> {
    host::copy_to_clipboard(code)?;
    Ok(serde_json::json!({
        "type": "done",
        "action": "copied",
        "message": message,
    }))
}

impl Plugin for PojoJson {
    fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {
        Ok(())
    }

    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        match id {
            "copy-json" => self.export(ctx, Export::Json),
            "copy-schema" => self.export(ctx, Export::Schema),
            "convert" => {
                host::reveal_view(DIALOG_ID)?;
                Ok(None)
            }
            "settings" => {
                host::open_settings(None)?;
                Ok(None)
            }
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }
}

impl Views for PojoJson {
    fn render(
        &mut self,
        _view: &str,
        _viewport: Option<Viewport>,
        _ctx: &Invocation,
    ) -> Result<View, Error> {
        Ok(View::message("JSON / JSON Schema → POJO"))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != DIALOG_ID {
            return Ok(());
        }
        if event.closed() {
            return Ok(());
        }
        let ViewEvent::Message(text) = event else {
            return Ok(());
        };
        let msg: DialogMsg = serde_json::from_str(&text).unwrap_or_default();
        if msg.op == "prefs" {
            if let Some(prefs) = &msg.prefs {
                save_prefs(&prefs.clone().sanitized());
            }
            return Ok(());
        }
        let payload = match msg.op.as_str() {
            "hello" => self.settings_payload(ctx),
            "generate" => match self.generate(&msg) {
                Ok(code) => serde_json::json!({
                    "type": "result",
                    "code": code,
                    "root": generate::class_name(&msg.name),
                }),
                Err(message) => serde_json::json!({
                    "type": "error",
                    "message": localize_error(message, &msg.lang),
                }),
            },
            "insert" => match self.insert(ctx, &msg) {
                Ok(payload) => payload,
                Err(error) => serde_json::json!({ "type": "error", "message": error.to_string() }),
            },
            "copy" => match host::copy_to_clipboard(&msg.code) {
                Ok(()) => serde_json::json!({
                    "type": "done",
                    "action": "copied",
                    "message": tr(&msg.lang, "已复制到剪贴板", "Copied to the clipboard"),
                }),
                Err(error) => serde_json::json!({ "type": "error", "message": error.to_string() }),
            },
            _ => return Ok(()),
        };
        let _ = host::post_view_message(DIALOG_ID, &payload.to_string());
        Ok(())
    }
}

/// Source directories inside the project, as project-relative paths, plus the
/// directory of the file open in the editor.
fn project_directories(ctx: &Invocation) -> (Vec<String>, String) {
    let Some(project) = ctx.project() else {
        return (Vec::new(), String::new());
    };
    let Ok(root) = project.root() else {
        return (Vec::new(), String::new());
    };
    let root = root.replace('\\', "/");
    let root = root.trim_end_matches('/').to_string();
    let mut dirs = std::collections::BTreeSet::new();
    for pattern in ["**/*.java", "**/*.kt"] {
        let Ok(files) = project.find_files(pattern, 2_000) else {
            continue;
        };
        for file in files {
            let file = file.replace('\\', "/");
            if let Some((parent, _)) = file.rsplit_once('/')
                && let Some(relative) = parent.strip_prefix(&format!("{root}/"))
                && !relative.is_empty()
            {
                dirs.insert(relative.to_string());
            }
        }
    }
    let current = ctx
        .editor()
        .and_then(|editor| {
            let path = editor.path().replace('\\', "/");
            let parent = path.rsplit_once('/')?.0;
            parent.strip_prefix(&format!("{root}/")).map(str::to_string)
        })
        .unwrap_or_default();
    (dirs.into_iter().take(400).collect(), current)
}

fn current_class(ctx: &Invocation) -> Result<(parse::ParsedFile, parse::ClassModel), Error> {
    let editor = ctx
        .editor()
        .ok_or_else(|| Error::Failed("请先打开一个 Java 或 Kotlin 文件".into()))?;
    let lang = parse::Lang::from_editor(&editor.language()).ok_or_else(|| {
        Error::Failed(format!("不支持的语言：{}", editor.language()))
    })?;
    let document = editor.document()?;
    let line = editor
        .selections()
        .ok()
        .and_then(|ranges| ranges.first().map(|range| range.start.line))
        .unwrap_or(0);
    let parsed = parse::parse(&document.text, lang);
    let class = parsed
        .class_at(line)
        .cloned()
        .ok_or_else(|| Error::Failed("光标所在位置没有找到类".into()))?;
    Ok((parsed, class))
}

/// Picking a default root class name from the open file keeps the dialog
/// useful without typing; `Root` when there is no editor.
/// How many extra class files one export may read while completing types.
const MAX_TYPE_LOOKUPS: usize = 24;

/// Resolves field types declared in other files of the project, so an export
/// is not full of `null`s just because `Address` is not nested in the class.
fn expand_types(parsed: &mut parse::ParsedFile, project: &openidea_plugin::Project) {
    let mut lookups = 0usize;
    loop {
        let known = defined_names(parsed);
        let mut added = false;
        for name in referenced_names(parsed) {
            if known.contains(&name) || lookups >= MAX_TYPE_LOOKUPS {
                continue;
            }
            lookups += 1;
            if let Some(class) = load_class(project, &name) {
                parsed.classes.push(class);
                added = true;
            }
        }
        if !added || lookups >= MAX_TYPE_LOOKUPS {
            break;
        }
    }
}

fn defined_names(parsed: &parse::ParsedFile) -> std::collections::HashSet<String> {
    fn walk(classes: &[parse::ClassModel], out: &mut std::collections::HashSet<String>) {
        for class in classes {
            out.insert(class.name.clone());
            walk(&class.nested, out);
        }
    }
    let mut out = std::collections::HashSet::new();
    walk(&parsed.classes, &mut out);
    out
}

fn referenced_names(parsed: &parse::ParsedFile) -> std::collections::HashSet<String> {
    fn walk_type(ty: &parse::TypeRef, out: &mut std::collections::HashSet<String>) {
        match ty {
            parse::TypeRef::Class(name) => {
                out.insert(name.clone());
            }
            parse::TypeRef::List(inner)
            | parse::TypeRef::Set(inner)
            | parse::TypeRef::Array(inner)
            | parse::TypeRef::Optional(inner)
            | parse::TypeRef::Nullable(inner) => walk_type(inner, out),
            parse::TypeRef::Map(key, value) => {
                walk_type(key, out);
                walk_type(value, out);
            }
            _ => {}
        }
    }
    fn walk_class(class: &parse::ClassModel, out: &mut std::collections::HashSet<String>) {
        if let Some(parent) = &class.extends {
            out.insert(parent.clone());
        }
        for field in &class.fields {
            walk_type(&field.ty, out);
        }
        for nested in &class.nested {
            walk_class(nested, out);
        }
    }
    let mut out = std::collections::HashSet::new();
    for class in &parsed.classes {
        walk_class(class, &mut out);
    }
    out
}

fn load_class(project: &openidea_plugin::Project, name: &str) -> Option<parse::ClassModel> {
    for (extension, lang) in [("java", parse::Lang::Java), ("kt", parse::Lang::Kotlin)] {
        let glob = format!("**/{name}.{extension}");
        let Ok(files) = project.find_files(&glob, 2) else { continue };
        for file in files {
            let Ok(text) = project.read_file(&file) else { continue };
            let parsed = parse::parse(&text, lang);
            if let Some(class) = parsed.find(name) {
                return Some(class.clone());
            }
        }
    }
    None
}

fn suggested_name(ctx: &Invocation) -> String {
    let Some(editor) = ctx.editor() else { return "Root".into() };
    let path = editor.path();
    let stem = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .split('.')
        .next()
        .unwrap_or_default();
    let mut name = String::new();
    let mut upper = true;
    for ch in stem.chars() {
        if ch.is_alphanumeric() {
            if upper {
                name.extend(ch.to_uppercase());
                upper = false;
            } else {
                name.push(ch);
            }
        } else {
            upper = true;
        }
    }
    if name.is_empty() { "Root".into() } else { name }
}

/// Inside an existing file only the new declarations are inserted: a package
/// line or imports in the middle of a file would not compile.
fn for_insert(code: &str, document: &str) -> String {
    let mut body = code.to_string();
    if !document.trim().is_empty() {
        body = body
            .lines()
            .filter(|line| {
                let line = line.trim_start();
                !line.starts_with("package ") && !line.starts_with("import ")
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    body = body.trim_matches('\n').to_string();
    if document.trim().is_empty() {
        return format!("{body}\n");
    }
    format!("\n\n{body}\n")
}

register_plugin!(PojoJson, views);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    const SRC: &str = r#"
import com.fasterxml.jackson.annotation.JsonProperty;

public class UserDto {
    @JsonProperty("user_name")
    private String name;
    private int age;
    private Address address;

    public static class Address {
        private String city;
    }
}
"#;

    #[test]
    fn copy_json_uses_the_class_under_the_caret() {
        let host = MockHost::install();
        host.open_editor("/project/src/UserDto.java", "java", SRC, &[(5, 4, 5, 4)]);
        let mut plugin = PojoJson;
        let result = plugin.run_command("copy-json", &host.invocation(), None).unwrap();
        assert!(result.is_none());
        let copied = host.clipboard().expect("clipboard");
        let value: serde_json::Value = serde_json::from_str(&copied).unwrap();
        assert_eq!(value["user_name"], "string");
        assert_eq!(value["age"], 0);
        assert_eq!(value["address"]["city"], "string");
    }

    #[test]
    fn copy_json_resolves_sibling_types_and_the_superclass() {
        let host = MockHost::install();
        host.add_file("src/Parent.java", "public class Parent { private String id; }");
        host.add_file("src/Item.java", "public class Item { private String sku; }");
        host.open_editor(
            "/project/src/Child.java",
            "java",
            "public class Child extends Parent { private Item item; }",
            &[(0, 0, 0, 0)],
        );
        let mut plugin = PojoJson;
        plugin.run_command("copy-json", &host.invocation(), None).unwrap();
        let copied = host.clipboard().expect("clipboard");
        let value: serde_json::Value = serde_json::from_str(&copied).unwrap();
        assert_eq!(value["id"], "string");
        assert_eq!(value["item"]["sku"], "string");
    }

    #[test]
    fn copy_schema_marks_formats_and_required() {
        let host = MockHost::install();
        host.open_editor("/project/src/UserDto.java", "java", SRC, &[(0, 0, 0, 0)]);
        let mut plugin = PojoJson;
        plugin.run_command("copy-schema", &host.invocation(), None).unwrap();
        let copied = host.clipboard().expect("clipboard");
        let value: serde_json::Value = serde_json::from_str(&copied).unwrap();
        assert_eq!(value["$schema"], "https://json-schema.org/draft/2020-12/schema");
        assert_eq!(value["properties"]["user_name"]["type"], "string");
        assert!(value["required"].as_array().unwrap().iter().any(|v| v == "age"));
    }

    #[test]
    fn dialog_generates_a_preview() {
        let host = MockHost::install();
        let mut plugin = PojoJson;
        plugin
            .handle(
                DIALOG_ID,
                ViewEvent::Message(
                    r#"{"op":"generate","input":"{\"first_name\":\"a\",\"age\":3}","name":"Person","kind":"auto"}"#
                        .into(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let messages = host.view_messages();
        let last = messages.last().expect("reply");
        assert_eq!(last.0, DIALOG_ID);
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        assert_eq!(value["type"], "result");
        let code = value["code"].as_str().unwrap();
        assert!(code.contains("public class Person"));
        assert!(code.contains("private String firstName;"));
        assert!(code.contains("@JsonProperty(\"first_name\")"));
    }

    #[test]
    fn dialog_honors_language_comments_and_lombok() {
        let host = MockHost::install();
        let mut plugin = PojoJson;
        plugin
            .handle(
                DIALOG_ID,
                ViewEvent::Message(
                    r#"{"op":"generate","input":"{\"a\":1}","name":"Item","kind":"json","language":"kotlin","comments":false,"lombok":[]}"#
                        .into(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let last = host.view_messages().pop().expect("reply");
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        let code = value["code"].as_str().unwrap();
        assert!(code.contains("data class Item("));
        assert!(!code.contains("@Data"));

        let host = MockHost::install();
        let mut plugin = PojoJson;
        plugin
            .handle(
                DIALOG_ID,
                ViewEvent::Message(
                    r#"{"op":"generate","input":"{\"type\":\"object\",\"properties\":{\"a\":{\"type\":\"string\",\"description\":\"名字\"}}}","name":"Item","kind":"schema","language":"java","comments":false,"lombok":[]}"#
                        .into(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let last = host.view_messages().pop().expect("reply");
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        let code = value["code"].as_str().unwrap();
        assert!(!code.contains("名字"));
        assert!(!code.contains("@Data"));
    }

    #[test]
    fn dialog_accepts_multiple_lombok_annotations() {
        let host = MockHost::install();
        let mut plugin = PojoJson;
        plugin
            .handle(
                DIALOG_ID,
                ViewEvent::Message(
                    r#"{"op":"generate","input":"{\"a\":1}","name":"Item","kind":"json","language":"java","comments":true,"lombok":["getter","builder"]}"#
                        .into(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let last = host.view_messages().pop().expect("reply");
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        let code = value["code"].as_str().unwrap();
        assert!(code.contains("@Getter"));
        assert!(code.contains("@Builder"));
        assert!(!code.contains("@Data"));
        assert!(code.contains("import lombok.Getter;"));
        assert!(code.contains("import lombok.Builder;"));
    }

    #[test]
    fn insert_can_create_a_new_file_next_to_the_current_one() {
        let host = MockHost::install().with_capabilities(&[
            "project.read",
            "editor.read",
            "editor.write",
            "project.write",
            "clipboard",
        ]);
        host.open_editor("/project/src/User.java", "java", "", &[(0, 0, 0, 0)]);
        let mut plugin = PojoJson;
        plugin
            .handle(
                DIALOG_ID,
                ViewEvent::Message(
                    r#"{"op":"insert","code":"public class Item {}\n","target":"file","name":"Item","language":"java"}"#
                        .into(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let last = host.view_messages().pop().expect("reply");
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        assert_eq!(value["action"], "created");
        assert_eq!(host.opened_locations()[0].0, "/project/src/Item.java");
    }

    #[test]
    fn dialog_java_record_has_no_leading_comma() {
        let host = MockHost::install();
        host.set_setting("useRecord", "true");
        let mut plugin = PojoJson;
        plugin
            .handle(
                DIALOG_ID,
                ViewEvent::Message(
                    r#"{"op":"generate","input":"{\"id\":1,\"name\":\"Alice\"}","name":"Broken","kind":"json","language":"java","lombok":[]}"#
                        .into(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let last = host.view_messages().pop().expect("reply");
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        let code = value["code"].as_str().unwrap();
        assert!(code.contains("public record Broken(\n    int id,\n    String name\n) {"));
        assert!(!code.contains("(,"));
    }

    #[test]
    fn dialog_kotlin_empty_objects_have_balanced_braces() {
        let host = MockHost::install();
        let mut plugin = PojoJson;
        plugin
            .handle(
                DIALOG_ID,
                ViewEvent::Message(
                    r#"{"op":"generate","input":"{\"metadata\":{}}","name":"Envelope","kind":"json","language":"kotlin"}"#
                        .into(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let last = host.view_messages().pop().expect("reply");
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        let code = value["code"].as_str().unwrap();
        assert!(code.contains("class Metadata"));
        assert_eq!(code.matches('{').count(), code.matches('}').count());
    }

    #[test]
    fn dialog_remembers_the_users_choices() {
        let host = MockHost::install();
        let mut plugin = PojoJson;
        plugin
            .handle(
                DIALOG_ID,
                ViewEvent::Message(
                    r#"{"op":"prefs","prefs":{"uiLang":"en","className":"User","kind":"schema","language":"kotlin","comments":false,"commentStyle":"line","lombok":["builder"],"output":"file","directory":"src/gen","ctorNoArgs":false,"ctorAllArgs":true,"serializable":true}}"#
                        .into(),
                ),
                &host.invocation(),
            )
            .unwrap();
        plugin
            .handle(DIALOG_ID, ViewEvent::Message(r#"{"op":"hello"}"#.into()), &host.invocation())
            .unwrap();
        let last = host.view_messages().pop().expect("reply");
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        assert_eq!(value["prefs"]["uiLang"], "en");
        assert_eq!(value["prefs"]["className"], "User");
        assert_eq!(value["prefs"]["kind"], "schema");
        assert_eq!(value["prefs"]["language"], "kotlin");
        assert_eq!(value["prefs"]["comments"], false);
        assert_eq!(value["prefs"]["lombok"][0], "builder");
        assert_eq!(value["prefs"]["output"], "file");
        assert_eq!(value["prefs"]["commentStyle"], "line");
        assert_eq!(value["prefs"]["directory"], "src/gen");
        assert_eq!(value["prefs"]["ctorNoArgs"], false);
        assert_eq!(value["prefs"]["serializable"], true);
    }

    #[test]
    fn insert_can_use_a_configured_directory() {
        let host = MockHost::install().with_capabilities(&[
            "project.read",
            "editor.read",
            "editor.write",
            "project.write",
            "clipboard",
        ]);
        host.add_dir("src/gen");
        host.open_editor("/project/src/User.java", "java", "", &[(0, 0, 0, 0)]);
        let mut plugin = PojoJson;
        plugin
            .handle(
                DIALOG_ID,
                ViewEvent::Message(
                    r#"{"op":"insert","code":"public class Item {}\n","target":"file","name":"Item","language":"java","directory":"src/gen"}"#
                        .into(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let last = host.view_messages().pop().expect("reply");
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        assert_eq!(value["action"], "created");
        assert_eq!(
            host.opened_locations()[0].0,
            "/project/src/gen/Item.java"
        );
    }

    #[test]
    fn dialog_hello_sends_settings_and_a_suggested_name() {
        let host = MockHost::install();
        host.open_editor("/project/src/OrderDto.java", "java", SRC, &[(0, 0, 0, 0)]);
        let mut plugin = PojoJson;
        plugin
            .handle(DIALOG_ID, ViewEvent::Message(r#"{"op":"hello"}"#.into()), &host.invocation())
            .unwrap();
        let last = host.view_messages().pop().unwrap();
        let value: serde_json::Value = serde_json::from_str(&last.1).unwrap();
        assert_eq!(value["type"], "settings");
        assert_eq!(value["suggestedName"], "OrderDto");
        assert_eq!(value["language"], "java");
        assert_eq!(value["uiLanguage"], "zh");
        assert_eq!(value["currentDirectory"], "src");
        assert_eq!(value["comments"], true);
        assert_eq!(value["commentStyle"], "javadoc");
        assert_eq!(value["ctorNoArgs"], true);
        assert_eq!(value["serializable"], false);
        assert_eq!(value["lombokData"], true);
        assert_eq!(value["lombokBuilder"], false);
    }

    #[test]
    fn insert_strips_package_and_imports_in_a_non_empty_file() {
        let text = "package com.x;\n\nimport java.util.List;\n\npublic class Item {}\n";
        let body = for_insert(text, "class Existing {}\n");
        assert!(!body.contains("package com.x"));
        assert!(!body.contains("import java.util.List"));
        assert!(body.contains("public class Item"));
        assert!(body.starts_with("\n\n"));
    }

    #[test]
    fn insert_keeps_the_declarations_in_an_empty_file() {
        let text = "package com.x;\n\npublic class Item {}\n";
        let body = for_insert(text, "");
        assert!(body.contains("package com.x"));
        assert!(body.ends_with('\n'));
    }
}
