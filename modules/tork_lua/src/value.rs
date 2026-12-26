//! Typed values crossing the host/script boundary. No Lua handles,
//! functions, or userdata ever leak into host code through this type.

#[derive(Debug, Clone, PartialEq)]
pub enum ScriptValue {
    Nil,
    Bool(bool),
    /// Lua 5.4 integer (distinct from float, as in Lua itself).
    Integer(i64),
    Number(f64),
    String(String),
    /// Lua sequence table (keys 1..=n), in order.
    List(Vec<ScriptValue>),
    /// Lua table with string keys, sorted by key for determinism.
    Table(Vec<(String, ScriptValue)>),
}

impl ScriptValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            ScriptValue::Nil => "nil",
            ScriptValue::Bool(_) => "boolean",
            ScriptValue::Integer(_) => "integer",
            ScriptValue::Number(_) => "number",
            ScriptValue::String(_) => "string",
            ScriptValue::List(_) => "list",
            ScriptValue::Table(_) => "table",
        }
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self {
            ScriptValue::Integer(i) => Some(*i),
            _ => None,
        }
    }

    /// Integer widens to number (the only implicit widening).
    pub fn as_number(&self) -> Option<f64> {
        match self {
            ScriptValue::Integer(i) => Some(*i as f64),
            ScriptValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            ScriptValue::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            ScriptValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn table_get<'a>(&'a self, key: &str) -> Option<&'a ScriptValue> {
        match self {
            ScriptValue::Table(entries) => {
                entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
            }
            _ => None,
        }
    }
}

impl From<bool> for ScriptValue {
    fn from(v: bool) -> Self { ScriptValue::Bool(v) }
}
impl From<i64> for ScriptValue {
    fn from(v: i64) -> Self { ScriptValue::Integer(v) }
}
impl From<i32> for ScriptValue {
    fn from(v: i32) -> Self { ScriptValue::Integer(v as i64) }
}
impl From<f64> for ScriptValue {
    fn from(v: f64) -> Self { ScriptValue::Number(v) }
}
impl From<&str> for ScriptValue {
    fn from(v: &str) -> Self { ScriptValue::String(v.to_string()) }
}
impl From<String> for ScriptValue {
    fn from(v: String) -> Self { ScriptValue::String(v) }
}
impl From<()> for ScriptValue {
    fn from(_: ()) -> Self { ScriptValue::Nil }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessors_and_widening() {
        let v = ScriptValue::Table(vec![
            ("hp".into(), ScriptValue::Integer(10)),
            ("name".into(), ScriptValue::String("tork".into())),
        ]);
        assert_eq!(v.table_get("hp").unwrap().as_number(), Some(10.0));
        assert_eq!(v.table_get("name").unwrap().as_str(), Some("tork"));
        assert_eq!(v.table_get("missing"), None);
        assert_eq!(ScriptValue::Number(1.5).as_integer(), None);
    }
}
