//! Reads the fields of a Java or Kotlin class well enough to describe it as
//! JSON: names, types, `@JsonProperty`/`@JsonIgnore`, nested classes and enum
//! constants. This is a tolerant tokenizer, not a compiler.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Java,
    Kotlin,
}

impl Lang {
    pub fn from_editor(language: &str) -> Option<Self> {
        match language.to_ascii_lowercase().as_str() {
            "java" => Some(Lang::Java),
            "kotlin" | "kt" => Some(Lang::Kotlin),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeRef {
    Bool,
    Char,
    Byte,
    Short,
    Int,
    Long,
    Float,
    Double,
    Decimal,
    String,
    Uuid,
    Date,
    LocalDate,
    LocalTime,
    LocalDateTime,
    Instant,
    Duration,
    List(Box<TypeRef>),
    Set(Box<TypeRef>),
    Map(Box<TypeRef>, Box<TypeRef>),
    Array(Box<TypeRef>),
    Optional(Box<TypeRef>),
    /// Kotlin's `T?`: the shape is still known, but the field may be absent.
    Nullable(Box<TypeRef>),
    Class(String),
    Unknown(String),
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub ty: TypeRef,
    pub json_name: String,
    pub ignored: bool,
    pub is_static: bool,
    pub is_transient: bool,
    /// Its Javadoc/KDoc, when one precedes the declaration.
    pub description: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassKind {
    Class,
    Record,
    Enum,
    Interface,
}

#[derive(Clone, Debug)]
pub struct ClassModel {
    pub name: String,
    pub kind: ClassKind,
    pub line: u32,
    pub end_line: u32,
    pub fields: Vec<Field>,
    pub enum_constants: Vec<String>,
    pub nested: Vec<ClassModel>,
    /// The direct superclass, when the header names one.
    pub extends: Option<String>,
    /// The type's Javadoc/KDoc, when one precedes the declaration.
    pub description: Option<String>,
}

impl ClassModel {
    /// The class whose body contains `line`, innermost first.
    pub fn at_line(&self, line: u32) -> Option<&ClassModel> {
        if line < self.line || line > self.end_line {
            return None;
        }
        for nested in &self.nested {
            if let Some(found) = nested.at_line(line) {
                return Some(found);
            }
        }
        Some(self)
    }

    /// Finds a class or enum declared in this file by simple name.
    pub fn find(&self, name: &str) -> Option<&ClassModel> {
        if self.name == name {
            return Some(self);
        }
        for nested in &self.nested {
            if let Some(found) = nested.find(name) {
                return Some(found);
            }
        }
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct ParsedFile {
    pub package: Option<String>,
    pub imports: Vec<String>,
    pub classes: Vec<ClassModel>,
}

impl ParsedFile {
    pub fn class_at(&self, line: u32) -> Option<&ClassModel> {
        let mut best: Option<&ClassModel> = None;
        for class in &self.classes {
            if let Some(found) = class.at_line(line) {
                let span = found.end_line - found.line;
                if best.is_none_or(|b| span < b.end_line - b.line) {
                    best = Some(found);
                }
            }
        }
        best.or_else(|| self.classes.first())
    }

    pub fn find(&self, name: &str) -> Option<&ClassModel> {
        self.classes.iter().find_map(|class| class.find(name))
    }
}

// ------------------------------------------------------------------ tokens

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Ident(String),
    Str(String),
    /// A `/** … */` comment's text, for descriptions.
    Doc(String),
    Punct(char),
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    line: u32,
}

fn tokenize(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut line = 0u32;
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            let start_line = line;
            let is_doc = i + 2 < chars.len()
                && chars[i + 2] == '*'
                && !(i + 3 < chars.len() && chars[i + 3] == '/');
            let mut depth = 1usize;
            i += if is_doc { 3 } else { 2 };
            let mut text = String::new();
            while i < chars.len() && depth > 0 {
                if chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    depth -= 1;
                    i += 2;
                } else {
                    if chars[i] == '\n' {
                        line += 1;
                        if is_doc {
                            text.push('\n');
                        }
                    } else if is_doc {
                        text.push(chars[i]);
                    }
                    i += 1;
                }
            }
            if is_doc {
                let text = clean_doc(&text);
                if !text.is_empty() {
                    out.push(Token { kind: Kind::Doc(text), line: start_line });
                }
            }
            continue;
        }
        // Text blocks and Kotlin raw strings.
        if c == '"' && i + 2 < chars.len() && chars[i + 1] == '"' && chars[i + 2] == '"' {
            let start_line = line;
            i += 3;
            let mut value = String::new();
            while i < chars.len() {
                if i + 2 < chars.len() && chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"' {
                    i += 3;
                    break;
                }
                if chars[i] == '\n' {
                    line += 1;
                }
                value.push(chars[i]);
                i += 1;
            }
            out.push(Token { kind: Kind::Str(value), line: start_line });
            continue;
        }
        if c == '"' {
            let start_line = line;
            i += 1;
            let mut value = String::new();
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\\' && i + 1 < chars.len() {
                    value.push(match chars[i + 1] {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        other => other,
                    });
                    i += 2;
                    continue;
                }
                if ch == '"' || ch == '\n' {
                    if ch == '"' {
                        i += 1;
                    }
                    break;
                }
                value.push(ch);
                i += 1;
            }
            out.push(Token { kind: Kind::Str(value), line: start_line });
            continue;
        }
        if c == '\'' {
            i += 1;
            while i < chars.len() && chars[i] != '\'' && chars[i] != '\n' {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            if i < chars.len() && chars[i] == '\'' {
                i += 1;
            }
            continue;
        }
        if c.is_alphanumeric() || c == '_' || c == '$' {
            let start_line = line;
            let mut ident = String::new();
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                ident.push(chars[i]);
                i += 1;
            }
            out.push(Token { kind: Kind::Ident(ident), line: start_line });
            continue;
        }
        if c.is_ascii_digit() {
            let start_line = line;
            let mut number = String::new();
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                number.push(chars[i]);
                i += 1;
            }
            out.push(Token { kind: Kind::Ident(number), line: start_line });
            continue;
        }
        out.push(Token { kind: Kind::Punct(c), line });
        i += 1;
    }

    out
}

/// A Javadoc/KDoc comment as one line: leading `*`s removed, tag lines
/// (`@author`, `@param`, …) dropped, paragraphs joined with a space.
fn clean_doc(raw: &str) -> String {
    raw.lines()
        .map(|line| line.trim().trim_start_matches('*').trim())
        .filter(|line| !line.is_empty() && !line.starts_with('@'))
        .collect::<Vec<_>>()
        .join(" ")
}

// ------------------------------------------------------------------ parser

#[derive(Clone, Debug, Default)]
struct Annotation {
    name: String,
    value: Option<String>,
    flag: Option<bool>,
}

struct Parser<'a> {
    tokens: &'a [Token],
    lang: Lang,
    i: usize,
    package: Option<String>,
    imports: Vec<String>,
}

pub fn parse(text: &str, lang: Lang) -> ParsedFile {
    let tokens = tokenize(text);
    let mut parser = Parser { tokens: &tokens, lang, i: 0, package: None, imports: Vec::new() };
    let classes = parser.top_level();
    ParsedFile { package: parser.package, imports: parser.imports, classes }
}

impl Parser<'_> {
    fn top_level(&mut self) -> Vec<ClassModel> {
        let mut classes = Vec::new();
        let mut annotations = Vec::new();
        let mut modifiers = Modifiers::default();
        let mut doc: Option<String> = None;

        while self.i < self.tokens.len() {
            let kind = self.tokens[self.i].kind.clone();
            match kind {
                Kind::Doc(text) => {
                    doc = Some(text);
                    self.i += 1;
                }
                Kind::Punct('@') => {
                    if let Some(ann) = self.annotation() {
                        annotations.push(ann);
                    }
                }
                Kind::Ident(word) if word == "package" => {
                    doc = None;
                    self.i += 1;
                    self.package = Some(self.qualified_name());
                }
                Kind::Ident(word) if word == "import" => {
                    doc = None;
                    self.i += 1;
                    if matches!(self.peek_ident(), Some("static")) {
                        self.i += 1;
                    }
                    let name = self.qualified_name();
                    if !name.is_empty() {
                        self.imports.push(name);
                    }
                }
                Kind::Ident(word) if is_modifier(&word) => {
                    modifiers.set(&word);
                    self.i += 1;
                }
                Kind::Ident(word) if is_type_keyword(&word) => {
                    let anns = std::mem::take(&mut annotations);
                    let mods = std::mem::take(&mut modifiers);
                    if let Some(class) = self.type_decl(&anns, &mods, doc.take()) {
                        classes.push(class);
                    }
                }
                Kind::Punct(';') | Kind::Punct('}') => {
                    annotations.clear();
                    modifiers = Modifiers::default();
                    doc = None;
                    self.i += 1;
                }
                _ => {
                    annotations.clear();
                    modifiers = Modifiers::default();
                    doc = None;
                    self.i += 1;
                }
            }
        }
        classes
    }

    fn annotation(&mut self) -> Option<Annotation> {
        self.i += 1; // '@'
        // Kotlin use-site target: `@get:JsonProperty`.
        if let (Some(Kind::Ident(_)), Some(Token { kind: Kind::Punct(':'), .. })) =
            (self.tokens.get(self.i).map(|t| &t.kind), self.tokens.get(self.i + 1))
        {
            self.i += 2;
        }
        let Kind::Ident(name) = self.tokens.get(self.i)?.kind.clone() else {
            return None;
        };
        self.i += 1;
        let mut value = None;
        let mut flag = None;
        if matches!(self.peek(), Some(Kind::Punct('('))) {
            self.i += 1;
            let start = self.i;
            let mut depth = 0i32;
            while self.i < self.tokens.len() {
                match &self.tokens[self.i].kind {
                    Kind::Punct('(') => depth += 1,
                    Kind::Punct(')') if depth == 0 => break,
                    Kind::Punct(')') => depth -= 1,
                    _ => {}
                }
                self.i += 1;
            }
            let args = &self.tokens[start..self.i.min(self.tokens.len())];
            value = args.iter().find_map(|t| match &t.kind {
                Kind::Str(s) => Some(s.clone()),
                _ => None,
            });
            flag = args.iter().find_map(|t| match &t.kind {
                Kind::Ident(w) if w == "true" => Some(true),
                Kind::Ident(w) if w == "false" => Some(false),
                _ => None,
            });
            if self.i < self.tokens.len() {
                self.i += 1; // ')'
            }
        }
        Some(Annotation { name, value, flag })
    }

    fn qualified_name(&mut self) -> String {
        let mut name = String::new();
        let mut line = self.tokens.get(self.i).map(|token| token.line);
        while self.i < self.tokens.len() {
            // Kotlin has no terminating `;`: the statement ends at the line break.
            if line.is_some_and(|line| self.tokens[self.i].line > line) {
                break;
            }
            line = Some(self.tokens[self.i].line);
            match &self.tokens[self.i].kind {
                Kind::Ident(word) => {
                    if !name.is_empty() {
                        name.push('.');
                    }
                    name.push_str(word);
                    self.i += 1;
                }
                Kind::Punct('.') => self.i += 1,
                Kind::Punct('*') => {
                    if !name.is_empty() {
                        name.push_str(".*");
                    }
                    self.i += 1;
                    break;
                }
                Kind::Punct(';') => {
                    self.i += 1;
                    break;
                }
                _ => break,
            }
        }
        name
    }

    fn type_decl(
        &mut self,
        _anns: &[Annotation],
        _mods: &Modifiers,
        description: Option<String>,
    ) -> Option<ClassModel> {
        let keyword = match self.tokens.get(self.i)?.kind.clone() {
            Kind::Ident(word) => word,
            _ => return None,
        };
        self.i += 1;
        // Kotlin `enum class Foo`, `data class Foo`.
        if matches!(self.peek_ident(), Some("class")) {
            self.i += 1;
        }
        let kind = match keyword.as_str() {
            "record" => ClassKind::Record,
            "enum" => ClassKind::Enum,
            "interface" => ClassKind::Interface,
            _ => ClassKind::Class,
        };
        let name = match self.tokens.get(self.i)?.kind.clone() {
            Kind::Ident(name) if !is_type_keyword(&name) => name,
            _ => return None,
        };
        let line = self.tokens.get(self.i.saturating_sub(1))?.line;
        self.i += 1;
        self.skip_angle_params();

        // Java records declare their components in parentheses.
        let mut fields = Vec::new();
        if kind == ClassKind::Record && matches!(self.peek(), Some(Kind::Punct('('))) {
            fields.extend(self.record_components());
        }
        // Kotlin primary constructor.
        if self.lang == Lang::Kotlin && matches!(self.peek(), Some(Kind::Punct('('))) {
            fields.extend(self.kotlin_constructor_params());
        }

        // Skip `extends`/`implements`/`where`/constructor modifiers until the body.
        // A Kotlin class may have no body at all; its declaration ends at the
        // first token on a later line that does not continue the header.
        let mut last_line = line;
        let mut extends = None;
        loop {
            if self.i >= self.tokens.len() {
                break;
            }
            let token = &self.tokens[self.i];
            let names_parent = match &token.kind {
                Kind::Ident(word) => self.lang == Lang::Java && word == "extends",
                Kind::Punct(':') => self.lang == Lang::Kotlin,
                _ => false,
            };
            if names_parent && extends.is_none() {
                extends = self.next_ident();
            }
            match &token.kind {
                Kind::Punct('{') => break,
                Kind::Punct(';') => {
                    dedupe_fields(&mut fields);
                    return Some(ClassModel {
                        name,
                        kind,
                        line,
                        end_line: last_line,
                        fields,
                        enum_constants: Vec::new(),
                        nested: Vec::new(),
                        extends,
                        description,
                    });
                }
                _ => {
                    if self.lang == Lang::Kotlin
                        && token.line > last_line
                        && !continues_header(self.tokens, self.i)
                    {
                        dedupe_fields(&mut fields);
                        return Some(ClassModel {
                            name,
                            kind,
                            line,
                            end_line: last_line,
                            fields,
                            enum_constants: Vec::new(),
                            nested: Vec::new(),
                            extends,
                            description,
                        });
                    }
                    last_line = token.line;
                    self.i += 1;
                }
            }
        }
        if self.i >= self.tokens.len() {
            dedupe_fields(&mut fields);
            return Some(ClassModel {
                name,
                kind,
                line,
                end_line: last_line,
                fields,
                enum_constants: Vec::new(),
                nested: Vec::new(),
                extends,
                description,
            });
        }
        self.i += 1; // '{'

        let mut enum_constants = Vec::new();
        if kind == ClassKind::Enum {
            enum_constants = self.enum_constants();
        }

        let mut nested = Vec::new();
        let mut annotations = Vec::new();
        let mut modifiers = Modifiers::default();
        let mut doc: Option<String> = None;
        let mut end_line = line;

        while self.i < self.tokens.len() {
            let token = self.tokens[self.i].clone();
            match &token.kind {
                Kind::Punct('}') => {
                    end_line = token.line;
                    self.i += 1;
                    break;
                }
                Kind::Punct(';') => {
                    annotations.clear();
                    modifiers = Modifiers::default();
                    doc = None;
                    self.i += 1;
                }
                Kind::Doc(text) => {
                    doc = Some(text.clone());
                    self.i += 1;
                }
                Kind::Punct('@') => {
                    if let Some(ann) = self.annotation() {
                        annotations.push(ann);
                    }
                }
                Kind::Punct('{') => self.skip_balanced('{', '}'),
                Kind::Ident(word) if self.lang == Lang::Java && is_modifier(word) => {
                    modifiers.set(word);
                    self.i += 1;
                }
                Kind::Ident(word) if is_type_keyword(word) => {
                    if self.lang == Lang::Kotlin {
                        // `object Foo { … }` and `companion object`.
                        if word == "object" {
                            self.skip_named_object();
                            annotations.clear();
                            modifiers = Modifiers::default();
                            continue;
                        }
                    }
                    let anns = std::mem::take(&mut annotations);
                    let mods = std::mem::take(&mut modifiers);
                    if let Some(class) = self.type_decl(&anns, &mods, doc.take()) {
                        nested.push(class);
                    }
                }
                Kind::Ident(word) if self.lang == Lang::Kotlin && word == "init" => {
                    self.i += 1;
                    if matches!(self.peek(), Some(Kind::Punct('{'))) {
                        self.skip_balanced('{', '}');
                    }
                }
                Kind::Ident(word) if self.lang == Lang::Kotlin && word == "companion" => {
                    self.i += 1;
                    self.skip_named_object();
                }
                Kind::Ident(word) if self.lang == Lang::Kotlin && (word == "val" || word == "var") => {
                    let anns = std::mem::take(&mut annotations);
                    let mods = std::mem::take(&mut modifiers);
                    if let Some(field) = self.kotlin_property(&anns, &mods, doc.take()) {
                        fields.push(field);
                    }
                }
                Kind::Ident(word) if self.lang == Lang::Kotlin && (word == "fun" || word == "constructor") => {
                    self.skip_kotlin_member();
                    annotations.clear();
                    modifiers = Modifiers::default();
                }
                Kind::Ident(word) if self.lang == Lang::Kotlin && is_modifier(word) => {
                    modifiers.set(word);
                    self.i += 1;
                }
                _ => {
                    let anns = std::mem::take(&mut annotations);
                    let mods = std::mem::take(&mut modifiers);
                    if self.lang == Lang::Java {
                        if let Some(field) = self.java_member(&anns, &mods, doc.take()) {
                            fields.push(field);
                        }
                    } else {
                        self.skip_kotlin_member();
                    }
                }
            }
        }

        dedupe_fields(&mut fields);
        Some(ClassModel { name, kind, line, end_line, fields, enum_constants, nested, extends, description })
    }

    fn enum_constants(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        let mut depth = 0i32;
        while self.i < self.tokens.len() {
            match &self.tokens[self.i].kind {
                Kind::Punct('{') | Kind::Punct('(') | Kind::Punct('[') => depth += 1,
                Kind::Punct('}') if depth == 0 => break,
                Kind::Punct('}') | Kind::Punct(')') | Kind::Punct(']') => depth -= 1,
                Kind::Punct(';') if depth == 0 => {
                    self.i += 1;
                    break;
                }
                Kind::Punct('@') => {
                    let (_, next) = annotation_in(self.tokens, self.i);
                    self.i = next;
                    continue;
                }
                Kind::Ident(name) if depth == 0 => {
                    // Skip `implements` and method-like pieces after constants.
                    if name == "implements" {
                        while self.i < self.tokens.len()
                            && !matches!(self.tokens[self.i].kind, Kind::Punct('{') | Kind::Punct(';'))
                        {
                            self.i += 1;
                        }
                        if self.i < self.tokens.len() && matches!(self.tokens[self.i].kind, Kind::Punct('{')) {
                            self.skip_balanced('{', '}');
                        }
                        continue;
                    }
                    out.push(name.clone());
                }
                _ => {}
            }
            self.i += 1;
        }
        out
    }

    fn record_components(&mut self) -> Vec<Field> {
        let start = self.i;
        self.skip_balanced('(', ')');
        let inner = &self.tokens[start + 1..self.i.saturating_sub(1).max(start + 1)];
        let mut out = Vec::new();
        for part in split_top(inner, ',') {
            let (description, mut idx) = leading_doc(&part);
            let mut anns = Vec::new();
            while matches!(part.get(idx).map(|t| &t.kind), Some(Kind::Punct('@'))) {
                let (ann, next) = annotation_in(&part, idx);
                if let Some(ann) = ann {
                    anns.push(ann);
                }
                idx = next;
            }
            if let Some(field) =
                self.declaration_field(&part[idx..], &anns, &Modifiers::default(), description)
            {
                out.push(field);
            }
        }
        out
    }

    fn kotlin_constructor_params(&mut self) -> Vec<Field> {
        let start = self.i;
        self.skip_balanced('(', ')');
        let inner = &self.tokens[start + 1..self.i.saturating_sub(1).max(start + 1)];
        let mut out = Vec::new();
        for part in split_top(inner, ',') {
            let (description, mut idx) = leading_doc(&part);
            let mut anns = Vec::new();
            while matches!(part.get(idx).map(|t| &t.kind), Some(Kind::Punct('@'))) {
                // Reuse the annotation reader over a local cursor.
                let (ann, next) = annotation_in(&part, idx);
                if let Some(ann) = ann {
                    anns.push(ann);
                }
                idx = next;
            }
            let rest = &part[idx..];
            let has_property = rest.iter().any(|t| matches!(&t.kind, Kind::Ident(w) if w == "val" || w == "var"));
            if !has_property {
                continue;
            }
            if let Some(field) =
                self.kotlin_field(rest, &anns, &Modifiers::default(), description)
            {
                out.push(field);
            }
        }
        out
    }

    fn kotlin_property(
        &mut self,
        anns: &[Annotation],
        mods: &Modifiers,
        description: Option<String>,
    ) -> Option<Field> {
        let start = self.i;
        self.i += 1; // val / var
        while self.i < self.tokens.len() {
            match &self.tokens[self.i].kind {
                Kind::Punct('=') | Kind::Punct(';') => break,
                Kind::Punct('{') => break,
                Kind::Ident(w) if w == "get" || w == "set" => break,
                Kind::Punct('}') => return None,
                _ => self.i += 1,
            }
        }
        let decl = &self.tokens[start..self.i];
        let field = self.kotlin_field(decl, anns, mods, description);
        // Skip an initializer, accessor block or expression-bodied accessor;
        // Kotlin members end at the line break, not at a semicolon.
        if matches!(self.peek(), Some(Kind::Punct('='))) {
            self.skip_kotlin_line();
        } else if matches!(self.peek(), Some(Kind::Punct('{'))) {
            self.skip_balanced('{', '}');
        } else if matches!(self.peek_ident(), Some("get" | "set")) {
            self.skip_kotlin_line();
        }
        field
    }

    /// Kotlin: `val name: String`, optionally after `val`/`var` and modifiers.
    fn kotlin_field(
        &self,
        decl: &[Token],
        anns: &[Annotation],
        mods: &Modifiers,
        description: Option<String>,
    ) -> Option<Field> {
        let mut idx = 0usize;
        while let Some(Token { kind: Kind::Ident(word), .. }) = decl.get(idx) {
            if word == "val" || word == "var" || is_modifier(word) {
                idx += 1;
            } else {
                break;
            }
        }
        let name = match decl.get(idx)?.kind.clone() {
            Kind::Ident(name) if !is_type_keyword(&name) => name,
            _ => return None,
        };
        idx += 1;
        if !matches!(decl.get(idx).map(|t| &t.kind), Some(Kind::Punct(':'))) {
            return None;
        }
        idx += 1;
        let mut end = idx;
        let mut depth = 0i32;
        while end < decl.len() {
            match &decl[end].kind {
                Kind::Punct('=') if depth <= 0 => break,
                Kind::Punct('<') | Kind::Punct('(') => depth += 1,
                Kind::Punct('>') | Kind::Punct(')') => depth -= 1,
                _ => {}
            }
            end += 1;
        }
        let ty = parse_type(&decl[idx..end]);
        let json_name = anns
            .iter()
            .find(|a| a.name == "JsonProperty")
            .and_then(|a| a.value.clone())
            .unwrap_or_else(|| name.clone());
        let ignored = anns.iter().any(|a| a.name == "JsonIgnore" && a.flag != Some(false));
        Some(Field {
            name,
            ty,
            json_name,
            ignored,
            is_static: mods.is_static,
            is_transient: mods.is_transient,
            description,
        })
    }

    /// Skips the rest of a Kotlin line (an expression body or accessor),
    /// stopping before the next member.
    fn skip_kotlin_line(&mut self) {
        let start_line = self.tokens.get(self.i).map(|t| t.line).unwrap_or(0);
        let mut depth = 0i32;
        while self.i < self.tokens.len() {
            let token = &self.tokens[self.i];
            if depth <= 0 && token.line > start_line {
                return;
            }
            match &token.kind {
                Kind::Punct('(') | Kind::Punct('[') => depth += 1,
                Kind::Punct(')') | Kind::Punct(']') => depth -= 1,
                Kind::Punct('{') if depth <= 0 => {
                    self.skip_balanced('{', '}');
                    return;
                }
                Kind::Punct('}') if depth <= 0 => return,
                _ => {}
            }
            self.i += 1;
        }
    }

    fn java_member(
        &mut self,
        anns: &[Annotation],
        mods: &Modifiers,
        description: Option<String>,
    ) -> Option<Field> {
        let start = self.i;
        let mut depth = 0i32;
        let mut term = None;
        while self.i < self.tokens.len() {
            match &self.tokens[self.i].kind {
                Kind::Punct('<') => {
                    depth += 1;
                    self.i += 1;
                }
                Kind::Punct('>') => {
                    depth -= 1;
                    self.i += 1;
                }
                Kind::Punct('(') | Kind::Punct('{') if depth <= 0 => {
                    term = Some('(');
                    break;
                }
                Kind::Punct('=') | Kind::Punct(';') | Kind::Punct(',') if depth <= 0 => {
                    term = Some(match &self.tokens[self.i].kind {
                        Kind::Punct('=') => '=',
                        Kind::Punct(',') => ',',
                        _ => ';',
                    });
                    break;
                }
                Kind::Punct('}') => return None,
                _ => self.i += 1,
            }
        }
        let decl = &self.tokens[start..self.i];
        match term {
            Some('(') => {
                // A method, constructor or field with an initializer call:
                // `Foo bar = new Foo();` stops at '=' first, so '(' here is a
                // declaration with a method signature.
                self.skip_balanced('(', ')');
                while self.i < self.tokens.len() {
                    match &self.tokens[self.i].kind {
                        Kind::Punct('{') => {
                            self.skip_balanced('{', '}');
                            break;
                        }
                        Kind::Punct(';') => {
                            self.i += 1;
                            break;
                        }
                        _ => self.i += 1,
                    }
                }
                None
            }
            Some('=') => {
                let field = self.declaration_field(decl, anns, mods, description);
                self.skip_to_member_end();
                field
            }
            Some(',') => {
                // Multi-declarator field: keep the first.
                let field = self.declaration_field(decl, anns, mods, description);
                self.skip_to_member_end();
                field
            }
            Some(';') => {
                self.i += 1;
                self.declaration_field(decl, anns, mods, description)
            }
            _ => None,
        }
    }

    fn declaration_field(
        &self,
        decl: &[Token],
        anns: &[Annotation],
        mods: &Modifiers,
        description: Option<String>,
    ) -> Option<Field> {
        let mut tokens = decl;
        // Trim array brackets written after the name: `String names[]`.
        let mut array_suffix = 0usize;
        while tokens.len() >= 2
            && matches!(tokens[tokens.len() - 1].kind, Kind::Punct(']'))
        {
            let mut open = None;
            for i in (0..tokens.len()).rev() {
                if matches!(tokens[i].kind, Kind::Punct('[')) {
                    open = Some(i);
                    break;
                }
            }
            let Some(open) = open else { break };
            if tokens[open + 1..tokens.len() - 1].iter().any(|t| matches!(t.kind, Kind::Ident(_))) {
                break;
            }
            array_suffix += 1;
            tokens = &tokens[..open];
        }

        // The field name is the last identifier; everything before is its type.
        let name_index = tokens.iter().rposition(|t| matches!(t.kind, Kind::Ident(_)))?;
        let Kind::Ident(name) = tokens[name_index].kind.clone() else { return None };
        if is_modifier(&name) || name == "final" || name == "val" || name == "var" {
            return None;
        }
        let type_tokens = &tokens[..name_index];
        if type_tokens.is_empty() {
            return None;
        }
        let mut ty = parse_type(type_tokens);
        for _ in 0..array_suffix {
            ty = TypeRef::Array(Box::new(ty));
        }

        let json_name = anns
            .iter()
            .find(|a| a.name == "JsonProperty")
            .and_then(|a| a.value.clone())
            .unwrap_or_else(|| name.clone());
        let ignored = anns.iter().any(|a| a.name == "JsonIgnore" && a.flag != Some(false));

        Some(Field {
            name,
            ty,
            json_name,
            ignored,
            is_static: mods.is_static,
            is_transient: mods.is_transient,
            description,
        })
    }

    fn skip_angle_params(&mut self) {
        if matches!(self.peek(), Some(Kind::Punct('<'))) {
            self.skip_balanced('<', '>');
        }
    }

    fn skip_named_object(&mut self) {
        while self.i < self.tokens.len() {
            match &self.tokens[self.i].kind {
                Kind::Punct('{') => {
                    self.skip_balanced('{', '}');
                    return;
                }
                Kind::Punct(';') => {
                    self.i += 1;
                    return;
                }
                _ => self.i += 1,
            }
        }
    }

    fn skip_kotlin_member(&mut self) {
        let start_line = self.tokens.get(self.i).map(|t| t.line).unwrap_or(0);
        let mut depth = 0i32;
        while self.i < self.tokens.len() {
            let token = &self.tokens[self.i];
            if depth <= 0 && token.line > start_line {
                return;
            }
            match &token.kind {
                Kind::Punct('(') | Kind::Punct('<') => {
                    depth += 1;
                    self.i += 1;
                }
                Kind::Punct(')') | Kind::Punct('>') => {
                    depth -= 1;
                    self.i += 1;
                }
                Kind::Punct('=') if depth <= 0 => {
                    self.skip_kotlin_line();
                    return;
                }
                Kind::Punct('{') if depth <= 0 => {
                    self.skip_balanced('{', '}');
                    return;
                }
                Kind::Punct(';') if depth <= 0 => {
                    self.i += 1;
                    return;
                }
                _ => self.i += 1,
            }
        }
    }

    fn skip_to_member_end(&mut self) {
        let mut depth = 0i32;
        while self.i < self.tokens.len() {
            match &self.tokens[self.i].kind {
                Kind::Punct('(') | Kind::Punct('[') | Kind::Punct('{') => depth += 1,
                Kind::Punct(')') | Kind::Punct(']') | Kind::Punct('}') => {
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                }
                Kind::Punct(';') if depth == 0 => {
                    self.i += 1;
                    return;
                }
                _ => {}
            }
            self.i += 1;
        }
    }

    fn skip_balanced(&mut self, open: char, close: char) {
        let mut depth = 0i32;
        while self.i < self.tokens.len() {
            if let Kind::Punct(c) = self.tokens[self.i].kind {
                if c == open {
                    depth += 1;
                } else if c == close {
                    depth -= 1;
                    if depth == 0 {
                        self.i += 1;
                        return;
                    }
                }
            }
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<&Kind> {
        self.tokens.get(self.i).map(|t| &t.kind)
    }

    /// The first identifier after the current token, if the next tokens are
    /// `Name` or `Name<…>`; used for `extends Foo`.
    fn next_ident(&self) -> Option<String> {
        match self.tokens.get(self.i + 1).map(|t| &t.kind) {
            Some(Kind::Ident(name)) if !is_modifier(name) && !is_type_keyword(name) => {
                Some(name.clone())
            }
            _ => None,
        }
    }

    fn peek_ident(&self) -> Option<&str> {
        match self.tokens.get(self.i).map(|t| &t.kind) {
            Some(Kind::Ident(word)) => Some(word),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Modifiers {
    is_static: bool,
    is_transient: bool,
}

impl Modifiers {
    fn set(&mut self, word: &str) {
        match word {
            "static" => self.is_static = true,
            "transient" => self.is_transient = true,
            _ => {}
        }
    }
}

/// A leading `/** … */` comment in a declaration slice, and the index after it.
fn leading_doc(tokens: &[Token]) -> (Option<String>, usize) {
    let mut idx = 0usize;
    let mut doc = None;
    while let Some(Token { kind: Kind::Doc(text), .. }) = tokens.get(idx) {
        doc = Some(text.clone());
        idx += 1;
    }
    (doc, idx)
}

fn annotation_in(tokens: &[Token], at: usize) -> (Option<Annotation>, usize) {
    if !matches!(tokens.get(at).map(|t| &t.kind), Some(Kind::Punct('@'))) {
        return (None, at);
    }
    let mut i = at + 1;
    if let (Some(Kind::Ident(_)), Some(Token { kind: Kind::Punct(':'), .. })) =
        (tokens.get(i).map(|t| &t.kind), tokens.get(i + 1))
    {
        i += 2;
    }
    let Some(Kind::Ident(name)) = tokens.get(i).map(|t| t.kind.clone()) else {
        return (None, at + 1);
    };
    i += 1;
    let mut value = None;
    let mut flag = None;
    if matches!(tokens.get(i).map(|t| &t.kind), Some(Kind::Punct('('))) {
        let mut depth = 0i32;
        i += 1;
        let start = i;
        while i < tokens.len() {
            match &tokens[i].kind {
                Kind::Punct('(') => depth += 1,
                Kind::Punct(')') if depth == 0 => break,
                Kind::Punct(')') => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        let args = &tokens[start..i.min(tokens.len())];
        value = args.iter().find_map(|t| match &t.kind {
            Kind::Str(s) => Some(s.clone()),
            _ => None,
        });
        flag = args.iter().find_map(|t| match &t.kind {
            Kind::Ident(w) if w == "true" => Some(true),
            Kind::Ident(w) if w == "false" => Some(false),
            _ => None,
        });
        if i < tokens.len() {
            i += 1;
        }
    }
    (Some(Annotation { name, value, flag }), i)
}

fn parse_type(tokens: &[Token]) -> TypeRef {
    let mut tokens = tokens;
    // Strip modifiers and `final` that may precede a type.
    while let Some(Token { kind: Kind::Ident(word), .. }) = tokens.first() {
        if is_modifier(word) || word == "final" || word == "val" || word == "var" {
            tokens = &tokens[1..];
        } else {
            break;
        }
    }
    if tokens.is_empty() {
        return TypeRef::Unknown("Object".into());
    }
    // Kotlin nullable suffix.
    if matches!(tokens.last().map(|t| &t.kind), Some(Kind::Punct('?'))) {
        return TypeRef::Nullable(Box::new(parse_type(&tokens[..tokens.len() - 1])));
    }
    // Array suffix `Foo[]`.
    if tokens.len() >= 2 && matches!(tokens[tokens.len() - 1].kind, Kind::Punct(']')) {
        return TypeRef::Array(Box::new(parse_type(&tokens[..tokens.len() - 2])));
    }

    let (base, generics) = split_generics(tokens);
    let simple = base
        .iter()
        .rev()
        .find_map(|t| match &t.kind {
            Kind::Ident(word) if !is_modifier(word) => Some(word.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "Object".into());

    match simple.as_str() {
        "boolean" | "Boolean" => TypeRef::Bool,
        "char" | "Character" => TypeRef::Char,
        "byte" | "Byte" => TypeRef::Byte,
        "short" | "Short" => TypeRef::Short,
        "int" | "Integer" => TypeRef::Int,
        "long" | "Long" => TypeRef::Long,
        "float" | "Float" => TypeRef::Float,
        "double" | "Double" => TypeRef::Double,
        "BigDecimal" | "BigInteger" | "Number" => TypeRef::Decimal,
        "String" | "CharSequence" | "StringBuilder" | "StringBuffer" => TypeRef::String,
        "UUID" => TypeRef::Uuid,
        "Date" | "Timestamp" | "OffsetDateTime" | "ZonedDateTime" => TypeRef::Date,
        "LocalDate" => TypeRef::LocalDate,
        "LocalTime" => TypeRef::LocalTime,
        "LocalDateTime" => TypeRef::LocalDateTime,
        "Instant" => TypeRef::Instant,
        "Duration" | "Period" => TypeRef::Duration,
        "List" | "ArrayList" | "LinkedList" | "Collection" | "Iterable" | "MutableList" => {
            TypeRef::List(Box::new(first_generic(generics)))
        }
        "Set" | "HashSet" | "LinkedHashSet" | "SortedSet" | "TreeSet" | "MutableSet" => {
            TypeRef::Set(Box::new(first_generic(generics)))
        }
        "Map" | "HashMap" | "LinkedHashMap" | "SortedMap" | "TreeMap" | "MutableMap" => {
            let parts = generics.map(|g| split_top(g, ',')).unwrap_or_default();
            let key = parts.first().map(|p| parse_type(p)).unwrap_or_else(|| TypeRef::String);
            let value = parts.get(1).map(|p| parse_type(p)).unwrap_or_else(|| TypeRef::Unknown("Object".into()));
            TypeRef::Map(Box::new(key), Box::new(value))
        }
        "Array" => TypeRef::Array(Box::new(first_generic(generics))),
        "Optional" => TypeRef::Optional(Box::new(first_generic(generics))),
        "Object" | "Any" => TypeRef::Unknown("Object".into()),
        "T" | "E" | "K" | "V" | "?" => TypeRef::Unknown("Object".into()),
        other => TypeRef::Class(other.to_string()),
    }
}

fn first_generic(generics: Option<&[Token]>) -> TypeRef {
    generics
        .and_then(|g| split_top(g, ',').into_iter().next())
        .map(|part| parse_type(&part))
        .unwrap_or_else(|| TypeRef::Unknown("Object".into()))
}

/// Splits `java.util.List<Foo>` into the tokens before `<` and the tokens
/// inside the angle brackets.
fn split_generics(tokens: &[Token]) -> (&[Token], Option<&[Token]>) {
    let mut depth = 0i32;
    let mut open = None;
    for (i, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Punct('<') => {
                if depth == 0 {
                    open = Some(i);
                }
                depth += 1;
            }
            Kind::Punct('>') => depth -= 1,
            _ => {}
        }
    }
    match open {
        Some(open) if tokens.len() > open + 1 && matches!(tokens[tokens.len() - 1].kind, Kind::Punct('>')) => {
            (&tokens[..open], Some(&tokens[open + 1..tokens.len() - 1]))
        }
        _ => (tokens, None),
    }
}

fn split_top(tokens: &[Token], separator: char) -> Vec<Vec<Token>> {
    let mut parts = Vec::new();
    let mut current = Vec::new();
    let mut depth = 0i32;
    for token in tokens {
        match &token.kind {
            Kind::Punct('(') | Kind::Punct('[') | Kind::Punct('{') | Kind::Punct('<') => depth += 1,
            Kind::Punct(')') | Kind::Punct(']') | Kind::Punct('}') | Kind::Punct('>') => depth -= 1,
            Kind::Punct(c) if *c == separator && depth <= 0 => {
                parts.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(token.clone());
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn dedupe_fields(fields: &mut Vec<Field>) {
    let mut seen = std::collections::HashSet::new();
    fields.retain(|field| seen.insert(field.name.clone()));
    fields.retain(|field| {
        !field.name.starts_with('$')
            && field.name != "serialVersionUID"
            && field.name != "Companion"
    });
}

/// True when the token at `i` continues a Kotlin class header (`: Super`,
/// a comma in a supertype list, type parameters) rather than starting a new
/// declaration.
fn continues_header(tokens: &[Token], i: usize) -> bool {
    matches!(
        i.checked_sub(1).and_then(|p| tokens.get(p)).map(|t| &t.kind),
        Some(Kind::Punct(':'))
            | Some(Kind::Punct(','))
            | Some(Kind::Punct('<'))
            | Some(Kind::Punct('('))
            | Some(Kind::Punct('.'))
    )
}

fn is_type_keyword(word: &str) -> bool {
    matches!(word, "class" | "interface" | "enum" | "record" | "object")
}

fn is_modifier(word: &str) -> bool {
    matches!(
        word,
        "public"
            | "private"
            | "protected"
            | "static"
            | "final"
            | "transient"
            | "volatile"
            | "abstract"
            | "synchronized"
            | "native"
            | "default"
            | "strictfp"
            | "sealed"
            | "non-sealed"
            | "open"
            | "override"
            | "lateinit"
            | "const"
            | "internal"
            | "inline"
            | "value"
            | "data"
            | "companion"
    )
}
