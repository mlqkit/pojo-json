//! Turns a parsed class into a JSON sample or JSON Schema, and turns JSON or
//! JSON Schema into Java POJO source.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value, json};

use crate::parse::{ClassKind, ClassModel, Field, ParsedFile, TypeRef};

// ------------------------------------------------------------------ export

/// A sample JSON document for `class`, using placeholder values for scalars.
pub fn sample_json(parsed: &ParsedFile, class: &ClassModel) -> Value {
    object_for(parsed, class, &mut Vec::new(), 0)
}

fn object_for(parsed: &ParsedFile, class: &ClassModel, stack: &mut Vec<String>, depth: usize) -> Value {
    if depth > 6 || stack.iter().any(|name| name == &class.name) {
        return json!({});
    }
    stack.push(class.name.clone());
    let mut map = Map::new();
    for field in &all_fields(parsed, class) {
        if field.ignored || field.is_static || field.is_transient {
            continue;
        }
        map.insert(field.json_name.clone(), sample_value(parsed, &field.ty, stack, depth + 1));
    }
    stack.pop();
    Value::Object(map)
}

/// The fields a serializer sees: inherited fields first, then the class's own,
/// with a subclass field replacing a parent field of the same name.
fn all_fields(parsed: &ParsedFile, class: &ClassModel) -> Vec<Field> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    collect_fields(parsed, class, &mut seen, &mut out);
    out
}

fn collect_fields(
    parsed: &ParsedFile,
    class: &ClassModel,
    seen: &mut HashSet<String>,
    out: &mut Vec<Field>,
) {
    if !seen.insert(class.name.clone()) {
        return;
    }
    if let Some(parent) = &class.extends
        && let Some(parent) = parsed.find(parent)
    {
        collect_fields(parsed, parent, seen, out);
    }
    for field in &class.fields {
        if let Some(existing) = out.iter_mut().find(|existing| existing.name == field.name) {
            *existing = field.clone();
        } else {
            out.push(field.clone());
        }
    }
}

fn sample_value(parsed: &ParsedFile, ty: &TypeRef, stack: &mut Vec<String>, depth: usize) -> Value {
    match ty {
        TypeRef::Bool => json!(false),
        TypeRef::Char => json!("c"),
        TypeRef::Byte | TypeRef::Short | TypeRef::Int | TypeRef::Long => json!(0),
        TypeRef::Float | TypeRef::Double => json!(0.0),
        TypeRef::Decimal => json!(0),
        TypeRef::String => json!("string"),
        TypeRef::Uuid => json!("00000000-0000-0000-0000-000000000000"),
        TypeRef::Date | TypeRef::Instant | TypeRef::LocalDateTime => json!("2026-01-01T00:00:00Z"),
        TypeRef::LocalDate => json!("2026-01-01"),
        TypeRef::LocalTime => json!("00:00:00"),
        TypeRef::Duration => json!("PT0S"),
        TypeRef::List(_) | TypeRef::Set(_) | TypeRef::Array(_) => json!([]),
        TypeRef::Map(_, _) => json!({}),
        TypeRef::Optional(_) => Value::Null,
        TypeRef::Nullable(inner) => sample_value(parsed, inner, stack, depth),
        TypeRef::Unknown(_) => Value::Null,
        TypeRef::Class(name) => match parsed.find(name) {
            Some(found) if found.kind == ClassKind::Enum => found
                .enum_constants
                .first()
                .map(|value| json!(value))
                .unwrap_or_else(|| json!("VALUE")),
            Some(found) => object_for(parsed, found, stack, depth),
            None => Value::Null,
        },
    }
}

/// JSON Schema (draft 2020-12) for `class`.
pub fn schema_json(parsed: &ParsedFile, class: &ClassModel) -> Value {
    let mut root = schema_for_class(parsed, class, &mut Vec::new(), 0);
    if let Value::Object(map) = &mut root {
        map.insert(
            "$schema".into(),
            json!("https://json-schema.org/draft/2020-12/schema"),
        );
        map.insert("title".into(), json!(class.name));
    }
    root
}

fn schema_for_class(parsed: &ParsedFile, class: &ClassModel, stack: &mut Vec<String>, depth: usize) -> Value {
    if depth > 6 || stack.iter().any(|name| name == &class.name) {
        return json!({ "type": "object" });
    }
    stack.push(class.name.clone());
    let mut properties = Map::new();
    let mut required = Vec::new();
    for field in &all_fields(parsed, class) {
        if field.ignored || field.is_static || field.is_transient {
            continue;
        }
        properties.insert(
            field.json_name.clone(),
            describe(
                schema_for_type(parsed, &field.ty, stack, depth + 1),
                field.description.as_deref(),
            ),
        );
        if !matches!(field.ty, TypeRef::Optional(_) | TypeRef::Nullable(_)) {
            required.push(json!(field.json_name));
        }
    }
    stack.pop();

    let mut map = Map::new();
    map.insert("type".into(), json!("object"));
    if let Some(description) = &class.description {
        map.insert("description".into(), json!(description));
    }
    map.insert("properties".into(), Value::Object(properties));
    if !required.is_empty() {
        map.insert("required".into(), Value::Array(required));
    }
    Value::Object(map)
}

fn schema_for_type(parsed: &ParsedFile, ty: &TypeRef, stack: &mut Vec<String>, depth: usize) -> Value {
    match ty {
        TypeRef::Bool => json!({ "type": "boolean" }),
        TypeRef::Char => json!({ "type": "string", "minLength": 1, "maxLength": 1 }),
        TypeRef::Byte => json!({ "type": "integer", "minimum": -128, "maximum": 127 }),
        TypeRef::Short => json!({ "type": "integer", "minimum": -32768, "maximum": 32767 }),
        TypeRef::Int => json!({ "type": "integer" }),
        TypeRef::Long => json!({ "type": "integer", "format": "int64" }),
        TypeRef::Float | TypeRef::Double | TypeRef::Decimal => json!({ "type": "number" }),
        TypeRef::String => json!({ "type": "string" }),
        TypeRef::Uuid => json!({ "type": "string", "format": "uuid" }),
        TypeRef::Date | TypeRef::Instant => json!({ "type": "string", "format": "date-time" }),
        TypeRef::LocalDate => json!({ "type": "string", "format": "date" }),
        TypeRef::LocalTime => json!({ "type": "string", "format": "time" }),
        TypeRef::LocalDateTime => json!({ "type": "string", "format": "date-time" }),
        TypeRef::Duration => json!({ "type": "string" }),
        TypeRef::List(inner) | TypeRef::Set(inner) | TypeRef::Array(inner) => json!({
            "type": "array",
            "items": schema_for_type(parsed, inner, stack, depth + 1),
        }),
        TypeRef::Map(_, value) => match value.as_ref() {
            TypeRef::Unknown(_) => json!({ "type": "object", "additionalProperties": true }),
            _ => json!({
                "type": "object",
                "additionalProperties": schema_for_type(parsed, value, stack, depth + 1),
            }),
        },
        TypeRef::Optional(inner) | TypeRef::Nullable(inner) => {
            nullable(schema_for_type(parsed, inner, stack, depth + 1))
        }
        TypeRef::Unknown(_) => json!({}),
        TypeRef::Class(name) => match parsed.find(name) {
            Some(found) if found.kind == ClassKind::Enum => json!({
                "type": "string",
                "enum": found.enum_constants,
            }),
            Some(found) => schema_for_class(parsed, found, stack, depth),
            None => json!({ "type": "object" }),
        },
    }
}

/// Adds `description` to a property schema when the source had a Javadoc.
/// One-line Javadoc/KDoc at `indent`.
fn push_doc(
    out: &mut String,
    indent: &str,
    description: Option<&str>,
    style: CommentStyle,
) {
    let Some(text) = description else { return };
    let text = text.replace("*/", "* /");
    match style {
        CommentStyle::Javadoc => {
            out.push_str(&format!("{indent}/**\n"));
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() {
                    out.push_str(&format!("{indent} *\n"));
                } else {
                    out.push_str(&format!("{indent} * {line}\n"));
                }
            }
            out.push_str(&format!("{indent} */\n"));
        }
        CommentStyle::Line => {
            for line in text.lines() {
                out.push_str(&format!("{indent}// {}\n", line.trim()));
            }
        }
    }
}

fn describe(mut schema: Value, description: Option<&str>) -> Value {
    if let Some(description) = description
        && let Value::Object(map) = &mut schema
    {
        map.insert("description".into(), json!(description));
    }
    schema
}

/// `T` → `["T", "null"]` when the schema has a plain `type`; else leave it.
fn nullable(schema: Value) -> Value {
    match schema {
        Value::Object(mut map) => {
            if let Some(Value::String(kind)) = map.get("type").cloned() {
                map.insert("type".into(), json!([kind, "null"]));
            }
            Value::Object(map)
        }
        other => other,
    }
}

// ------------------------------------------------------------------ options

/// The Lombok annotations to put on generated Java classes; any combination.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LombokOptions {
    pub data: bool,
    pub getter: bool,
    pub setter: bool,
    pub value: bool,
    pub no_args: bool,
    pub all_args: bool,
    pub builder: bool,
}

impl LombokOptions {
    pub fn any(self) -> bool {
        self.data
            || self.getter
            || self.setter
            || self.value
            || self.no_args
            || self.all_args
            || self.builder
    }

    /// From the dialog's checked names (`data`, `getter`, `builder`, …).
    pub fn from_annotations(values: &[String]) -> Self {
        let mut out = Self::default();
        for value in values {
            match value.as_str() {
                "data" => out.data = true,
                "getter" => out.getter = true,
                "setter" => out.setter = true,
                "value" => out.value = true,
                "noargs" | "no-args" => out.no_args = true,
                "allargs" | "all-args" => out.all_args = true,
                "builder" => out.builder = true,
                _ => {}
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Java,
    Kotlin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentStyle {
    Javadoc,
    Line,
}

impl CommentStyle {
    pub fn from_setting(value: Option<&str>) -> Self {
        if value == Some("line") { CommentStyle::Line } else { CommentStyle::Javadoc }
    }
}

impl Language {
    pub fn from_setting(value: Option<&str>) -> Self {
        match value.unwrap_or("java").to_ascii_lowercase().as_str() {
            "kotlin" | "kt" => Language::Kotlin,
            _ => Language::Java,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Language::Java => "Java",
            Language::Kotlin => "Kotlin",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    pub language: Language,
    pub comments: bool,
    pub comment_style: CommentStyle,
    pub lombok: LombokOptions,
    pub use_record: bool,
    pub ctor_no_args: bool,
    pub ctor_all_args: bool,
    pub serializable: bool,
    pub package: String,
    pub indent: usize,
    pub big_decimal: bool,
    pub json_property: bool,
    pub nested: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            language: Language::Java,
            comments: true,
            comment_style: CommentStyle::Javadoc,
            lombok: LombokOptions { data: true, ..LombokOptions::default() },
            use_record: false,
            ctor_no_args: true,
            ctor_all_args: true,
            serializable: false,
            package: String::new(),
            indent: 4,
            big_decimal: true,
            json_property: true,
            nested: true,
        }
    }
}

// ------------------------------------------------------------------ POJO

#[derive(Clone, Debug, PartialEq, Eq)]
enum JavaType {
    Bool,
    Int,
    Long,
    Double,
    Decimal,
    String,
    LocalDate,
    LocalTime,
    LocalDateTime,
    Uuid,
    Object,
    List(Box<JavaType>),
    Map(Box<JavaType>),
    Named(String),
}

#[derive(Clone, Debug)]
struct FieldDef {
    name: String,
    json_name: String,
    ty: JavaType,
    required: bool,
    description: Option<String>,
}

#[derive(Clone, Debug)]
struct ClassDef {
    name: String,
    fields: Vec<FieldDef>,
    description: Option<String>,
}

#[derive(Clone, Debug)]
enum Node {
    /// A node with the schema's `description`; the inner node is the shape.
    Described(Box<Node>, String),
    Object(Vec<(String, Node, bool)>),
    Array(Box<Node>),
    Map(Box<Node>),
    Bool,
    Int,
    Long,
    Double,
    Decimal,
    Str,
    Date,
    Time,
    DateTime,
    Uuid,
    Null,
    Any,
    Ref(String),
}

/// The class name the generator will use for `raw`; also the new file's stem.
pub fn class_name(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() { "Root".into() } else { pascal_case(raw) }
}

pub fn detect_schema(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.contains_key("$schema")
                || map.contains_key("$defs")
                || map.contains_key("definitions")
                || map.contains_key("allOf")
                || (map.contains_key("type") && map.contains_key("properties"))
        }
        _ => false,
    }
}

pub fn from_json(text: &str, root_name: &str, opts: &Options) -> Result<String, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| format!("JSON 解析失败：{error}"))?;
    let mut generator = Generator::new(opts);
    let (node, array_root) = match value {
        Value::Object(_) => (node_from_json(&value), false),
        Value::Array(items) if !items.is_empty() => {
            let merged = merge_all(items.iter().map(node_from_json).collect());
            (merged, true)
        }
        Value::Array(_) => (Node::Object(Vec::new()), true),
        _ => return Err("JSON 根节点必须是对象或对象数组".into()),
    };
    if !matches!(described(&node).0, Node::Object(_)) {
        return Err("JSON 根节点必须是对象或对象数组".into());
    };
    let root = generator.class_from_node(root_name, &node)?;
    let JavaType::Named(_) = root else {
        return Err("无法从 JSON 推断根类型".into());
    };
    Ok(generator.render(array_root))
}

pub fn from_schema(text: &str, root_name: &str, opts: &Options) -> Result<String, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| format!("JSON Schema 解析失败：{error}"))?;
    let mut generator = Generator::new(opts);
    generator.defs = collect_defs(&value);
    let node = generator.node_from_schema(&value);
    let (node, array_root) = match described(&node).0 {
        Node::Array(inner) => ((**inner).clone(), true),
        _ => (node, false),
    };
    if !matches!(described(&node).0, Node::Object(_)) {
        return Err("Schema 的根类型必须是 object（或由 object 组成的 array）".into());
    }
    generator.class_from_node(root_name, &node)?;
    Ok(generator.render(array_root))
}

fn collect_defs(schema: &Value) -> HashMap<String, Value> {
    let mut defs = HashMap::new();
    if let Value::Object(map) = schema {
        for key in ["$defs", "definitions"] {
            if let Some(Value::Object(entries)) = map.get(key) {
                for (name, value) in entries {
                    defs.insert(name.clone(), value.clone());
                }
            }
        }
    }
    defs
}

fn node_from_json(value: &Value) -> Node {
    match value {
        Value::Null => Node::Null,
        Value::Bool(_) => Node::Bool,
        Value::String(_) => Node::Str,
        Value::Number(number) => {
            if number.is_i64() {
                let value = number.as_i64().unwrap_or(0);
                if i32::try_from(value).is_ok() { Node::Int } else { Node::Long }
            } else if number.is_u64() {
                Node::Long
            } else {
                Node::Double
            }
        }
        Value::Array(items) => {
            if items.is_empty() {
                Node::Array(Box::new(Node::Any))
            } else {
                Node::Array(Box::new(merge_all(items.iter().map(node_from_json).collect())))
            }
        }
        Value::Object(map) => Node::Object(
            map.iter()
                // A key that was null is not known to always be present.
                .map(|(key, value)| (key.clone(), node_from_json(value), !value.is_null()))
                .collect(),
        ),
    }
}

fn merge_all(nodes: Vec<Node>) -> Node {
    let mut iter = nodes.into_iter();
    let Some(mut merged) = iter.next() else { return Node::Any };
    for node in iter {
        merged = merge_nodes(merged, node);
    }
    merged
}

fn merge_nodes(a: Node, b: Node) -> Node {
    use Node::*;
    match (a, b) {
        (Null, other) | (other, Null) => other,
        (Any, other) | (other, Any) => other,
        (Object(left), Object(right)) => {
            let mut fields: Vec<(String, Node, bool)> = Vec::new();
            for (key, ty, required) in &left {
                if let Some((_, other, other_required)) =
                    right.iter().find(|(name, _, _)| name == key)
                {
                    fields.push((key.clone(), merge_nodes(ty.clone(), other.clone()), *required && *other_required));
                } else {
                    fields.push((key.clone(), ty.clone(), false));
                }
            }
            for (key, ty, _) in &right {
                if !left.iter().any(|(name, _, _)| name == key) {
                    fields.push((key.clone(), ty.clone(), false));
                }
            }
            Object(fields)
        }
        (Array(left), Array(right)) => Array(Box::new(merge_nodes(*left, *right))),
        (Map(left), Map(right)) => Map(Box::new(merge_nodes(*left, *right))),
        (Bool, Bool) => Bool,
        (Int, Int) => Int,
        (Int, Long) | (Long, Int) | (Long, Long) => Long,
        (Double, Double) => Double,
        (Decimal, Decimal) => Decimal,
        (Int | Long | Decimal, Double) | (Double, Int | Long | Decimal) => Double,
        (Int | Long, Decimal) | (Decimal, Int | Long) => Decimal,
        (Str, Str) => Str,
        (Date, Date) => Date,
        (Time, Time) => Time,
        (DateTime, DateTime) => DateTime,
        (Uuid, Uuid) => Uuid,
        _ => Any,
    }
}

impl Node {
    fn is_object(&self) -> bool {
        matches!(described(self).0, Node::Object(_))
    }
}

/// Unwraps `description` wrappers: the shape and the nearest description.
fn described(node: &Node) -> (&Node, Option<&str>) {
    match node {
        Node::Described(inner, description) => (inner, Some(description)),
        other => (other, None),
    }
}

/// The shape of a node without its description, for type mapping.
fn bare(node: &Node) -> &Node {
    match node {
        Node::Described(inner, _) => bare(inner),
        other => other,
    }
}

struct Generator {
    opts: Options,
    classes: Vec<ClassDef>,
    names: HashMap<String, usize>,
    defs: HashMap<String, Value>,
    refs: HashMap<String, JavaType>,
}

impl Generator {
    fn new(opts: &Options) -> Self {
        Self {
            opts: opts.clone(),
            classes: Vec::new(),
            names: HashMap::new(),
            defs: HashMap::new(),
            refs: HashMap::new(),
        }
    }

    fn class_from_node(&mut self, name_hint: &str, node: &Node) -> Result<JavaType, String> {
        let (node, description) = match node {
            Node::Described(inner, text) => (&**inner, Some(text.clone())),
            other => (other, None),
        };
        let Node::Object(fields) = node else {
            return Ok(self.type_from_node(name_hint, node));
        };
        let name = self.unique_name(&pascal_case(name_hint), None);
        self.classes.push(ClassDef {
            name: name.clone(),
            fields: Vec::new(),
            description,
        });
        let index = self.classes.len() - 1;
        self.names.insert(name.clone(), index);

        let mut out = Vec::new();
        for (json_name, child, required) in fields {
            let field_name = camel_case(json_name);
            let hint = pascal_case(&field_name);
            let (child, description) = match child {
                Node::Described(inner, text) => (&**inner, Some(text.clone())),
                other => (other, None),
            };
            let ty = self.type_from_node(&hint, child);
            out.push(FieldDef {
                name: field_name,
                json_name: json_name.clone(),
                ty,
                required: *required,
                description,
            });
        }
        self.classes[index].fields = out;
        Ok(JavaType::Named(name))
    }

    fn type_from_node(&mut self, name_hint: &str, node: &Node) -> JavaType {
        match node {
            Node::Described(inner, _) => self.type_from_node(name_hint, inner),
            Node::Object(_) => match self.class_from_node(name_hint, node) {
                Ok(ty) => ty,
                Err(_) => JavaType::Object,
            },
            Node::Array(inner) => {
                let element = self.type_from_node(&singular(name_hint), inner);
                JavaType::List(Box::new(element))
            }
            Node::Map(inner) => JavaType::Map(Box::new(self.type_from_node(name_hint, inner))),
            Node::Bool => JavaType::Bool,
            Node::Int => JavaType::Int,
            Node::Long => JavaType::Long,
            Node::Double => {
                if self.opts.big_decimal { JavaType::Decimal } else { JavaType::Double }
            }
            Node::Decimal => JavaType::Decimal,
            Node::Str => JavaType::String,
            Node::Date => JavaType::LocalDate,
            Node::Time => JavaType::LocalTime,
            Node::DateTime => JavaType::LocalDateTime,
            Node::Uuid => JavaType::Uuid,
            Node::Null | Node::Any => JavaType::Object,
            Node::Ref(name) => self.type_from_ref(name),
        }
    }

    fn type_from_ref(&mut self, reference: &str) -> JavaType {
        let name = reference.rsplit('/').next().unwrap_or(reference).to_string();
        if let Some(existing) = self.refs.get(&name) {
            return existing.clone();
        }
        let Some(schema) = self.defs.get(&name).cloned() else {
            return JavaType::Object;
        };
        let node = self.node_from_schema(&schema);
        if node.is_object() {
            let class_name = self.unique_name(&pascal_case(&name), None);
            self.refs
                .insert(name.clone(), JavaType::Named(class_name.clone()));
            // Register the class before its fields so recursive refs resolve.
            self.classes.push(ClassDef {
                name: class_name.clone(),
                fields: Vec::new(),
                description: described(&node).1.map(str::to_string),
            });
            let index = self.classes.len() - 1;
            self.names.insert(class_name.clone(), index);
            if let Node::Object(fields) = bare(&node) {
                let mut out = Vec::new();
                for (json_name, child, required) in fields {
                    let field_name = camel_case(json_name);
                    let hint = pascal_case(&field_name);
                    let (child, description) = described(child);
                    let ty = self.type_from_node(&hint, child);
                    out.push(FieldDef {
                        name: field_name,
                        json_name: json_name.clone(),
                        ty,
                        required: *required,
                        description: description.map(str::to_string),
                    });
                }
                self.classes[index].fields = out;
            }
            JavaType::Named(class_name)
        } else {
            let ty = self.type_from_node(&name, &node);
            self.refs.insert(name, ty.clone());
            ty
        }
    }

    /// A schema node with its `description`, when one is present.
    fn node_from_schema(&mut self, schema: &Value) -> Node {
        let node = self.node_from_schema_raw(schema);
        match schema.get("description").and_then(Value::as_str) {
            Some(text) if !text.trim().is_empty() => {
                Node::Described(Box::new(node), text.trim().to_string())
            }
            _ => node,
        }
    }

    fn node_from_schema_raw(&mut self, schema: &Value) -> Node {
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            return Node::Ref(reference.to_string());
        }
        if let Some(all) = schema.get("allOf").and_then(Value::as_array) {
            let object = merge_schema_objects(all);
            if let Some(object) = object {
                return object;
            }
        }
        for key in ["oneOf", "anyOf"] {
            if let Some(branches) = schema.get(key).and_then(Value::as_array)
                && let Some(first) = branches.iter().find(|branch| {
                    branch.get("type").and_then(Value::as_str) != Some("null")
                })
            {
                return self.node_from_schema(first);
            }
        }
        if schema.is_boolean() {
            return Node::Any;
        }

        let kind = schema_type(schema);
        match kind.as_deref() {
            Some("object") => {
                if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
                    let required: HashSet<&str> = schema
                        .get("required")
                        .and_then(Value::as_array)
                        .map(|items| items.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    let fields = properties
                        .iter()
                        .map(|(key, value)| {
                            let node = self.node_from_schema(value);
                            (key.clone(), node, required.contains(key.as_str()))
                        })
                        .collect();
                    Node::Object(fields)
                } else {
                    match schema.get("additionalProperties") {
                        Some(Value::Object(_)) => Node::Map(Box::new(
                            self.node_from_schema(&schema["additionalProperties"]),
                        )),
                        _ => Node::Any,
                    }
                }
            }
            Some("array") => Node::Array(Box::new(match schema.get("items") {
                Some(items) => self.node_from_schema(items),
                None => Node::Any,
            })),
            Some("integer") => {
                if schema.get("format").and_then(Value::as_str) == Some("int64") {
                    Node::Long
                } else {
                    Node::Int
                }
            }
            Some("number") => Node::Double,
            Some("boolean") => Node::Bool,
            Some("string") => match schema.get("format").and_then(Value::as_str) {
                Some("date") => Node::Date,
                Some("time") => Node::Time,
                Some("date-time") => Node::DateTime,
                Some("uuid") => Node::Uuid,
                _ => Node::Str,
            },
            Some("null") => Node::Null,
            _ => {
                if schema.get("properties").is_some() {
                    self.node_from_schema(&with_type(schema, "object"))
                } else if schema.get("items").is_some() {
                    self.node_from_schema(&with_type(schema, "array"))
                } else {
                    Node::Any
                }
            }
        }
    }

    fn unique_name(&self, base: &str, suffix: Option<&str>) -> String {
        let base = if base.is_empty() { "Value" } else { base };
        if !self.names.contains_key(base) {
            return base.to_string();
        }
        if let Some(suffix) = suffix {
            let candidate = format!("{base}{suffix}");
            if !self.names.contains_key(&candidate) {
                return candidate;
            }
        }
        for i in 2.. {
            let candidate = format!("{base}{i}");
            if !self.names.contains_key(&candidate) {
                return candidate;
            }
        }
        unreachable!()
    }

    fn render(&self, array_root: bool) -> String {
        if self.opts.language == Language::Kotlin {
            return self.render_kotlin(array_root);
        }
        let mut imports = BTreeSet::new();
        for class in &self.classes {
            for field in &class.fields {
                collect_imports(&field.ty, &mut imports);
            }
        }
        if !self.opts.use_record {
            let lombok = self.opts.lombok;
            for (enabled, import) in [
                (lombok.data, "lombok.Data"),
                (lombok.getter, "lombok.Getter"),
                (lombok.setter, "lombok.Setter"),
                (lombok.value, "lombok.Value"),
                (lombok.no_args, "lombok.NoArgsConstructor"),
                (lombok.all_args, "lombok.AllArgsConstructor"),
                (lombok.builder, "lombok.Builder"),
            ] {
                if enabled {
                    imports.insert(import.into());
                }
            }
        }
        if self.opts.json_property
            && self
                .classes
                .iter()
                .flat_map(|class| &class.fields)
                .any(|field| field.json_name != field.name)
        {
            imports.insert("com.fasterxml.jackson.annotation.JsonProperty".into());
        }
        if self.opts.serializable {
            imports.insert("java.io.Serializable".into());
        }

        let unit = " ".repeat(self.opts.indent);
        let mut out = String::new();
        if array_root {
            out.push_str("// JSON root is an array; this class describes one element.\n");
        }
        if !self.opts.package.is_empty() {
            out.push_str(&format!("package {};\n\n", self.opts.package));
        }
        if !imports.is_empty() {
            for import in &imports {
                out.push_str(&format!("import {import};\n"));
            }
            out.push('\n');
        }

        let Some(root) = self.classes.first() else {
            return out;
        };
        let nested: Vec<&ClassDef> = if self.opts.nested {
            self.classes.iter().skip(1).collect()
        } else {
            Vec::new()
        };
        self.render_class(&mut out, root, "", &unit, &nested);
        if !self.opts.nested {
            for class in self.classes.iter().skip(1) {
                out.push('\n');
                self.render_class(&mut out, class, "", &unit, &[]);
            }
        }
        out
    }

    fn render_class(
        &self,
        out: &mut String,
        class: &ClassDef,
        base: &str,
        unit: &str,
        nested: &[&ClassDef],
    ) {
        let indent = &format!("{base}{unit}");
        if self.opts.comments {
            push_doc(out, base, class.description.as_deref(), self.opts.comment_style);
        }
        let mut annotations = Vec::new();
        if !self.opts.use_record {
            let lombok = self.opts.lombok;
            for (enabled, annotation) in [
                (lombok.data, "@Data"),
                (lombok.getter, "@Getter"),
                (lombok.setter, "@Setter"),
                (lombok.value, "@Value"),
                (lombok.no_args, "@NoArgsConstructor"),
                (lombok.all_args, "@AllArgsConstructor"),
                (lombok.builder, "@Builder"),
            ] {
                if enabled {
                    annotations.push(annotation);
                }
            }
        }
        for annotation in annotations {
            out.push_str(base);
            out.push_str(annotation);
            out.push('\n');
        }

        if self.opts.use_record {
            let parts: Vec<String> = class
                .fields
                .iter()
                .map(|field| {
                    let mut part = String::new();
                    if self.opts.comments
                        && let Some(description) = &field.description
                    {
                        match self.opts.comment_style {
                            CommentStyle::Javadoc => part.push_str(&format!(
                                "/** {} */ ",
                                description.replace("*/", "* /")
                            )),
                            CommentStyle::Line => part.push_str(&format!(
                                "// {}\n{indent}",
                                description.replace("*/", "* /")
                            )),
                        }
                    }
                    if self.opts.json_property && field.json_name != field.name {
                        part.push_str(&format!("@JsonProperty(\"{}\") ", escape(&field.json_name)));
                    }
                    part.push_str(&format!("{} {}", self.java_type(&field.ty, true), field.name));
                    part
                })
                .collect();
            let implements = if self.opts.serializable {
                " implements Serializable"
            } else {
                ""
            };
            out.push_str(&format!("{base}public record {}{implements}(", class.name));
            if parts.is_empty() {
                out.push_str(") {\n");
            } else if parts.len() == 1 {
                out.push_str(&format!("{}){implements} {{\n", parts[0]));
            } else if parts.len() > 1 {
                out.push('\n');
                for (i, part) in parts.iter().enumerate() {
                    out.push_str(indent);
                    out.push_str(part);
                    out.push_str(if i + 1 == parts.len() { "\n" } else { ",\n" });
                }
                out.push_str(&format!("){implements} {{\n"));
            }
            if self.opts.serializable {
                out.push_str(&format!(
                    "{indent}private static final long serialVersionUID = 1L;\n\n"
                ));
            }
            for nested_class in nested {
                self.render_nested(out, nested_class, indent, unit);
            }
            out.push_str(&format!("{base}}}\n"));
            return;
        }

        let implements = if self.opts.serializable {
            " implements Serializable"
        } else {
            ""
        };
        out.push_str(&format!("{base}public class {}{implements} {{\n", class.name));
        let field_indent = indent.clone();
        if let Some(text) = self.java_constructors(class, &field_indent, unit) {
            out.push_str(&text);
        }
        for field in &class.fields {
            if self.opts.comments {
                push_doc(out, &field_indent, field.description.as_deref(), self.opts.comment_style);
            }
            if self.opts.json_property && field.json_name != field.name {
                out.push_str(&format!(
                    "{field_indent}@JsonProperty(\"{}\")\n",
                    escape(&field.json_name)
                ));
            }
            let finals = if self.opts.lombok.value { "final " } else { "" };
            out.push_str(&format!(
                "{field_indent}private {finals}{} {};\n",
                self.java_type(&field.ty, field.required),
                field.name
            ));
        }
        if !self.opts.lombok.any() {
            if !class.fields.is_empty() {
                out.push('\n');
            }
            for field in &class.fields {
                let ty = self.java_type(&field.ty, field.required);
                let cap = capitalize(&field.name);
                out.push_str(&format!(
                    "{field_indent}public {ty} get{cap}() {{\n{field_indent}{unit}return {};\n{field_indent}}}\n\n",
                    field.name
                ));
                out.push_str(&format!(
                    "{field_indent}public void set{cap}({ty} {}) {{\n{field_indent}{unit}this.{} = {};\n{field_indent}}}\n\n",
                    field.name, field.name, field.name
                ));
            }
        }
        if !nested.is_empty() && !class.fields.is_empty() {
            out.push('\n');
        }
        for nested_class in nested {
            self.render_nested(out, nested_class, &field_indent, unit);
        }
        out.push_str(&format!("{base}}}\n"));
    }

    fn render_nested(&self, out: &mut String, class: &ClassDef, base: &str, unit: &str) {
        let indent = &format!("{base}{unit}");
        if self.opts.comments {
            push_doc(out, base, class.description.as_deref(), self.opts.comment_style);
        }
        let mut annotations = Vec::new();
        let lombok = self.opts.lombok;
        for (enabled, annotation) in [
            (lombok.data, "@Data"),
            (lombok.getter, "@Getter"),
            (lombok.setter, "@Setter"),
            (lombok.value, "@Value"),
            (lombok.no_args, "@NoArgsConstructor"),
            (lombok.all_args, "@AllArgsConstructor"),
            (lombok.builder, "@Builder"),
        ] {
            if enabled {
                annotations.push(annotation);
            }
        }
        for annotation in annotations {
            out.push_str(&format!("{base}{annotation}\n"));
        }
        let implements = if self.opts.serializable {
            " implements Serializable"
        } else {
            ""
        };
        out.push_str(&format!(
            "{base}public static class {}{implements} {{\n",
            class.name
        ));
        let field_indent = indent.clone();
        if let Some(text) = self.java_constructors(class, &field_indent, unit) {
            out.push_str(&text);
        }
        for field in &class.fields {
            if self.opts.comments {
                push_doc(out, &field_indent, field.description.as_deref(), self.opts.comment_style);
            }
            if self.opts.json_property && field.json_name != field.name {
                out.push_str(&format!(
                    "{field_indent}@JsonProperty(\"{}\")\n",
                    escape(&field.json_name)
                ));
            }
            let finals = if self.opts.lombok.value { "final " } else { "" };
            out.push_str(&format!(
                "{field_indent}private {finals}{} {};\n",
                self.java_type(&field.ty, field.required),
                field.name
            ));
        }
        if !self.opts.lombok.any() {
            if !class.fields.is_empty() {
                out.push('\n');
            }
            for field in &class.fields {
                let ty = self.java_type(&field.ty, field.required);
                let cap = capitalize(&field.name);
                out.push_str(&format!(
                    "{field_indent}public {ty} get{cap}() {{\n{field_indent}{unit}return {};\n{field_indent}}}\n\n",
                    field.name
                ));
                out.push_str(&format!(
                    "{field_indent}public void set{cap}({ty} {}) {{\n{field_indent}{unit}this.{} = {};\n{field_indent}}}\n\n",
                    field.name, field.name, field.name
                ));
            }
        }
        out.push_str(&format!("{base}}}\n"));
    }

    fn render_kotlin(&self, array_root: bool) -> String {
        let mut imports = BTreeSet::new();
        for class in &self.classes {
            for field in &class.fields {
                collect_kotlin_imports(&field.ty, &mut imports);
            }
        }
        if self.opts.json_property
            && self
                .classes
                .iter()
                .flat_map(|class| &class.fields)
                .any(|field| field.json_name != field.name)
        {
            imports.insert("com.fasterxml.jackson.annotation.JsonProperty".into());
        }

        let unit = " ".repeat(self.opts.indent);
        let mut out = String::new();
        if array_root {
            out.push_str("// JSON root is an array; this class describes one element.\n");
        }
        if !self.opts.package.is_empty() {
            out.push_str(&format!("package {};\n\n", self.opts.package));
        }
        if !imports.is_empty() {
            for import in &imports {
                out.push_str(&format!("import {import};\n"));
            }
            out.push('\n');
        }

        let Some(root) = self.classes.first() else {
            return out;
        };
        let nested: Vec<&ClassDef> = if self.opts.nested {
            self.classes.iter().skip(1).collect()
        } else {
            Vec::new()
        };
        self.render_kotlin_class(&mut out, root, "", &unit, &nested);
        if !self.opts.nested {
            for class in self.classes.iter().skip(1) {
                out.push('\n');
                self.render_kotlin_class(&mut out, class, "", &unit, &[]);
            }
        }
        out
    }

    fn render_kotlin_class(
        &self,
        out: &mut String,
        class: &ClassDef,
        base: &str,
        unit: &str,
        nested: &[&ClassDef],
    ) {
        if self.opts.comments {
            push_doc(out, base, class.description.as_deref(), self.opts.comment_style);
        }
        let body_indent = format!("{base}{unit}");
        let mut params = Vec::new();
        for field in &class.fields {
            let mut part = String::new();
            if self.opts.comments
                && let Some(description) = &field.description
            {
                match self.opts.comment_style {
                    CommentStyle::Javadoc => {
                        let text = description.replace("*/", "* /");
                        part.push_str(&format!(
                            "/**\n{body_indent} * {}\n{body_indent} */\n{body_indent}",
                            text.replace('\n', &format!("\n{body_indent} * "))
                        ));
                    }
                    CommentStyle::Line => part.push_str(&format!(
                        "// {}\n{body_indent}",
                        description.replace("*/", "* /")
                    )),
                }
            }
            if self.opts.json_property && field.json_name != field.name {
                part.push_str(&format!("@JsonProperty(\"{}\") ", escape(&field.json_name)));
            }
            part.push_str(&format!(
                "val {}: {}",
                field.name,
                self.kotlin_type(&field.ty, !field.required)
            ));
            if !field.required {
                part.push_str(" = null");
            }
            params.push(part);
        }
        let has_body = !nested.is_empty();
        let serial = if self.opts.serializable {
            " : java.io.Serializable"
        } else {
            ""
        };
        if params.is_empty() {
            if has_body {
                out.push_str(&format!("{base}class {}{serial} {{\n", class.name));
            } else {
                out.push_str(&format!("{base}class {}{serial}\n", class.name));
                return;
            }
        } else {
            out.push_str(&format!("{base}data class {}(", class.name));
            out.push('\n');
            for (i, part) in params.iter().enumerate() {
                out.push_str(&format!(
                    "{body_indent}{part}{}\n",
                    if i + 1 == params.len() { "" } else { "," }
                ));
            }
            if has_body {
                out.push_str(&format!("{base}){serial} {{\n"));
            } else {
                out.push_str(&format!("{base}){serial}\n"));
                return;
            }
        }
        for nested_class in nested {
            self.render_kotlin_class(out, nested_class, &body_indent, unit, &[]);
        }
        out.push_str(&format!("{base}}}\n"));
    }

    #[allow(clippy::only_used_in_recursion)]
    fn kotlin_type(&self, ty: &JavaType, nullable: bool) -> String {
        let base = match ty {
            JavaType::Bool => "Boolean".to_string(),
            JavaType::Int => "Int".to_string(),
            JavaType::Long => "Long".to_string(),
            JavaType::Double => "Double".to_string(),
            JavaType::Decimal => "BigDecimal".to_string(),
            JavaType::String => "String".to_string(),
            JavaType::LocalDate => "LocalDate".to_string(),
            JavaType::LocalTime => "LocalTime".to_string(),
            JavaType::LocalDateTime => "LocalDateTime".to_string(),
            JavaType::Uuid => "UUID".to_string(),
            JavaType::Object => "Any".to_string(),
            JavaType::Named(name) => name.clone(),
            JavaType::List(inner) => format!("List<{}>", self.kotlin_type(inner, false)),
            JavaType::Map(value) => format!("Map<String, {}>", self.kotlin_type(value, false)),
        };
        if nullable { format!("{base}?") } else { base }
    }

    /// Explicit constructors (and `serialVersionUID`) at the top of a Java
    /// class body; `None` when nothing was requested.
    fn java_constructors(&self, class: &ClassDef, indent: &str, unit: &str) -> Option<String> {
        let mut out = String::new();
        let no_args =
            self.opts.ctor_no_args && !self.opts.lombok.no_args && !self.opts.lombok.value;
        let all_args =
            self.opts.ctor_all_args && !self.opts.lombok.all_args && !class.fields.is_empty();
        if no_args {
            out.push_str(&format!("{indent}public {}() {{}}\n\n", class.name));
        }
        if all_args {
            let params: Vec<String> = class
                .fields
                .iter()
                .map(|field| {
                    format!(
                        "{} {}",
                        self.java_type(&field.ty, field.required),
                        field.name
                    )
                })
                .collect();
            out.push_str(&format!(
                "{indent}public {}({}) {{\n",
                class.name,
                params.join(", ")
            ));
            for field in &class.fields {
                out.push_str(&format!(
                    "{indent}{unit}this.{} = {};\n",
                    field.name, field.name
                ));
            }
            out.push_str(&format!("{indent}}}\n\n"));
        }
        if self.opts.serializable {
            out.push_str(&format!(
                "{indent}private static final long serialVersionUID = 1L;\n\n"
            ));
        }
        if out.is_empty() { None } else { Some(out) }
    }

    #[allow(clippy::only_used_in_recursion)]
    fn java_type(&self, ty: &JavaType, required: bool) -> String {
        match ty {
            JavaType::Bool => if required { "boolean" } else { "Boolean" }.into(),
            JavaType::Int => if required { "int" } else { "Integer" }.into(),
            JavaType::Long => if required { "long" } else { "Long" }.into(),
            JavaType::Double => if required { "double" } else { "Double" }.into(),
            JavaType::Decimal => "BigDecimal".into(),
            JavaType::String => "String".into(),
            JavaType::LocalDate => "LocalDate".into(),
            JavaType::LocalTime => "LocalTime".into(),
            JavaType::LocalDateTime => "LocalDateTime".into(),
            JavaType::Uuid => "UUID".into(),
            JavaType::Object => "Object".into(),
            JavaType::Named(name) => name.clone(),
            JavaType::List(inner) => format!("List<{}>", self.java_type(inner, false)),
            JavaType::Map(value) => format!("Map<String, {}>", self.java_type(value, false)),
        }
    }
}

fn with_type(schema: &Value, kind: &str) -> Value {
    let mut map = schema.as_object().cloned().unwrap_or_default();
    map.insert("type".into(), json!(kind));
    Value::Object(map)
}

fn schema_type(schema: &Value) -> Option<String> {
    match schema.get("type")? {
        Value::String(kind) => Some(kind.clone()),
        Value::Array(kinds) => kinds
            .iter()
            .filter_map(Value::as_str)
            .find(|kind| *kind != "null")
            .map(str::to_string),
        _ => None,
    }
}

fn merge_schema_objects(branches: &[Value]) -> Option<Node> {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for branch in branches {
        if let Some(Value::Object(props)) = branch.get("properties") {
            for (key, value) in props {
                properties.insert(key.clone(), value.clone());
            }
        }
        if let Some(items) = branch.get("required").and_then(Value::as_array) {
            required.extend(items.iter().cloned());
        }
    }
    if properties.is_empty() {
        return None;
    }
    // Re-use the single-object reader on a synthesized schema.
    let synthesized = json!({ "type": "object", "properties": properties, "required": required });
    Some(Node::Object(
        synthesized
            .get("properties")
            .and_then(Value::as_object)
            .map(|props| {
                let required: HashSet<&str> = synthesized
                    .get("required")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                props
                    .iter()
                    .map(|(key, value)| {
                        (
                            key.clone(),
                            node_from_schema_shallow(value),
                            required.contains(key.as_str()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
    ))
}

/// Object reading without a generator: nested objects/arrays are recognized,
/// refs are kept, and scalars map as usual.
fn node_from_schema_shallow(schema: &Value) -> Node {
    let node = node_from_schema_shallow_raw(schema);
    match schema.get("description").and_then(Value::as_str) {
        Some(text) if !text.trim().is_empty() => {
            Node::Described(Box::new(node), text.trim().to_string())
        }
        _ => node,
    }
}

fn node_from_schema_shallow_raw(schema: &Value) -> Node {
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        return Node::Ref(reference.to_string());
    }
    match schema_type(schema).as_deref() {
        Some("object") => {
            let required: HashSet<&str> = schema
                .get("required")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            match schema.get("properties").and_then(Value::as_object) {
                Some(props) => Node::Object(
                    props
                        .iter()
                        .map(|(key, value)| {
                            (
                                key.clone(),
                                node_from_schema_shallow(value),
                                required.contains(key.as_str()),
                            )
                        })
                        .collect(),
                ),
                None => match schema.get("additionalProperties") {
                    Some(Value::Object(_)) => Node::Map(Box::new(node_from_schema_shallow(
                        &schema["additionalProperties"],
                    ))),
                    _ => Node::Any,
                },
            }
        }
        Some("array") => Node::Array(Box::new(
            schema.get("items").map(node_from_schema_shallow).unwrap_or(Node::Any),
        )),
        Some("integer") => {
            if schema.get("format").and_then(Value::as_str) == Some("int64") {
                Node::Long
            } else {
                Node::Int
            }
        }
        Some("number") => Node::Double,
        Some("boolean") => Node::Bool,
        Some("string") => match schema.get("format").and_then(Value::as_str) {
            Some("date") => Node::Date,
            Some("time") => Node::Time,
            Some("date-time") => Node::DateTime,
            Some("uuid") => Node::Uuid,
            _ => Node::Str,
        },
        Some("null") => Node::Null,
        _ => Node::Any,
    }
}

fn collect_kotlin_imports(ty: &JavaType, imports: &mut BTreeSet<String>) {
    match ty {
        JavaType::Decimal => {
            imports.insert("java.math.BigDecimal".into());
        }
        JavaType::LocalDate => {
            imports.insert("java.time.LocalDate".into());
        }
        JavaType::LocalTime => {
            imports.insert("java.time.LocalTime".into());
        }
        JavaType::LocalDateTime => {
            imports.insert("java.time.LocalDateTime".into());
        }
        JavaType::Uuid => {
            imports.insert("java.util.UUID".into());
        }
        JavaType::List(inner) | JavaType::Map(inner) => {
            collect_kotlin_imports(inner, imports);
        }
        _ => {}
    }
}

fn collect_imports(ty: &JavaType, imports: &mut BTreeSet<String>) {
    match ty {
        JavaType::Decimal => {
            imports.insert("java.math.BigDecimal".into());
        }
        JavaType::LocalDate => {
            imports.insert("java.time.LocalDate".into());
        }
        JavaType::LocalTime => {
            imports.insert("java.time.LocalTime".into());
        }
        JavaType::LocalDateTime => {
            imports.insert("java.time.LocalDateTime".into());
        }
        JavaType::Uuid => {
            imports.insert("java.util.UUID".into());
        }
        JavaType::List(inner) => {
            imports.insert("java.util.List".into());
            collect_imports(inner, imports);
        }
        JavaType::Map(value) => {
            imports.insert("java.util.Map".into());
            collect_imports(value, imports);
        }
        _ => {}
    }
}


fn pascal_case(raw: &str) -> String {
    let mut out = String::new();
    let mut upper = true;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            if upper {
                out.extend(ch.to_uppercase());
                upper = false;
            } else {
                out.push(ch);
            }
        } else {
            upper = true;
        }
    }
    if out.is_empty() {
        out.push_str("Value");
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, 'C');
    }
    if is_keyword(&out) {
        out.push('_');
    }
    out
}

fn camel_case(raw: &str) -> String {
    let mut out = String::new();
    for (i, part) in raw
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .enumerate()
    {
        if i == 0 {
            let mut chars = part.chars();
            if let Some(first) = chars.next() {
                out.extend(first.to_lowercase());
                out.push_str(chars.as_str());
            }
        } else {
            out.push_str(&pascal_case(part));
        }
    }
    if out.is_empty() {
        out.push_str("value");
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if is_keyword(&out) {
        out.push('_');
    }
    out
}

fn singular(name: &str) -> String {
    if let Some(stem) = name.strip_suffix("ies") {
        format!("{stem}y")
    } else if name.ends_with("sses")
        || name.ends_with("shes")
        || name.ends_with("ches")
        || name.ends_with("xes")
        || name.ends_with("zes")
    {
        name[..name.len() - 2].to_string()
    } else if let Some(stem) = name.strip_suffix('s') {
        if stem.is_empty() { name.to_string() } else { stem.to_string() }
    } else {
        name.to_string()
    }
}

fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => name.to_string(),
    }
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "abstract"
            | "assert"
            | "boolean"
            | "break"
            | "byte"
            | "case"
            | "catch"
            | "char"
            | "class"
            | "const"
            | "continue"
            | "default"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "extends"
            | "final"
            | "finally"
            | "float"
            | "for"
            | "goto"
            | "if"
            | "implements"
            | "import"
            | "instanceof"
            | "int"
            | "interface"
            | "long"
            | "native"
            | "new"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "return"
            | "short"
            | "static"
            | "strictfp"
            | "super"
            | "switch"
            | "synchronized"
            | "this"
            | "throw"
            | "throws"
            | "transient"
            | "try"
            | "void"
            | "volatile"
            | "while"
            | "record"
            | "sealed"
            | "permits"
            | "var"
            | "yield"
    )
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{Lang, parse};

    fn export_source() -> ParsedFile {
        parse(
            r#"
package com.example;

@RestController
class UserController {
    @JsonProperty("user_name")
    private String name;
    private int age;
    private BigDecimal balance;
    private LocalDate birthday;
    private List<Item> items;
    private Map<String, Item> bySku;
    private Optional<String> nickname;
    private Status status;
    @JsonIgnore
    private String internal;

    static class Item {
        private String sku;
    }

    enum Status { ACTIVE, DISABLED }
}
"#,
            Lang::Java,
        )
    }

    #[test]
    fn json_sample_uses_types_and_json_names() {
        let parsed = export_source();
        let class = parsed.find("UserController").unwrap();
        let value = sample_json(&parsed, class);
        assert_eq!(value["user_name"], "string");
        assert_eq!(value["age"], 0);
        assert_eq!(value["balance"], 0);
        assert_eq!(value["birthday"], "2026-01-01");
        assert_eq!(value["items"], json!([]));
        assert_eq!(value["bySku"], json!({}));
        assert!(value["nickname"].is_null());
        assert_eq!(value["status"], "ACTIVE");
        assert!(value.get("internal").is_none());
        assert_eq!(value["age"], 0);
    }

    #[test]
    fn schema_marks_optional_and_formats() {
        let parsed = export_source();
        let class = parsed.find("UserController").unwrap();
        let schema = schema_json(&parsed, class);
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["properties"]["birthday"]["format"], "date");
        assert_eq!(schema["properties"]["status"]["enum"][0], "ACTIVE");
        let required: Vec<_> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(required.contains(&"age"));
        assert!(!required.contains(&"nickname"));
    }

    #[test]
    fn infers_nested_objects_and_arrays_from_json() {
        let code = from_json(
            r#"{"id": 1, "name": "a", "items": [{"sku": "x", "qty": 2}], "tags": ["a"], "big": 9999999999}"#,
            "Order",
            &Options::default(),
        )
        .unwrap();
        assert!(code.contains("public class Order"));
        assert!(code.contains("private int id;"));
        assert!(code.contains("private String name;"));
        assert!(code.contains("private List<Item> items;"));
        assert!(code.contains("private List<String> tags;"));
        assert!(code.contains("private long big;"));
        assert!(code.contains("public static class Item"));
        assert!(code.contains("private int qty;"));
        assert!(code.contains("@Data"));
    }

    #[test]
    fn merges_array_objects_and_marks_missing_fields_optional() {
        let code = from_json(
            r#"[{"a": 1, "b": true}, {"a": 2}]"#,
            "Row",
            &Options::default(),
        )
        .unwrap();
        assert!(code.contains("private int a;"));
        assert!(code.contains("private Boolean b;"));
        assert!(code.contains("JSON root is an array"));
    }

    #[test]
    fn reads_schema_refs_formats_and_required_flags() {
        let code = from_schema(
            r##"{
              "$schema": "https://json-schema.org/draft/2020-12/schema",
              "type": "object",
              "required": ["user"],
              "properties": {
                "user": { "$ref": "#/$defs/User" },
                "created": { "type": "string", "format": "date-time" }
              },
              "$defs": {
                "User": {
                  "type": "object",
                  "required": ["id"],
                  "properties": {
                    "id": { "type": "integer", "format": "int64" },
                    "nick": { "type": "string" }
                  }
                }
              }
            }"##,
            "Payload",
            &Options::default(),
        )
        .unwrap();
        assert!(code.contains("public class Payload"));
        assert!(code.contains("private User user;"));
        assert!(code.contains("private LocalDateTime created;"));
        assert!(code.contains("public static class User"));
        assert!(code.contains("private long id;"));
        assert!(code.contains("private String nick;"));
    }

    #[test]
    fn reused_non_object_defs_keep_their_type() {
        let code = from_schema(
            r##"{
              "type": "object",
              "properties": {
                "a": { "$ref": "#/$defs/Tags" },
                "b": { "$ref": "#/$defs/Tags" }
              },
              "$defs": { "Tags": { "type": "array", "items": { "type": "string" } } }
            }"##,
            "Wrapper",
            &Options::default(),
        )
        .unwrap();
        assert!(code.contains("private List<String> a;"));
        assert!(code.contains("private List<String> b;"));
        assert!(!code.contains("Tags"));
    }

    #[test]
    fn record_and_plain_modes() {
        let opts = Options { use_record: true, ..Options::default() };
        let code = from_json(r#"{"name": "x", "age": 3}"#, "Person", &opts).unwrap();
        assert!(code.contains("public record Person("));
        assert!(code.contains("String name"));
        assert!(code.contains("int age"));
        assert!(!code.contains("@Data"));

        let opts = Options { lombok: LombokOptions::default(), use_record: false, ..Options::default() };
        let code = from_json(r#"{"name": "x"}"#, "Person", &opts).unwrap();
        assert!(code.contains("public String getName()"));
        assert!(code.contains("public void setName(String name)"));
    }

    #[test]
    fn schema_includes_javadoc_descriptions() {
        let parsed = parse(
            r#"
/**
 * Entity基类
 *
 * @author Lion Li
 */
@Data
public class BaseEntity {
    /**
     * 创建组织ID
     */
    @TableField(fill = FieldFill.INSERT)
    private String orgId;

    /**
     * 请求参数
     */
    @JsonInclude(JsonInclude.Include.NON_EMPTY)
    private Map<String, Object> params;
}
"#,
            Lang::Java,
        );
        let class = parsed.find("BaseEntity").unwrap();
        assert_eq!(class.description.as_deref(), Some("Entity基类"));
        assert_eq!(class.fields[0].description.as_deref(), Some("创建组织ID"));

        let schema = schema_json(&parsed, class);
        assert_eq!(schema["description"], "Entity基类");
        assert_eq!(schema["properties"]["orgId"]["description"], "创建组织ID");
        assert_eq!(schema["properties"]["params"]["description"], "请求参数");
        assert_eq!(schema["properties"]["params"]["additionalProperties"], true);
    }

    #[test]
    fn reads_the_superclass_and_merges_its_fields() {
        let parsed = parse(
            "class Child extends Parent { private String own; }",
            Lang::Java,
        );
        let child = parsed.find("Child").unwrap();
        assert_eq!(child.extends.as_deref(), Some("Parent"));

        let parsed = parse(
            "class Parent { private String id; } class Child extends Parent { private String own; }",
            Lang::Java,
        );
        let child = parsed.find("Child").unwrap();
        let value = sample_json(&parsed, child);
        assert_eq!(value["id"], "string");
        assert_eq!(value["own"], "string");
    }

    #[test]
    fn reads_java_records_and_kotlin_data_classes() {
        let record = parse(
            r#"
public record Point(int x, int y, @JsonProperty("label") String name) {}
"#,
            Lang::Java,
        );
        let point = record.find("Point").unwrap();
        assert_eq!(point.kind, ClassKind::Record);
        let value = sample_json(&record, point);
        assert_eq!(value["x"], 0);
        assert_eq!(value["label"], "string");

        let kotlin = parse(
            r#"
package com.example

data class UserDto(
    @JsonProperty("user_name") val name: String,
    val age: Int,
    val address: Address?,
    val tags: List<String> = emptyList()
) {
    data class Address(val city: String)
    val nickname: String? = null
    fun greet(): String = "hi"
}
"#,
            Lang::Kotlin,
        );
        let user = kotlin.find("UserDto").unwrap();
        let names: Vec<_> = user.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["name", "age", "address", "tags", "nickname"]);
        assert_eq!(user.fields[0].json_name, "user_name");
        assert_eq!(user.fields[3].ty, TypeRef::List(Box::new(TypeRef::String)));
        let value = sample_json(&kotlin, user);
        assert_eq!(value["address"]["city"], "string");
        assert_eq!(value["tags"], json!([]));
        assert_eq!(value["nickname"], "string");
    }

    #[test]
    fn kotlin_class_without_a_body_does_not_swallow_the_next_one() {
        let parsed = parse(
            "data class A(val x: Int)\ndata class B(val y: String)\n",
            Lang::Kotlin,
        );
        let names: Vec<_> = parsed.classes.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        assert_eq!(parsed.find("B").unwrap().fields[0].name, "y");
    }

    #[test]
    fn schema_descriptions_become_comments_only_when_enabled() {
        let schema = r##"{
          "type": "object",
          "description": "用户信息",
          "required": ["userName"],
          "properties": {
            "userName": { "type": "string", "description": "登录名" },
            "age": { "type": "integer", "description": "年龄" }
          }
        }"##;
        let code = from_schema(schema, "User", &Options::default()).unwrap();
        assert!(code.contains("/**
 * 用户信息
 */"));
        assert!(code.contains(" * 登录名"));
        assert!(code.contains(" * 年龄"));

        let opts = Options { comments: false, ..Options::default() };
        let code = from_schema(schema, "User", &opts).unwrap();
        assert!(!code.contains("登录名"));
        assert!(!code.contains("用户信息"));
    }

    #[test]
    fn kotlin_generation_from_json() {
        let opts = Options {
            language: Language::Kotlin,
            package: "com.example".into(),
            ..Options::default()
        };
        let code = from_json(
            r#"{"id": 1, "user_name": "x", "items": [{"sku": "a"}], "nick": null}"#,
            "OrderDto",
            &opts,
        )
        .unwrap();
        assert!(code.contains("package com.example"));
        assert!(code.contains("data class OrderDto("));
        assert!(code.contains("val id: Int"));
        assert!(code.contains("@JsonProperty(\"user_name\")"));
        assert!(code.contains("val userName: String"));
        assert!(code.contains("val items: List<Item>"));
        assert!(code.contains("val nick: Any? = null"));
        assert!(code.contains("class Item("));
        assert!(!code.contains("@Data"));
    }

    #[test]
    fn kotlin_generation_from_schema_uses_comments_and_formats() {
        let schema = r##"{
          "type": "object",
          "description": "用户信息",
          "required": ["name"],
          "properties": {
            "name": { "type": "string", "description": "登录名" },
            "createdAt": { "type": "string", "format": "date-time" }
          }
        }"##;
        let opts = Options { language: Language::Kotlin, ..Options::default() };
        let code = from_schema(schema, "User", &opts).unwrap();
        assert!(code.contains("/**
 * 用户信息
 */"));
        assert!(code.contains(" * 登录名"));
        assert!(code.contains("val name: String"));
        assert!(code.contains("val createdAt: LocalDateTime? = null"));
        assert!(code.contains("import java.time.LocalDateTime"));
    }

    #[test]
    fn constructors_come_first_and_serializable_is_optional() {
        let code = from_json(r#"{"a": 1}"#, "Item", &Options::default()).unwrap();
        let class_at = code.find("public class Item").unwrap();
        let ctor_at = code.find("public Item()").unwrap();
        let field_at = code.find("private int a;").unwrap();
        assert!(class_at < ctor_at && ctor_at < field_at);
        assert!(!code.contains("implements Serializable"));

        let opts = Options { serializable: true, ..Options::default() };
        let code = from_json(r#"{"a": 1}"#, "Item", &opts).unwrap();
        assert!(code.contains("public class Item implements Serializable"));
        assert!(code.contains("private static final long serialVersionUID = 1L;"));
    }

    #[test]
    fn two_field_record_is_valid_java() {
        let opts = Options { use_record: true, ..Options::default() };
        let code = from_json(r#"{"id": 1, "name": "Alice"}"#, "Broken", &opts).unwrap();
        assert!(code.contains("public record Broken(\n    int id,\n    String name\n) {"));
        assert!(!code.contains("(,"));
        assert_eq!(code.matches('{').count(), code.matches('}').count());
        compile_java(&code, "Broken");
    }

    #[test]
    fn kotlin_empty_objects_have_no_extra_brace() {
        let opts = Options { language: Language::Kotlin, ..Options::default() };
        let code = from_json("{}", "Empty", &opts).unwrap();
        assert_eq!(code.trim(), "class Empty");

        let code = from_json(r#"{"metadata": {}}"#, "Envelope", &opts).unwrap();
        assert!(code.contains("data class Envelope(\n    val metadata: Metadata\n)"));
        assert!(code.contains("class Metadata"));
        assert_eq!(code.matches('{').count(), code.matches('}').count());
    }

    /// Compiles with the local `javac` when a Java 16+ toolchain is available;
    /// machines without one skip the check.
    fn compile_java(code: &str, name: &str) {
        let Ok(version) = std::process::Command::new("javac").arg("-version").output() else {
            return;
        };
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&version.stdout),
            String::from_utf8_lossy(&version.stderr)
        );
        let major = text
            .split_whitespace()
            .find_map(|part| part.split('.').next().and_then(|v| v.parse::<u32>().ok()));
        if major.unwrap_or(0) < 16 {
            return;
        }
        let dir = std::env::temp_dir().join(format!("pojo-json-javac-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("{name}.java"));
        std::fs::write(&file, code).unwrap();
        let output = std::process::Command::new("javac")
            .args(["-proc:none", "-d"])
            .arg(&dir)
            .arg(&file)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            output.status.success(),
            "javac rejected the generated record:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn single_line_comment_style() {
        let schema = r##"{"type":"object","description":"用户","properties":{"a":{"type":"string","description":"名字"}}}"##;
        let opts = Options { comment_style: CommentStyle::Line, ..Options::default() };
        let code = from_schema(schema, "User", &opts).unwrap();
        assert!(code.contains("// 用户"));
        assert!(code.contains("// 名字"));
        assert!(!code.contains("/** 名字 */"));
    }

    #[test]
    fn singular_forms() {
        assert_eq!(singular("items"), "item");
        assert_eq!(singular("addresses"), "address");
        assert_eq!(singular("companies"), "company");
        assert_eq!(singular("boxes"), "box");
    }

    #[test]
    fn json_property_only_when_the_name_differs() {
        let code = from_json(
            r#"{"first_name": "x", "age": 1}"#,
            "Person",
            &Options::default(),
        )
        .unwrap();
        assert!(code.contains("@JsonProperty(\"first_name\")"));
        assert!(!code.contains("@JsonProperty(\"age\")"));
    }
}
