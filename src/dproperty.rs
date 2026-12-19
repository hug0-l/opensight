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
}
