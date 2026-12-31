//! The reference of the machine file: every table and key a file may hold, with the comment each
//! has in the code it is read into.

use crate::{DeviceEntry, Families, File, FunctionBlock, FunctionBlockTypes, Signal};
use schemars::{Schema, schema_for};
use serde_json::Value;
use std::fmt::Write;

/// The reference as Markdown, for a server with these device models and function block types.
pub fn reference(families: &Families, types: &FunctionBlockTypes) -> String {
    let mut text = "# The machine file\n".to_owned();
    let mut section = |title: &str, schema: &Schema| {
        let shape = Shape { root: schema.as_value() };
        write!(text, "\n{title}\n{}", shape.section()).expect("a string takes every text");
    };
    section("## The file", &schema_for!(File));
    section("## `[[device]]`", &schema_for!(DeviceEntry));
    let models_and_keys = families.families.iter().map(|family| {
        let models = family.models().iter().map(|model| format!("`{model}`")).collect::<Vec<_>>().join(", ");
        (models, family.keys())
    });
    let models_and_keys: Vec<(String, [Schema; 2])> = models_and_keys.collect();
    for (models, [of_the_device, _]) in &models_and_keys {
        section(&format!("### Of the model {models}"), of_the_device);
    }
    section("## `[signal.<name>]`", &schema_for!(Signal));
    for (models, [_, of_a_signal]) in &models_and_keys {
        section(&format!("### On a device of the model {models}"), of_a_signal);
    }
    section("## `[function.<name>]`", &schema_for!(FunctionBlock));
    for block_type in &types.types {
        section(&format!("### `type = \"{}\"`", block_type.name), &block_type.keys);
    }
    text
}

/// A schema and the definitions its references lead to.
struct Shape<'a> {
    root: &'a Value,
}

impl<'a> Shape<'a> {
    fn section(&self) -> String {
        let mut text = String::new();
        if let Some(comment) = comment(self.root) {
            text += &format!("\n{comment}\n\n");
        }
        self.keys("", self.root, &mut text);
        text
    }

    /// What a schema stands for: the definition it refers to, and what an optional one holds.
    fn resolved(&self, schema: &'a Value) -> &'a Value {
        if let Some(path) = schema["$ref"].as_str() {
            return self.root.pointer(path.trim_start_matches('#')).expect("a definition of the schema");
        }
        let one_of = schema["anyOf"].as_array().map(Vec::as_slice);
        match one_of {
            Some([value, null]) if null["type"] == "null" => self.resolved(value),
            _ => schema,
        }
    }

    /// A line for each key of a table, the keys of a table in it with their path.
    fn keys(&self, path: &str, table: &'a Value, text: &mut String) {
        let required = |key: &str| table["required"].as_array().is_some_and(|keys| keys.iter().any(|of| of == key));
        for (key, schema) in table["properties"].as_object().into_iter().flatten() {
            let of = self.resolved(schema);
            let presence = match &schema["default"] {
                _ if required(key) => ", required".to_owned(),
                Value::Null => String::new(),
                default => format!(", {default} where it is left out"),
            };
            let said = comment(schema).or_else(|| comment(of)).unwrap_or_default();
            let path = format!("{path}{key}");
            let value = match self.is_told_by_its_own_keys(of) {
                true => "table".to_owned(),
                false if has_told_choices(of) => "one of these".to_owned(),
                false => format!("`{}`", self.written(of)),
            };
            *text += format!("- `{path}`: {value}{presence}. {said}").trim_end();
            text.push('\n');
            self.choices(of, text);
            self.keys(&format!("{path}."), of, text);
            self.keys(&format!("{path}.<name>."), self.resolved(&of["additionalProperties"]), text);
        }
    }

    /// Whether a value is a table whose keys get a line each.
    fn is_told_by_its_own_keys(&self, schema: &'a Value) -> bool {
        schema["properties"].is_object() || self.resolved(&schema["additionalProperties"])["properties"].is_object()
    }

    /// What each choice of an enum means, where the code says it.
    fn choices(&self, schema: &'a Value, text: &mut String) {
        for choice in schema["oneOf"].as_array().into_iter().flatten() {
            if let Some(comment) = comment(choice) {
                *text += &format!("  - `{}`: {comment}\n", self.written(choice));
            }
        }
    }

    /// How a value is written in the file.
    fn written(&self, schema: &'a Value) -> String {
        let schema = self.resolved(schema);
        let all = |of: &'a [Value]| of.iter().map(|one| self.written(one)).collect::<Vec<_>>().join(" | ");
        if let Some(constant) = schema.get("const") {
            return constant.to_string();
        }
        if let Some(values) = schema["enum"].as_array() {
            return values.iter().map(Value::to_string).collect::<Vec<_>>().join(" | ");
        }
        if let Some(choices) = schema["oneOf"].as_array().or(schema["anyOf"].as_array()) {
            return all(choices);
        }
        let named = match &schema["type"] {
            Value::Array(or_null) => &or_null[0],
            named => named,
        };
        match named.as_str() {
            Some("array") => format!("[{}, ...]", self.written(&schema["items"])),
            Some("object") => match schema["properties"].as_object() {
                Some(keys) => {
                    let keys = keys.iter().map(|(key, value)| format!("{key} = {}", self.written(value)));
                    format!("{{ {} }}", keys.collect::<Vec<_>>().join(", "))
                }
                None => format!("{{ <name> = {} }}", self.written(&schema["additionalProperties"])),
            },
            Some("integer") => "whole number".to_owned(),
            Some("boolean") => "true | false".to_owned(),
            Some("string") => "\"text\"".to_owned(),
            other => other.unwrap_or("value").to_owned(),
        }
    }
}

fn has_told_choices(schema: &Value) -> bool {
    schema["oneOf"].as_array().into_iter().flatten().any(|choice| comment(choice).is_some())
}

/// The comment of a type or a field on one line, each link to code as the name it shows.
fn comment(schema: &Value) -> Option<String> {
    let said = schema["description"].as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut text = String::new();
    let mut rest = said.as_str();
    while let Some((before, link)) = rest.split_once("[`") {
        let Some((name, after)) = link.split_once("`]") else { break };
        text += &format!("{before}`{}`", name.rsplit("::").next().unwrap_or(name));
        rest = after.strip_prefix('(').and_then(|target| target.split_once(')')).map_or(after, |(_, after)| after);
    }
    Some(text + rest)
}

/// The keys of `table` that none of these types has, each as a problem that lists the ones there are.
pub(crate) fn unknown_keys<'a>(table: &'a toml::Table, types: [&'a Schema; 2]) -> Vec<String> {
    let keys = |schema: &'a Schema| schema.get("properties").and_then(Value::as_object).into_iter().flatten();
    let known: Vec<&str> = types.into_iter().flat_map(keys).map(|(key, _)| key.as_str()).collect();
    let unknown = table.keys().filter(|key| !known.contains(&key.as_str()));
    unknown.map(|key| format!("unknown key `{key}`; there are {}", known.join(", "))).collect()
}
