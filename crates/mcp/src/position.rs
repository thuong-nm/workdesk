//! The `position` parameter: "top", "bottom" or a 1-based number, mapped to core's [`Position`].

use std::borrow::Cow;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::Deserialize;
use workdesk_core::board::Position;

use crate::ToolError;

/// What the AI app sends: `"top"`, `"bottom"`, a number (`3`) or a number as text (`"3"`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(crate) enum PositionArg {
    Number(i64),
    Text(String),
}

impl JsonSchema for PositionArg {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Position".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": ["string", "integer"],
            "description": "\"top\", \"bottom\", or a 1-based number (1 = top)."
        })
    }
}

impl PositionArg {
    /// Maps to core: "top" → Top, "bottom" → Bottom, n ≥ 1 → Index(n - 1). A number past the end means
    /// the bottom.
    pub(crate) fn to_core(&self) -> Result<Position, ToolError> {
        let invalid = |given: &str| {
            ToolError::new(format!(
                "Position {given} isn't valid. Use \"top\", \"bottom\" or a number from 1 (1 = top)."
            ))
        };
        let n = match self {
            PositionArg::Number(n) => *n,
            PositionArg::Text(s) => {
                let t = s.trim().to_lowercase();
                match t.as_str() {
                    "top" | "first" => return Ok(Position::Top),
                    "bottom" | "last" | "end" => return Ok(Position::Bottom),
                    _ => t.parse::<i64>().map_err(|_| invalid(&format!("\"{s}\"")))?,
                }
            }
        };
        if n < 1 {
            return Err(invalid(&n.to_string()));
        }
        Ok(Position::Index(
            usize::try_from(n - 1).unwrap_or(usize::MAX),
        ))
    }
}

/// `position` or `default` when it's missing.
pub(crate) fn position_or(
    arg: Option<&PositionArg>,
    default: Position,
) -> Result<Position, ToolError> {
    arg.map_or(Ok(default), PositionArg::to_core)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: serde_json::Value) -> Result<Position, String> {
        let arg: PositionArg = serde_json::from_value(json).map_err(|e| e.to_string())?;
        arg.to_core().map_err(|e| e.0)
    }

    #[test]
    fn words_and_numbers() {
        assert_eq!(parse("top".into()), Ok(Position::Top));
        assert_eq!(parse(" Bottom ".into()), Ok(Position::Bottom));
        assert_eq!(parse(1.into()), Ok(Position::Index(0)));
        assert_eq!(parse(3.into()), Ok(Position::Index(2)));
        assert_eq!(parse("2".into()), Ok(Position::Index(1)));
    }

    #[test]
    fn rejects_zero_negative_and_junk_with_a_hint() {
        for bad in [
            serde_json::json!(0),
            serde_json::json!(-2),
            serde_json::json!("middle"),
            serde_json::json!("0"),
        ] {
            let err = parse(bad.clone()).unwrap_err();
            assert!(
                err.contains("\"top\", \"bottom\" or a number"),
                "{bad}: {err}"
            );
        }
        // Not a string or an integer at all: a deserialization error.
        assert!(parse(serde_json::json!(1.5)).is_err());
    }

    #[test]
    fn missing_means_default() {
        assert_eq!(
            position_or(None, Position::Bottom).unwrap(),
            Position::Bottom
        );
        assert_eq!(
            position_or(Some(&PositionArg::Text("top".into())), Position::Bottom).unwrap(),
            Position::Top
        );
    }
}
