//! Combined ticket string format: `<DocTicket>#<entitlementId>`.
//!
//! This module provides helpers for assembling and parsing the combined
//! ticket format used in the HTTP API.

use crate::error::AppError;

/// Parsed components of a combined ticket string.
pub struct ParsedAppTicket {
    pub doc_ticket: String,
    pub entitlement_id: String,
}

/// Build a combined ticket string from a raw DocTicket and entitlement ID.
pub fn format_app_ticket(doc_ticket: &str, entitlement_id: &str) -> String {
    format!("{doc_ticket}#{entitlement_id}")
}

/// Parse a combined `<DocTicket>#<entitlementId>` string.
///
/// Splits on the last `#` to handle DocTicket strings that may contain `#`
/// in their base32 encoding (unlikely but defensive).
pub fn parse_app_ticket(combined: &str) -> Result<ParsedAppTicket, AppError> {
    match combined.rfind('#') {
        Some(pos) if pos + 1 < combined.len() => Ok(ParsedAppTicket {
            doc_ticket: combined[..pos].to_string(),
            entitlement_id: combined[pos + 1..].to_string(),
        }),
        _ => Err(AppError::bad_request(
            "ticket must use combined format: <DocTicket>#<entitlementId>",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_round_trips() {
        let combined = format_app_ticket("docabc123", "ent-456");
        assert_eq!(combined, "docabc123#ent-456");

        let parsed = parse_app_ticket(&combined).unwrap();
        assert_eq!(parsed.doc_ticket, "docabc123");
        assert_eq!(parsed.entitlement_id, "ent-456");
    }

    #[test]
    fn parse_missing_hash_returns_error() {
        let result = parse_app_ticket("no-hash-here");
        assert!(result.is_err());
    }

    #[test]
    fn parse_trailing_hash_returns_error() {
        let result = parse_app_ticket("docabc123#");
        assert!(result.is_err());
    }

    #[test]
    fn parse_handles_hash_in_doc_ticket() {
        // If a DocTicket somehow contains '#', we split on the LAST one
        let combined = "doc#weird#format#ent-id";
        let parsed = parse_app_ticket(combined).unwrap();
        assert_eq!(parsed.doc_ticket, "doc#weird#format");
        assert_eq!(parsed.entitlement_id, "ent-id");
    }
}
