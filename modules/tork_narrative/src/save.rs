//! Save/load of VM state as JSON (own format, versioned). The story file
//! itself is not embedded: load into a `Story` parsed from the same JSON.

use crate::error::{NarrativeError, Result};
use crate::state::{Frame, PendingChoice, Pointer};
use crate::story::Story;
use crate::value::Value;
use serde_json::{json, Value as Json};
use std::collections::HashMap;

const SAVE_VERSION: u64 = 1;

fn encode_value(value: &Value) -> Json {
    match value {
        Value::Int(i) => json!({"t": "int", "v": i}),
        Value::Float(f) => json!({"t": "float", "v": f}),
        Value::Bool(b) => json!({"t": "bool", "v": b}),
        Value::String(s) => json!({"t": "string", "v": s}),
        Value::DivertTarget(p) => json!({"t": "divert", "v": p}),
        Value::Void => json!({"t": "void"}),
    }
}

fn decode_value(json: &Json) -> Result<Value> {
    let err = |m: &str| NarrativeError::SaveFormat(m.to_string());
    match json.get("t").and_then(Json::as_str) {
        Some("int") => json
            .get("v")
            .and_then(Json::as_i64)
            .map(Value::Int)
            .ok_or_else(|| err("bad int value")),
        Some("float") => json
            .get("v")
            .and_then(Json::as_f64)
            .map(Value::Float)
            .ok_or_else(|| err("bad float value")),
        Some("bool") => json
            .get("v")
            .and_then(Json::as_bool)
            .map(Value::Bool)
            .ok_or_else(|| err("bad bool value")),
        Some("string") => json
            .get("v")
            .and_then(Json::as_str)
            .map(|s| Value::String(s.to_string()))
            .ok_or_else(|| err("bad string value")),
        Some("divert") => json
            .get("v")
            .and_then(Json::as_str)
            .map(|s| Value::DivertTarget(s.to_string()))
            .ok_or_else(|| err("bad divert value")),
        Some("void") => Ok(Value::Void),
        _ => Err(err("unknown value tag")),
    }
}

fn encode_pointer(pointer: &Option<Pointer>) -> Json {
    match pointer {
        Some(p) => json!({"container": p.container, "index": p.index}),
        None => Json::Null,
    }
}

fn decode_pointer(json: &Json) -> Result<Option<Pointer>> {
    if json.is_null() {
        return Ok(None);
    }
    let container = json
        .get("container")
        .and_then(Json::as_array)
        .ok_or_else(|| NarrativeError::SaveFormat("bad pointer container".to_string()))?
        .iter()
        .map(|c| {
            c.as_str().map(str::to_string).ok_or_else(|| {
                NarrativeError::SaveFormat("bad pointer component".to_string())
            })
        })
        .collect::<Result<Vec<String>>>()?;
    let index = json
        .get("index")
        .and_then(Json::as_u64)
        .ok_or_else(|| NarrativeError::SaveFormat("bad pointer index".to_string()))?
        as usize;
    Ok(Some(Pointer { container, index }))
}

fn encode_map(map: &HashMap<String, Value>) -> Json {
    let mut object = serde_json::Map::new();
    for (key, value) in map {
        object.insert(key.clone(), encode_value(value));
    }
    Json::Object(object)
}

fn decode_map(json: Option<&Json>) -> Result<HashMap<String, Value>> {
    let mut map = HashMap::new();
    if let Some(object) = json.and_then(Json::as_object) {
        for (key, value) in object {
            map.insert(key.clone(), decode_value(value)?);
        }
    }
    Ok(map)
}

impl Story {
    /// Serialize the full execution state (position, variables, visits,
    /// pending choices, call stack, RNG) to a JSON string.
    pub fn save_state(&self) -> String {
        let state = &self.state;
        let document = json!({
            "saveVersion": SAVE_VERSION,
            "pointer": encode_pointer(&state.pointer),
            "evalStack": state.eval_stack.iter().map(encode_value).collect::<Vec<_>>(),
            "variables": encode_map(&state.variables),
            "globalTemps": encode_map(&state.global_temps),
            "callStack": state.call_stack.iter().map(|frame| json!({
                "returnPointer": encode_pointer(&frame.return_pointer),
                "temps": encode_map(&frame.temps),
            })).collect::<Vec<_>>(),
            "pendingChoices": state.pending_choices.iter().map(|choice| json!({
                "text": choice.text,
                "target": choice.target,
                "onceOnly": choice.once_only,
                "invisibleDefault": choice.invisible_default,
            })).collect::<Vec<_>>(),
            "chosenOnce": state.chosen_once.iter().collect::<Vec<_>>(),
            "visits": state.visits,
            "visitTurns": state.visit_turns,
            "turnIndex": state.turn_index,
            "rngState": state.rng_state,
            "ended": state.ended,
        });
        document.to_string()
    }

    /// Restore a state produced by [`Story::save_state`]. External
    /// function bindings are kept (they are code, not state).
    pub fn load_state(&mut self, saved: &str) -> Result<()> {
        let document: Json = serde_json::from_str(saved)
            .map_err(|e| NarrativeError::SaveFormat(format!("invalid JSON: {e}")))?;
        if document.get("saveVersion").and_then(Json::as_u64) != Some(SAVE_VERSION) {
            return Err(NarrativeError::SaveFormat(
                "unsupported save version".to_string(),
            ));
        }
        let state = &mut self.state;
        state.pointer = decode_pointer(document.get("pointer").unwrap_or(&Json::Null))?;
        state.eval_stack = document
            .get("evalStack")
            .and_then(Json::as_array)
            .map(|items| items.iter().map(decode_value).collect::<Result<Vec<_>>>())
            .transpose()?
            .unwrap_or_default();
        state.variables = decode_map(document.get("variables"))?;
        state.global_temps = decode_map(document.get("globalTemps"))?;
        state.call_stack = document
            .get("callStack")
            .and_then(Json::as_array)
            .map(|frames| {
                frames
                    .iter()
                    .map(|frame| {
                        Ok(Frame {
                            return_pointer: decode_pointer(
                                frame.get("returnPointer").unwrap_or(&Json::Null),
                            )?,
                            temps: decode_map(frame.get("temps"))?,
                        })
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?
            .unwrap_or_default();
        state.pending_choices = document
            .get("pendingChoices")
            .and_then(Json::as_array)
            .map(|choices| {
                choices
                    .iter()
                    .map(|choice| {
                        let target = choice
                            .get("target")
                            .and_then(Json::as_array)
                            .ok_or_else(|| {
                                NarrativeError::SaveFormat("bad choice target".to_string())
                            })?
                            .iter()
                            .map(|c| {
                                c.as_str().map(str::to_string).ok_or_else(|| {
                                    NarrativeError::SaveFormat(
                                        "bad choice target component".to_string(),
                                    )
                                })
                            })
                            .collect::<Result<Vec<String>>>()?;
                        Ok(PendingChoice {
                            text: choice
                                .get("text")
                                .and_then(Json::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            target,
                            once_only: choice
                                .get("onceOnly")
                                .and_then(Json::as_bool)
                                .unwrap_or(false),
                            invisible_default: choice
                                .get("invisibleDefault")
                                .and_then(Json::as_bool)
                                .unwrap_or(false),
                        })
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?
            .unwrap_or_default();
        state.chosen_once = document
            .get("chosenOnce")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|i| i.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let decode_counts = |key: &str| -> HashMap<String, i64> {
            document
                .get(key)
                .and_then(Json::as_object)
                .map(|object| {
                    object
                        .iter()
                        .filter_map(|(k, v)| v.as_i64().map(|n| (k.clone(), n)))
                        .collect()
                })
                .unwrap_or_default()
        };
        state.visits = decode_counts("visits");
        state.visit_turns = decode_counts("visitTurns");
        state.turn_index = document
            .get("turnIndex")
            .and_then(Json::as_i64)
            .unwrap_or(0);
        state.rng_state = document
            .get("rngState")
            .and_then(Json::as_u64)
            .unwrap_or(0x2545_F491_4F6C_DD1D);
        state.ended = document
            .get("ended")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        state.output = vec![String::new()];
        state.current_tags.clear();
        state.suppress_leading_ws = false;
        Ok(())
    }
}
