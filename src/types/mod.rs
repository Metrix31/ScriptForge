use std::fmt;

/// The built-in types (Java-style names, see SPEC.md section 5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Byte,
    Short,
    Int,
    Long,
    Float,
    Double,
    Char,
    Boolean,
    String,
}

impl Type {
    pub const ALL: [Type; 9] = [
        Type::Byte,
        Type::Short,
        Type::Int,
        Type::Long,
        Type::Float,
        Type::Double,
        Type::Char,
        Type::Boolean,
        Type::String,
    ];

    pub fn from_name(name: &str) -> Option<Type> {
        Type::ALL.iter().copied().find(|t| t.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Type::Byte => "byte",
            Type::Short => "short",
            Type::Int => "int",
            Type::Long => "long",
            Type::Float => "float",
            Type::Double => "double",
            Type::Char => "char",
            Type::Boolean => "boolean",
            Type::String => "String",
        }
    }

    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            Type::Byte | Type::Short | Type::Int | Type::Long | Type::Float | Type::Double
        )
    }

    /// Inclusive value range for the integer types that can be initialized
    /// from an `int` constant (`byte`, `short`).
    pub fn small_int_range(self) -> Option<(i128, i128)> {
        match self {
            Type::Byte => Some((i8::MIN as i128, i8::MAX as i128)),
            Type::Short => Some((i16::MIN as i128, i16::MAX as i128)),
            _ => None,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for t in Type::ALL {
            assert_eq!(Type::from_name(t.name()), Some(t));
        }
        assert_eq!(Type::from_name("string"), None);
        assert_eq!(Type::from_name("Int"), None);
    }
}
