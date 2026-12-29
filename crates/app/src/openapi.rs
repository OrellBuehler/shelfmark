use std::collections::BTreeSet;

use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Serialize;
use serde_json::{Map, Value, json};

const SCHEMAS: &str = "/components/schemas";
const INPUTS: &str = "/components/inputs";

pub struct Spec {
    taken: SchemaGenerator,
    given: SchemaGenerator,
    requests: Map<String, Value>,
    paths: Map<String, Value>,
}

pub struct Route<'a> {
    spec: &'a mut Spec,
    method: &'static str,
    path: String,
}

#[derive(Serialize, JsonSchema)]
#[schemars(transform = later(["reason"]))]
struct Refusal {
    error: String,
    reason: Option<String>,
}

#[derive(Default)]
pub(crate) struct Body {
    properties: Map<String, Value>,
    required: Vec<String>,
}

impl Body {
    pub(crate) fn field(mut self, key: &str, schema: Value, required: bool) -> Self {
        self.properties.insert(key.to_string(), schema);
        if required {
            self.required.push(key.to_string());
        }
        self
    }
}

pub fn later<const N: usize>(names: [&'static str; N]) -> impl Fn(&mut Schema) {
    move |schema| {
        let required = schema.get_mut("required").and_then(Value::as_array_mut);
        if let Some(required) = required {
            required.retain(|name| !names.iter().any(|later| name == later));
        }
    }
}

fn settings(definitions: &'static str) -> SchemaSettings {
    SchemaSettings::draft2020_12().with(|s| {
        s.definitions_path = definitions.into();
        s.meta_schema = None;
    })
}

impl Default for Spec {
    fn default() -> Self {
        Spec {
            taken: settings(INPUTS).for_deserialize().into_generator(),
            given: settings(SCHEMAS).for_serialize().into_generator(),
            requests: Map::new(),
            paths: Map::new(),
        }
    }
}

impl Spec {
    pub(crate) fn taken<T: JsonSchema>(&mut self) -> Value {
        self.taken.subschema_for::<T>().to_value()
    }

    pub(crate) fn given<T: JsonSchema>(&mut self) -> Value {
        self.given.subschema_for::<T>().to_value()
    }

    pub fn route(&mut self, method: &'static str, path: &str, id: &str) -> Route<'_> {
        let route = Route {
            spec: self,
            method,
            path: path.to_string(),
        };
        let methods = route.spec.paths.entry(path).or_insert_with(|| json!({}));
        methods[method] = json!({ "operationId": id, "tags": ["Shelfmark"] });
        route
    }

    pub fn finish(mut self) -> Value {
        let mut schemas = self.given.take_definitions(true);
        let inputs = self.taken.take_definitions(true);
        let mut own: BTreeSet<&String> = BTreeSet::new();
        loop {
            let found = inputs.iter().filter(|(name, input)| {
                !own.contains(name)
                    && schemas.get(*name).is_some_and(|output| {
                        let mut same = (*input).clone();
                        refer(&mut same, &BTreeSet::new());
                        same != *output || mentions(input, &own)
                    })
            });
            let found: Vec<&String> = found.map(|(name, _)| name).collect();
            if found.is_empty() {
                break;
            }
            own.extend(found);
        }
        let mut paths = Value::Object(self.paths);
        refer(&mut paths, &own);
        for (name, input) in &inputs {
            let mut input = input.clone();
            refer(&mut input, &own);
            schemas.insert(renamed(name, &own), input);
        }
        for (name, mut request) in self.requests {
            refer(&mut request, &own);
            let taken = schemas.insert(name, request);
            assert!(taken.is_none(), "a request is named like another schema");
        }
        let mut schemas = Value::Object(schemas);
        simplify(&mut schemas);
        simplify(&mut paths);
        json!({
            "openapi": "3.1.0",
            "info": { "title": "Shelfmark", "version": "1" },
            "paths": paths,
            "components": { "schemas": schemas },
        })
    }
}

fn renamed(name: &String, own: &BTreeSet<&String>) -> String {
    if own.contains(name) {
        format!("{name}Input")
    } else {
        name.clone()
    }
}

fn each(value: &mut Value, visit: &mut impl FnMut(&mut Map<String, Value>)) {
    match value {
        Value::Object(map) => {
            map.values_mut().for_each(|value| each(value, visit));
            visit(map);
        }
        Value::Array(list) => list.iter_mut().for_each(|value| each(value, visit)),
        _ => {}
    }
}

fn input(map: &Map<String, Value>) -> Option<&str> {
    map.get("$ref")?
        .as_str()?
        .strip_prefix(&format!("#{INPUTS}/"))
}

fn mentions(value: &Value, own: &BTreeSet<&String>) -> bool {
    match value {
        Value::Object(map) => {
            input(map).is_some_and(|name| own.iter().any(|known| *known == name))
                || map.values().any(|value| mentions(value, own))
        }
        Value::Array(list) => list.iter().any(|value| mentions(value, own)),
        _ => false,
    }
}

fn refer(value: &mut Value, own: &BTreeSet<&String>) {
    each(value, &mut |map| {
        if let Some(name) = input(map) {
            let name = renamed(&name.to_string(), own);
            map.insert("$ref".into(), json!(format!("#{SCHEMAS}/{name}")));
        }
    });
}

fn simplify(value: &mut Value) {
    each(value, &mut |map| {
        let wider = match map.get("format").and_then(Value::as_str) {
            Some("uint8" | "int8" | "uint16" | "int16") => Some("int32"),
            Some("uint32" | "uint64" | "uint" | "int") => Some("int64"),
            _ => None,
        };
        if let Some(wider) = wider {
            map.insert("format".into(), json!(wider));
        }
        for (key, value) in map.iter_mut() {
            if *value == json!(true) && !matches!(key.as_str(), "required" | "default") {
                *value = json!({});
            }
        }
        if let Some(Value::Object(keys)) = map.remove("patternProperties")
            && let Some(value) = keys.into_values().next()
        {
            map.insert("additionalProperties".into(), value);
        }
        if let Some(merged) = map.get("oneOf").and_then(merged) {
            map.remove("oneOf");
            map.extend(merged);
        }
    });
}

fn merged(variants: &Value) -> Option<Map<String, Value>> {
    let variants: Vec<(&Map<String, Value>, Vec<&Value>)> = variants
        .as_array()?
        .iter()
        .map(|variant| {
            let required = variant.get("required")?.as_array()?.iter().collect();
            Some((variant.get("properties")?.as_object()?, required))
        })
        .collect::<Option<_>>()?;
    let (first, _) = variants.first()?;
    let tag = first
        .iter()
        .find(|(_, schema)| schema.get("const").is_some())?
        .0;
    let names = variants
        .iter()
        .map(|(properties, _)| properties.get(tag)?.get("const"))
        .collect::<Option<Vec<_>>>()?;
    let mut properties = Map::new();
    for (variant, _) in &variants {
        for (name, schema) in *variant {
            properties
                .entry(name.as_str())
                .or_insert_with(|| schema.clone());
        }
    }
    properties.insert(tag.clone(), json!({ "type": "string", "enum": names }));
    let required: Vec<&Value> = variants[0]
        .1
        .iter()
        .copied()
        .filter(|name| variants.iter().all(|(_, required)| required.contains(name)))
        .collect();
    let merged = json!({ "type": "object", "properties": properties, "required": required });
    match merged {
        Value::Object(merged) => Some(merged),
        _ => None,
    }
}

impl Route<'_> {
    fn set(self, key: &str, value: Value) -> Self {
        self.spec.paths[&self.path][self.method][key] = value;
        self
    }

    fn parameter(self, place: &str, name: &str, schema: Value, required: bool) -> Self {
        let operation = &mut self.spec.paths[&self.path][self.method];
        let mut parameters = operation["parameters"].take();
        let known = match &mut parameters {
            Value::Array(list) => std::mem::take(list),
            _ => Vec::new(),
        };
        let own = json!({ "in": place, "name": name, "schema": schema, "required": required });
        operation["parameters"] = known.into_iter().chain([own]).collect();
        self
    }

    pub fn at<T: JsonSchema>(self, name: &str) -> Self {
        let schema = self.spec.taken::<T>();
        self.parameter("path", name, schema, true)
    }

    pub fn query<T: JsonSchema>(self, name: &str, required: bool) -> Self {
        let schema = self.spec.taken::<T>();
        self.parameter("query", name, schema, required)
    }

    pub fn header(self, name: &str) -> Self {
        self.parameter("header", name, json!({ "type": "string" }), false)
    }

    pub fn takes<T: JsonSchema>(self) -> Self {
        let schema = self.spec.taken::<T>();
        self.body("application/json", schema)
    }

    pub(crate) fn asks(self, name: &str, body: Body) -> Self {
        if body.properties.is_empty() {
            return self;
        }
        let required = !body.required.is_empty();
        let schema =
            json!({ "type": "object", "properties": body.properties, "required": body.required });
        self.spec.requests.insert(name.to_string(), schema);
        let schema = json!({ "$ref": format!("#{SCHEMAS}/{name}") });
        self.content("application/json", schema, required)
    }

    pub fn body(self, kind: &str, schema: Value) -> Self {
        self.content(kind, schema, true)
    }

    fn content(self, kind: &str, schema: Value, required: bool) -> Self {
        let body = json!({ "required": required, "content": { kind: { "schema": schema } } });
        self.set("requestBody", body)
    }

    pub fn admin(self) -> Self {
        self.set("description", json!("Needs an admin account"))
    }

    pub fn gives<T: JsonSchema>(self, status: u16) -> Self {
        let schema = self.spec.given::<T>();
        self.sends(status, "application/json", schema)
    }

    pub fn sends(self, status: u16, kind: &str, schema: Value) -> Self {
        self.answers(
            status,
            json!({ "description": "Done", "content": { kind: { "schema": schema } } }),
        )
    }

    pub fn nothing(self, status: u16) -> Self {
        self.answers(status, json!({ "description": "Done" }))
    }

    fn answers(self, status: u16, answer: Value) -> Self {
        let refused = self.spec.given::<Refusal>();
        let operation = &mut self.spec.paths[&self.path][self.method];
        let known = operation["responses"].take();
        let mut answers = match known {
            Value::Object(answers) => answers,
            _ => Map::new(),
        };
        answers.insert(status.to_string(), answer);
        answers.entry("default").or_insert_with(|| {
            json!({
                "description": "Refused",
                "content": { "application/json": { "schema": refused } },
            })
        });
        operation["responses"] = Value::Object(answers);
        self
    }
}
