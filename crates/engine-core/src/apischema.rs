//! Machine-readable command parameter schemas (`L0`, zero GUI, `#![forbid(unsafe_code)]`).
//!
//! Ported & adapted cleanly from `storytold/vectorcraft`'s `apischema` crate (`MIT OR Apache-2.0`)
//! to validate command inputs, inject omitted defaults, and emit JSON Schema 2020-12 descriptors.

use serde_json::{Map, Value, json};

/// JSON Schema dialect advertised by [`ParamSchema::to_json`].
pub const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// Maximum object/array nesting depth permitted when validating parameter payloads.
pub const MAX_DEPTH: usize = 16;

/// Inclusive numeric bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bound {
    Inclusive(f64),
    Exclusive(f64),
}

/// Supported parameter value types.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Type {
    Number { min: Option<Bound>, max: Option<Bound>, unit: Option<&'static str> },
    Integer { min: Option<i64>, max: Option<i64> },
    Boolean,
    String,
    Enum(&'static [&'static str]),
    Object(&'static [Param]),
    Array(&'static Type),
}

impl Type {
    pub const NUMBER: Self = Self::Number { min: None, max: None, unit: None };
}

/// Default behavior when an optional parameter is omitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Omitted {
    Nothing,
    Value(&'static str),
    Note(&'static str),
}

/// Coarse side-effect classification for documentation & scheduling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writes {
    Nothing,
    Session,
    Preferences,
    Document,
}

impl Writes {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nothing => "nothing",
            Self::Session => "session",
            Self::Preferences => "preferences",
            Self::Document => "document",
        }
    }
}

/// Typed declaration for one command parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Param {
    pub name: &'static str,
    pub ty: Type,
    pub required: bool,
    pub omitted: Omitted,
    pub doc: &'static str,
}

impl Param {
    pub const fn new(name: &'static str, ty: Type) -> Self {
        Self { name, ty, required: true, omitted: Omitted::Nothing, doc: "" }
    }

    pub const fn optional(self) -> Self {
        Self { required: false, ..self }
    }

    pub const fn defaults_to(self, json: &'static str) -> Self {
        Self { required: false, omitted: Omitted::Value(json), ..self }
    }

    pub const fn doc(self, doc: &'static str) -> Self {
        Self { doc, ..self }
    }
}

/// Full typed schema for a registered command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamSchema {
    pub params: &'static [Param],
    pub summary: &'static str,
    pub writes: Writes,
}

impl ParamSchema {
    pub const fn new(params: &'static [Param], summary: &'static str) -> Self {
        Self { params, summary, writes: Writes::Session }
    }

    pub const fn writes(self, writes: Writes) -> Self {
        Self { writes, ..self }
    }

    /// Validates `params` and fills defaults for any omitted optional fields (`Value::Null` counts as `{}`).
    pub fn validate(&self, params: &Value) -> Result<Value, String> {
        let mut out = match params {
            Value::Null => Map::new(),
            Value::Object(map) => map.clone(),
            _ => return Err("parameters must be a JSON object or null".to_string()),
        };
        validate_object(self.params, &mut out, 0)?;
        Ok(Value::Object(out))
    }

    /// Exports a JSON Schema 2020-12 object matching [`Self::validate`].
    pub fn to_json(&self) -> Value {
        let mut obj = object_to_json(self.params);
        if !self.params.iter().any(|p| p.required) {
            obj.insert("type".to_string(), json!(["object", "null"]));
        }
        obj.insert("$schema".to_string(), Value::String(DIALECT.to_string()));
        if !self.summary.is_empty() {
            obj.insert("description".to_string(), Value::String(self.summary.to_string()));
        }
        obj.insert("x-writes".to_string(), Value::String(self.writes.as_str().to_string()));
        Value::Object(obj)
    }
}

fn validate_object(specs: &[Param], map: &mut Map<String, Value>, depth: usize) -> Result<(), String> {
    if depth >= MAX_DEPTH {
        return Err(format!("schema nesting exceeded MAX_DEPTH ({MAX_DEPTH})"));
    }
    for key in map.keys() {
        if !specs.iter().any(|p| p.name == key) {
            return Err(format!("unknown parameter `{key}`"));
        }
    }
    for spec in specs {
        match map.get_mut(spec.name) {
            Some(val) => validate_value(spec.name, spec.ty, val, depth + 1)?,
            None => apply_omitted(spec, map)?,
        }
    }
    Ok(())
}

fn apply_omitted(spec: &Param, map: &mut Map<String, Value>) -> Result<(), String> {
    if spec.required {
        return Err(format!("missing required parameter `{}`", spec.name));
    }
    if let Omitted::Value(raw) = spec.omitted {
        let parsed: Value =
            serde_json::from_str(raw).map_err(|e| format!("invalid default JSON for `{}`: {e}", spec.name))?;
        map.insert(spec.name.to_string(), parsed);
    }
    Ok(())
}

fn validate_value(path: &str, ty: Type, val: &mut Value, depth: usize) -> Result<(), String> {
    if depth >= MAX_DEPTH {
        return Err(format!("nesting exceeded MAX_DEPTH at `{path}`"));
    }
    match ty {
        Type::Number { min, max, .. } => validate_number(path, val, min, max),
        Type::Integer { min, max } => validate_integer(path, val, min, max),
        Type::Boolean => check_type(val.is_boolean(), path, "boolean"),
        Type::String => check_type(val.is_string(), path, "string"),
        Type::Enum(variants) => validate_enum(path, val, variants),
        Type::Object(sub) => {
            let Some(obj) = val.as_object_mut() else {
                return Err(format!("parameter `{path}` must be an object"));
            };
            validate_object(sub, obj, depth + 1)
        }
        Type::Array(elem_ty) => {
            let Some(arr) = val.as_array_mut() else {
                return Err(format!("parameter `{path}` must be an array"));
            };
            for (idx, item) in arr.iter_mut().enumerate() {
                validate_value(&format!("{path}[{idx}]"), *elem_ty, item, depth + 1)?;
            }
            Ok(())
        }
    }
}

fn check_type(ok: bool, path: &str, expected: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(format!("parameter `{path}` must be a {expected}")) }
}

fn validate_number(path: &str, val: &Value, min: Option<Bound>, max: Option<Bound>) -> Result<(), String> {
    let Some(n) = val.as_f64() else {
        return Err(format!("parameter `{path}` must be a number"));
    };
    if !n.is_finite() {
        return Err(format!("parameter `{path}` must be finite"));
    }
    if let Some(bound) = min {
        let fail = match bound {
            Bound::Inclusive(m) => n < m,
            Bound::Exclusive(m) => n <= m,
        };
        if fail {
            return Err(format!("parameter `{path}` ({n}) is below minimum"));
        }
    }
    if let Some(bound) = max {
        let fail = match bound {
            Bound::Inclusive(m) => n > m,
            Bound::Exclusive(m) => n >= m,
        };
        if fail {
            return Err(format!("parameter `{path}` ({n}) exceeds maximum"));
        }
    }
    Ok(())
}

fn validate_integer(path: &str, val: &Value, min: Option<i64>, max: Option<i64>) -> Result<(), String> {
    let Some(n) = val.as_i64() else {
        return Err(format!("parameter `{path}` must be an integer"));
    };
    if min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
        return Err(format!("parameter `{path}` ({n}) is out of range"));
    }
    Ok(())
}

fn validate_enum(path: &str, val: &Value, variants: &[&str]) -> Result<(), String> {
    let Some(s) = val.as_str() else {
        return Err(format!("parameter `{path}` must be a string enum"));
    };
    if variants.contains(&s) { Ok(()) } else { Err(format!("parameter `{path}` `{s}` is not one of {:?}", variants)) }
}

fn object_to_json(specs: &[Param]) -> Map<String, Value> {
    let mut props = Map::new();
    let mut required = Vec::new();
    for spec in specs {
        let mut field = type_to_json(spec.ty);
        if !spec.doc.is_empty()
            && let Some(m) = field.as_object_mut()
        {
            m.insert("description".to_string(), Value::String(spec.doc.to_string()));
        }
        if let Omitted::Value(raw) = spec.omitted
            && let Ok(parsed) = serde_json::from_str::<Value>(raw)
            && let Some(m) = field.as_object_mut()
        {
            m.insert("default".to_string(), parsed);
        }
        props.insert(spec.name.to_string(), field);
        if spec.required {
            required.push(Value::String(spec.name.to_string()));
        }
    }
    let mut obj = Map::new();
    obj.insert("type".to_string(), Value::String("object".to_string()));
    obj.insert("additionalProperties".to_string(), Value::Bool(false));
    obj.insert("properties".to_string(), Value::Object(props));
    if !required.is_empty() {
        obj.insert("required".to_string(), Value::Array(required));
    }
    obj
}

fn type_to_json(ty: Type) -> Value {
    match ty {
        Type::Number { min, max, unit } => {
            let mut m = Map::new();
            m.insert("type".to_string(), json!("number"));
            if let Some(u) = unit {
                m.insert("x-unit".to_string(), json!(u));
            }
            if let Some(Bound::Inclusive(v)) = min {
                m.insert("minimum".to_string(), json!(v));
            }
            if let Some(Bound::Exclusive(v)) = min {
                m.insert("exclusiveMinimum".to_string(), json!(v));
            }
            if let Some(Bound::Inclusive(v)) = max {
                m.insert("maximum".to_string(), json!(v));
            }
            if let Some(Bound::Exclusive(v)) = max {
                m.insert("exclusiveMaximum".to_string(), json!(v));
            }
            Value::Object(m)
        }
        Type::Integer { min, max } => {
            let mut m = Map::new();
            m.insert("type".to_string(), json!("integer"));
            if let Some(v) = min {
                m.insert("minimum".to_string(), json!(v));
            }
            if let Some(v) = max {
                m.insert("maximum".to_string(), json!(v));
            }
            Value::Object(m)
        }
        Type::Boolean => json!({ "type": "boolean" }),
        Type::String => json!({ "type": "string" }),
        Type::Enum(variants) => json!({ "type": "string", "enum": variants }),
        Type::Object(sub) => Value::Object(object_to_json(sub)),
        Type::Array(elem) => json!({ "type": "array", "items": type_to_json(*elem) }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_SCHEMA: ParamSchema = ParamSchema::new(
        &[
            Param::new("width", Type::Integer { min: Some(1), max: Some(32768) }),
            Param::new("height", Type::Integer { min: Some(1), max: Some(32768) }),
            Param::new("mode", Type::Enum(&["rgb", "cmyk", "grayscale"])).defaults_to(r#""rgb""#),
        ],
        "Create a new canvas document",
    );

    #[test]
    fn validates_bounds_fills_defaults_and_exports_json_schema() {
        let valid = TEST_SCHEMA.validate(&json!({ "width": 1920, "height": 1080 }));
        assert_eq!(valid, Ok(json!({ "width": 1920, "height": 1080, "mode": "rgb" })));

        assert!(TEST_SCHEMA.validate(&json!({ "width": 0, "height": 100 })).is_err());
        assert!(TEST_SCHEMA.validate(&json!({ "width": 100, "height": 100, "extra": 1 })).is_err());

        let js = TEST_SCHEMA.to_json();
        assert_eq!(js["$schema"], DIALECT);
        assert_eq!(js["properties"]["mode"]["default"], "rgb");
    }
}
