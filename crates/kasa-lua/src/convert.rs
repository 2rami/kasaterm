//! Lua 값과 JSON 사이. 소켓 메서드는 JSON 을 주고받으므로 `kasa.call` 의 인자·답이 여기를 지난다.

use mlua::{Lua, Table, Value as LuaValue};
use serde_json::{Map, Number, Value};

const MAX_DEPTH: usize = 64;

pub(crate) fn to_lua(lua: &Lua, value: &Value) -> mlua::Result<LuaValue> {
    Ok(match value {
        Value::Null => LuaValue::Nil,
        Value::Bool(b) => LuaValue::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => LuaValue::Integer(i),
            None => LuaValue::Number(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => LuaValue::String(lua.create_string(s)?),
        Value::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (i, item) in items.iter().enumerate() {
                table.raw_set(i + 1, to_lua(lua, item)?)?;
            }
            LuaValue::Table(table)
        }
        Value::Object(map) => {
            let table = lua.create_table_with_capacity(0, map.len())?;
            for (k, v) in map {
                table.raw_set(k.as_str(), to_lua(lua, v)?)?;
            }
            LuaValue::Table(table)
        }
    })
}

pub(crate) fn from_lua(value: LuaValue) -> mlua::Result<Value> {
    convert(value, 0)
}

fn convert(value: LuaValue, depth: usize) -> mlua::Result<Value> {
    if depth > MAX_DEPTH {
        return Err(mlua::Error::runtime("표가 너무 깊게 겹쳐 있다(순환 참조인지 확인)"));
    }
    Ok(match value {
        LuaValue::Nil => Value::Null,
        LuaValue::Boolean(b) => Value::Bool(b),
        LuaValue::Integer(i) => Value::from(i),
        LuaValue::Number(f) => Number::from_f64(f).map_or(Value::Null, Value::Number),
        LuaValue::String(s) => Value::String(s.to_string_lossy()),
        LuaValue::Table(t) => table(t, depth)?,
        other => {
            return Err(mlua::Error::runtime(format!("{} 값은 JSON 으로 보낼 수 없다", other.type_name())))
        }
    })
}

// 빈 표는 객체로 본다 — 소켓 메서드 인자는 거의 다 객체라 `{}` 가 `[]` 로 가면 거절된다.
fn table(t: Table, depth: usize) -> mlua::Result<Value> {
    let len = t.raw_len();
    let mut count = 0usize;
    for pair in t.clone().pairs::<LuaValue, LuaValue>() {
        pair?;
        count += 1;
    }
    if len > 0 && count == len {
        let mut items = Vec::with_capacity(len);
        for v in t.sequence_values::<LuaValue>() {
            items.push(convert(v?, depth + 1)?);
        }
        return Ok(Value::Array(items));
    }
    let mut map = Map::new();
    for pair in t.pairs::<LuaValue, LuaValue>() {
        let (k, v) = pair?;
        let key = match k {
            LuaValue::String(s) => s.to_string_lossy(),
            LuaValue::Integer(i) => i.to_string(),
            LuaValue::Number(f) => f.to_string(),
            other => return Err(mlua::Error::runtime(format!("{} 키는 JSON 객체에 쓸 수 없다", other.type_name()))),
        };
        map.insert(key, convert(v, depth + 1)?);
    }
    Ok(Value::Object(map))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn round_trips_objects_arrays_and_empty_tables() {
        let lua = Lua::new();
        let value = json!({"a": [1, 2.5, "x", true], "b": {"c": null}, "d": {}});
        let back = from_lua(to_lua(&lua, &value).unwrap()).unwrap();
        assert_eq!(back, json!({"a": [1, 2.5, "x", true], "b": {}, "d": {}}));
        let mixed: LuaValue = lua.load("return {1, 2, x = 3}").eval().unwrap();
        assert_eq!(from_lua(mixed).unwrap(), json!({"1": 1, "2": 2, "x": 3}));
    }

    #[test]
    fn refuses_functions_and_cycles() {
        let lua = Lua::new();
        let f: LuaValue = lua.load("return {f = function() end}").eval().unwrap();
        assert!(from_lua(f).is_err());
        let cyc: LuaValue = lua.load("local t = {} t.t = t return t").eval().unwrap();
        assert!(from_lua(cyc).is_err());
    }
}
