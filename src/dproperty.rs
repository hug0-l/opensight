//! Recovered descriptor-property editability semantics (`DProperty` IL):
//!
//! * `IsCorrectType` always returns true.
//! * `IsReadOnly` reads bit 0 of the flags byte at object offset `+0xc4`.
//! * `Populated` reads the byte at `+0xc0`.
//! * `Clear()` zeroes `+0xc0` and `+0xc2` and returns `false`.
//!
//! The inspector uses these to decide whether a property row can be edited and
//! whether it currently holds a value.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DProperty {
    /// Byte at `+0xc0` (populated flag).
    pub populated: u8,
    /// Byte at `+0xc2` (auxiliary flag cleared together with populated).
    pub aux_c2: u8,
    /// Byte/dword at `+0xc4`; bit 0 means read-only.
    pub flags: u8,
}

impl DProperty {
    pub fn new(populated: u8, aux_c2: u8, flags: u8) -> Self {
        Self { populated, aux_c2, flags }
    }

    /// `IsCorrectType` is always true in the recovered IL.
    pub fn is_correct_type(&self) -> bool {
        true
    }

    /// `IsReadOnly` = bit 0 of the flags byte.
    pub fn is_read_only(&self) -> bool {
        self.flags & 1 != 0
    }

    /// `Populated` = non-zero byte at `+0xc0`.
    pub fn is_populated(&self) -> bool {
        self.populated != 0
    }

    /// Whether the inspector should allow editing this property.
    pub fn is_editable(&self) -> bool {
        self.is_correct_type() && !self.is_read_only()
    }

    /// `Clear()` zeroes `+0xc0` and `+0xc2` and returns `false`.
    pub fn clear(&mut self) -> bool {
        self.populated = 0;
        self.aux_c2 = 0;
        false
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "isCorrectType": self.is_correct_type(),
            "isReadOnly": self.is_read_only(),
            "populated": self.is_populated(),
            "editable": self.is_editable(),
        })
    }

    /// Inspector-flavoured report: raw backing bytes plus the derived checks.
    pub fn inspect_json(&self, name: Option<&str>) -> serde_json::Value {
        let mut v = serde_json::json!({
            "name": name,
            "flags": self.flags,
            "populatedByte": self.populated,
            "auxC2": self.aux_c2,
            "isCorrectType": self.is_correct_type(),
            "isReadOnly": self.is_read_only(),
            "populated": self.is_populated(),
            "editable": self.is_editable(),
            "state": if self.is_read_only() { "read-only" } else if self.is_populated() { "editable" } else { "editable-empty" },
            "cleared": {
                "populated": 0u8,
                "auxC2": 0u8,
                "returns": false,
            },
        });
        if let Some(obj) = v.as_object_mut() {
            // The cleared state mirrors `Clear()` (zeroes +0xc0 and +0xc2, keeps flags).
            let cleared = DProperty { populated: 0, aux_c2: 0, flags: self.flags };
            obj.insert(
                "afterClear".into(),
                serde_json::json!({
                    "isCorrectType": cleared.is_correct_type(),
                    "isReadOnly": cleared.is_read_only(),
                    "populated": cleared.is_populated(),
                    "editable": cleared.is_editable(),
                }),
            );
        }
        v
    }
}

/// Parse a JSON editability request body:
/// `{"flags": u8, "populated": u8, "aux_c2"?: u8, "name"?: "..."}` for one
/// property, or `{"properties": [{...}, ...]}` for a batch.
pub fn parse_editability_request(body: &serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::{json, Map, Value};
    let obj = body.as_object().ok_or("body must be a JSON object")?;
    let byte = |m: &Map<String, Value>, key: &str, default: Option<u8>| -> Result<Option<u8>, String> {
        match m.get(key) {
            None | Some(Value::Null) => Ok(default),
            Some(Value::Number(n)) => n
                .as_u64()
                .filter(|v| *v <= 255)
                .map(|v| Some(v as u8))
                .ok_or_else(|| format!("\"{key}\" must be an integer 0..255")),
            Some(Value::Bool(b)) => Ok(Some(if *b { 1 } else { 0 })),
            _ => Err(format!("\"{key}\" must be an integer 0..255 or boolean")),
        }
    };
    let parse_one = |m: &Map<String, Value>, path: &str| -> Result<(Option<String>, DProperty), String> {
        if !m.contains_key("flags") && !m.contains_key("populated") {
            return Err(format!("{path}: \"flags\" or \"populated\" is required"));
        }
        let flags = byte(m, "flags", Some(0))?.unwrap_or(0);
        let populated = byte(m, "populated", Some(0))?.unwrap_or(0);
        let aux_c2 = byte(m, "aux_c2", Some(0))?.unwrap_or(0);
        let name = match m.get("name") {
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
            Some(Value::String(_)) | None | Some(Value::Null) => None,
            _ => return Err(format!("{path}: \"name\" must be a string")),
        };
        Ok((name, DProperty::new(populated, aux_c2, flags)))
    };
    let mut entries: Vec<(Option<String>, DProperty)> = Vec::new();
    if let Some(list) = obj.get("properties") {
        let arr = list.as_array().ok_or("\"properties\" must be an array")?;
        for (i, item) in arr.iter().enumerate() {
            let m = item.as_object().ok_or_else(|| format!("properties[{i}] must be an object"))?;
            entries.push(parse_one(m, &format!("properties[{i}]"))?);
        }
    } else {
        entries.push(parse_one(obj, "body")?);
    }
    let properties: Vec<Value> = entries
        .iter()
        .map(|(name, prop)| prop.inspect_json(name.as_deref()))
        .collect();
    let editable_count = entries.iter().filter(|(_, p)| p.is_editable()).count();
    Ok(json!({
        "kind": "property editability",
        "rule": "DProperty: IsCorrectType=true; IsReadOnly=bit 0 of flags(+0xc4); Populated=byte at +0xc0; Clear zeroes +0xc0/+0xc2 and returns false",
        "count": properties.len(),
        "editableCount": editable_count,
        "readOnlyCount": properties.len() - editable_count,
        "properties": properties,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editability_bits_match_recovered_il() {
        let mut p = DProperty::new(1, 1, 0);
        assert!(p.is_correct_type());
        assert!(!p.is_read_only());
        assert!(p.is_populated());
        assert!(p.is_editable());
        assert_eq!(p.clear(), false);
        assert_eq!(p.populated, 0);
        assert_eq!(p.aux_c2, 0);
        assert!(!p.is_populated());
        assert!(!p.clear(), "clear always returns false");

        let ro = DProperty::new(1, 0, 0b11);
        assert!(ro.is_read_only());
        assert!(!ro.is_editable());
        assert_eq!(ro.to_json()["isReadOnly"], true);

        let empty = DProperty::new(0, 0, 0xFE);
        assert!(!empty.is_read_only(), "only bit 0 marks read-only");
        assert!(!empty.is_populated());
        assert!(empty.is_editable());
    }

    #[test]
    fn editability_request_reports_single_and_batch() {
        use serde_json::json;
        let one = parse_editability_request(&json!({"name": "BitRate", "flags": 3, "populated": 1})).unwrap();
        assert_eq!(one["count"], 1);
        assert_eq!(one["editableCount"], 0);
        assert_eq!(one["readOnlyCount"], 1);
        assert_eq!(one["properties"][0]["name"], "BitRate");
        assert_eq!(one["properties"][0]["isReadOnly"], true);
        assert_eq!(one["properties"][0]["editable"], false);
        assert_eq!(one["properties"][0]["state"], "read-only");
        assert_eq!(one["properties"][0]["afterClear"]["populated"], false);
        assert_eq!(one["properties"][0]["afterClear"]["isReadOnly"], true);

        let batch = parse_editability_request(&json!({"properties": [
            {"name": "A", "flags": 2, "populated": 1},
            {"name": "B", "flags": 0, "populated": 0},
            {"name": "C", "flags": true, "populated": true, "aux_c2": 1}
        ]}))
        .unwrap();
        assert_eq!(batch["count"], 3);
        assert_eq!(batch["editableCount"], 2);
        assert_eq!(batch["readOnlyCount"], 1);
        // flags = 2 -> bit 0 clear -> editable; populated = 1 -> true.
        assert_eq!(batch["properties"][0]["editable"], true);
        assert_eq!(batch["properties"][0]["state"], "editable");
        assert_eq!(batch["properties"][0]["populated"], true);
        // flags = 0, populated = 0 -> editable but empty.
        assert_eq!(batch["properties"][1]["editable"], true);
        assert_eq!(batch["properties"][1]["state"], "editable-empty");
        // boolean flags true -> 1 -> read-only; aux_c2 preserved.
        assert_eq!(batch["properties"][2]["isReadOnly"], true);
        assert_eq!(batch["properties"][2]["auxC2"], 1);
        assert_eq!(batch["properties"][2]["flags"], 1);

        assert!(parse_editability_request(&json!({})).is_err());
        assert!(parse_editability_request(&json!({"flags": 300})).is_err());
        assert!(parse_editability_request(&json!({"properties": "x"})).is_err());
        assert!(parse_editability_request(&json!({"properties": [{"name": 1, "flags": 0}]})).is_err());
    }
}
