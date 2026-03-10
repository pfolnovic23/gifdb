//! WHERE-expression parsing and evaluation.

use serde_json::{Map, Value};

use crate::engine::db::GifDbError;
use crate::format::schema::{ColumnType, Schema};

/// Parsed query expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    first: Condition,
    rest: Vec<(LogicOp, Condition)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Condition {
    field: String,
    op: ComparisonOp,
    literal: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogicOp {
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComparisonOp {
    Eq,
    Ne,
    Gt,
    Gte,
    Lt,
    Lte,
}

impl Query {
    /// Parses a `--where` expression.
    pub fn parse(input: &str) -> Result<Self, GifDbError> {
        let mut parser = Parser::new(input);
        let first = parser.parse_condition()?;
        let mut rest = Vec::new();

        loop {
            parser.skip_whitespace();
            if parser.is_eof() {
                break;
            }
            let logic = parser.parse_logic_op()?;
            let condition = parser.parse_condition()?;
            rest.push((logic, condition));
        }

        Ok(Self { first, rest })
    }

    /// Evaluates the expression against one row.
    pub fn matches(&self, schema: &Schema, row: &Map<String, Value>) -> Result<bool, GifDbError> {
        let mut current = self.first.matches(schema, row)?;
        for (logic, condition) in &self.rest {
            let value = condition.matches(schema, row)?;
            current = match logic {
                LogicOp::And => current && value,
                LogicOp::Or => current || value,
            };
        }
        Ok(current)
    }
}

impl Condition {
    fn matches(&self, schema: &Schema, row: &Map<String, Value>) -> Result<bool, GifDbError> {
        let column = schema.column(&self.field).ok_or_else(|| {
            GifDbError::Query(format!("unknown column in filter: {}", self.field))
        })?;
        let actual = row.get(&self.field).ok_or_else(|| {
            GifDbError::Query(format!("row is missing expected field {}", self.field))
        })?;
        let expected = column.column_type.parse_query_literal(&self.literal)?;
        let actual_cmp = ComparableValue::from_json(column.column_type, actual)?;
        let expected_cmp = ComparableValue::from_json(column.column_type, &expected)?;
        actual_cmp.evaluate(self.op, &expected_cmp)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum ComparableValue {
    Unsigned(u64),
    Signed(i64),
    Float(f64),
    Bool(bool),
    String(String),
    Bytes(Vec<u8>),
}

impl ComparableValue {
    fn from_json(column_type: ColumnType, value: &Value) -> Result<Self, GifDbError> {
        match column_type {
            ColumnType::U32 | ColumnType::U64 => value
                .as_u64()
                .map(Self::Unsigned)
                .ok_or_else(|| mismatch(column_type.label(), value)),
            ColumnType::I32 | ColumnType::I64 => value
                .as_i64()
                .map(Self::Signed)
                .ok_or_else(|| mismatch(column_type.label(), value)),
            ColumnType::F64 => value
                .as_f64()
                .map(Self::Float)
                .ok_or_else(|| mismatch(column_type.label(), value)),
            ColumnType::Bool => value
                .as_bool()
                .map(Self::Bool)
                .ok_or_else(|| mismatch(column_type.label(), value)),
            ColumnType::Str => value
                .as_str()
                .map(|item| Self::String(item.to_string()))
                .ok_or_else(|| mismatch(column_type.label(), value)),
            ColumnType::Bytes => {
                let array = value
                    .as_array()
                    .ok_or_else(|| mismatch(column_type.label(), value))?;
                let mut bytes = Vec::with_capacity(array.len());
                for item in array {
                    let byte = item.as_u64().ok_or_else(|| mismatch("byte", item))?;
                    if byte > u8::MAX as u64 {
                        return Err(mismatch("byte", item));
                    }
                    bytes.push(byte as u8);
                }
                Ok(Self::Bytes(bytes))
            }
        }
    }

    fn evaluate(&self, op: ComparisonOp, other: &Self) -> Result<bool, GifDbError> {
        match (self, other) {
            (Self::Unsigned(left), Self::Unsigned(right)) => Ok(compare_ord(*left, *right, op)),
            (Self::Signed(left), Self::Signed(right)) => Ok(compare_ord(*left, *right, op)),
            (Self::Float(left), Self::Float(right)) => Ok(compare_partial(*left, *right, op)),
            (Self::Bool(left), Self::Bool(right)) => Ok(compare_ord(*left, *right, op)),
            (Self::String(left), Self::String(right)) => Ok(compare_ord(left, right, op)),
            (Self::Bytes(left), Self::Bytes(right)) => match op {
                ComparisonOp::Eq => Ok(left == right),
                ComparisonOp::Ne => Ok(left != right),
                _ => Err(GifDbError::Query(
                    "bytes comparisons only support = and !=".to_string(),
                )),
            },
            _ => Err(GifDbError::Query(
                "mismatched comparable value types in query".to_string(),
            )),
        }
    }
}

fn compare_ord<T>(left: T, right: T, op: ComparisonOp) -> bool
where
    T: PartialOrd + PartialEq,
{
    match op {
        ComparisonOp::Eq => left == right,
        ComparisonOp::Ne => left != right,
        ComparisonOp::Gt => left > right,
        ComparisonOp::Gte => left >= right,
        ComparisonOp::Lt => left < right,
        ComparisonOp::Lte => left <= right,
    }
}

fn compare_partial(left: f64, right: f64, op: ComparisonOp) -> bool {
    match op {
        ComparisonOp::Eq => left == right,
        ComparisonOp::Ne => left != right,
        ComparisonOp::Gt => left > right,
        ComparisonOp::Gte => left >= right,
        ComparisonOp::Lt => left < right,
        ComparisonOp::Lte => left <= right,
    }
}

fn mismatch(expected: &str, actual: &Value) -> GifDbError {
    GifDbError::TypeMismatch {
        expected: expected.to_string(),
        actual: actual.to_string(),
    }
}

struct Parser<'a> {
    input: &'a str,
    position: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, position: 0 }
    }

    fn is_eof(&self) -> bool {
        self.position >= self.input.len()
    }

    fn skip_whitespace(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.position += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn parse_condition(&mut self) -> Result<Condition, GifDbError> {
        self.skip_whitespace();
        let field = self.parse_identifier()?;
        self.skip_whitespace();
        let op = self.parse_comparison_op()?;
        self.skip_whitespace();
        let literal = self.parse_literal()?;
        Ok(Condition { field, op, literal })
    }

    fn parse_identifier(&mut self) -> Result<String, GifDbError> {
        let start = self.position;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                self.position += ch.len_utf8();
            } else {
                break;
            }
        }

        if self.position == start {
            return Err(GifDbError::Query("expected identifier".to_string()));
        }

        Ok(self.input[start..self.position].to_string())
    }

    fn parse_comparison_op(&mut self) -> Result<ComparisonOp, GifDbError> {
        let rest = &self.input[self.position..];
        for (pattern, op) in [
            (">=", ComparisonOp::Gte),
            ("<=", ComparisonOp::Lte),
            ("!=", ComparisonOp::Ne),
            ("=", ComparisonOp::Eq),
            (">", ComparisonOp::Gt),
            ("<", ComparisonOp::Lt),
        ] {
            if rest.starts_with(pattern) {
                self.position += pattern.len();
                return Ok(op);
            }
        }

        Err(GifDbError::Query(
            "expected comparison operator".to_string(),
        ))
    }

    fn parse_literal(&mut self) -> Result<String, GifDbError> {
        match self.peek() {
            Some('"') | Some('\'') => self.parse_quoted_literal(),
            Some(_) => self.parse_unquoted_literal(),
            None => Err(GifDbError::Query("expected literal".to_string())),
        }
    }

    fn parse_quoted_literal(&mut self) -> Result<String, GifDbError> {
        let quote = self
            .peek()
            .ok_or_else(|| GifDbError::Query("expected quote".to_string()))?;
        self.position += quote.len_utf8();
        let mut value = String::new();

        while let Some(ch) = self.peek() {
            self.position += ch.len_utf8();
            if ch == quote {
                return Ok(value);
            }
            if ch == '\\' {
                let escaped = self
                    .peek()
                    .ok_or_else(|| GifDbError::Query("unterminated escape sequence".to_string()))?;
                self.position += escaped.len_utf8();
                value.push(escaped);
                continue;
            }
            value.push(ch);
        }

        Err(GifDbError::Query("unterminated quoted literal".to_string()))
    }

    fn parse_unquoted_literal(&mut self) -> Result<String, GifDbError> {
        let start = self.position;
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                break;
            }
            self.position += ch.len_utf8();
        }

        if self.position == start {
            return Err(GifDbError::Query("expected literal".to_string()));
        }

        Ok(self.input[start..self.position].to_string())
    }

    fn parse_logic_op(&mut self) -> Result<LogicOp, GifDbError> {
        self.skip_whitespace();
        let word = self.parse_identifier()?;
        if word.eq_ignore_ascii_case("AND") {
            return Ok(LogicOp::And);
        }
        if word.eq_ignore_ascii_case("OR") {
            return Ok(LogicOp::Or);
        }
        Err(GifDbError::Query(format!("expected AND or OR, got {word}")))
    }

    fn peek(&self) -> Option<char> {
        self.input[self.position..].chars().next()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ComparableValue, ComparisonOp, Query};
    use crate::format::schema::{ColumnDef, ColumnType, Schema};

    #[test]
    fn test_query_matches_and_or() {
        let schema = Schema {
            table_name: "users".to_string(),
            columns: vec![
                ColumnDef {
                    name: "id".to_string(),
                    column_type: ColumnType::U32,
                    flags: 0,
                },
                ColumnDef {
                    name: "name".to_string(),
                    column_type: ColumnType::Str,
                    flags: 0,
                },
                ColumnDef {
                    name: "active".to_string(),
                    column_type: ColumnType::Bool,
                    flags: 0,
                },
            ],
        };
        let row = json!({"id": 2, "name": "Ana", "active": true})
            .as_object()
            .unwrap()
            .clone();
        let query = Query::parse(r#"id=2 AND name="Ana""#).unwrap();

        assert!(query.matches(&schema, &row).unwrap());
    }

    #[test]
    fn test_query_supports_all_comparison_operators() {
        let schema = Schema {
            table_name: "users".to_string(),
            columns: vec![
                ColumnDef::parse_spec("id:u32").unwrap(),
                ColumnDef::parse_spec("score:f64").unwrap(),
                ColumnDef::parse_spec("name:str").unwrap(),
                ColumnDef::parse_spec("active:bool").unwrap(),
            ],
        };
        let row = json!({"id": 5, "score": 7.5, "name": "Ana", "active": true})
            .as_object()
            .unwrap()
            .clone();

        for expression in [
            "id=5",
            "id!=4",
            "id>4",
            "id>=5",
            "id<6",
            "id<=5",
            r#"name="Ana""#,
            "score>=7.5",
            "active=true",
        ] {
            assert!(
                Query::parse(expression)
                    .unwrap()
                    .matches(&schema, &row)
                    .unwrap(),
                "expected expression {expression} to match"
            );
        }
    }

    #[test]
    fn test_query_supports_bytes_and_quoted_literals() {
        let schema = Schema {
            table_name: "files".to_string(),
            columns: vec![
                ColumnDef::parse_spec("name:str").unwrap(),
                ColumnDef::parse_spec("payload:bytes").unwrap(),
            ],
        };
        let row = json!({"name": "Pavel \"Coder\"", "payload": [1, 2, 3]})
            .as_object()
            .unwrap()
            .clone();

        assert!(Query::parse(r#"name="Pavel \"Coder\"""#)
            .unwrap()
            .matches(&schema, &row)
            .unwrap());
        assert!(Query::parse("payload=[1,2,3]")
            .unwrap()
            .matches(&schema, &row)
            .unwrap());
        assert!(Query::parse("payload!=[9]")
            .unwrap()
            .matches(&schema, &row)
            .unwrap());
        assert!(Query::parse("payload>[1,2,3]")
            .unwrap()
            .matches(&schema, &row)
            .is_err());
    }

    #[test]
    fn test_query_parse_and_match_reject_invalid_inputs() {
        let schema = Schema {
            table_name: "users".to_string(),
            columns: vec![ColumnDef::parse_spec("id:u32").unwrap()],
        };
        let row = json!({"id": 1}).as_object().unwrap().clone();

        for expression in [
            "",
            "=",
            "id",
            "id?",
            "id=",
            "id=1 XOR id=2",
            r#"id="unterminated"#,
        ] {
            assert!(
                Query::parse(expression).is_err(),
                "expected parse failure for {expression:?}"
            );
        }

        assert!(Query::parse("missing=1")
            .unwrap()
            .matches(&schema, &row)
            .is_err());
        assert!(Query::parse("id=1")
            .unwrap()
            .matches(&schema, json!({}).as_object().unwrap())
            .is_err());
    }

    #[test]
    fn test_comparable_value_mismatch_rejects_evaluation() {
        assert!(ComparableValue::Unsigned(1)
            .evaluate(ComparisonOp::Eq, &ComparableValue::String("x".to_string()))
            .is_err());
    }
}
