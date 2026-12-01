// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::fmt::Write as _;

use jiff::ZonedDateTime;
use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::{Event, Level};

use super::FileSinkConfig;
use crate::log_format::LogFormat;

/// One owned event, captured before the tracing callback returns.
pub(super) struct LogRecord {
    pub timestamp: ZonedDateTime,
    pub level: Level,
    pub target: String,
    pub module: &'static str,
    pub message: String,
    pub fields: BTreeMap<String, String>,
    pub span: Option<SpanDetails>,
    pub summary: bool,
}

/// The innermost span name and its already-redacted field values.
#[derive(Debug, Clone, Default)]
pub(super) struct SpanDetails {
    pub name: String,
    pub fields: BTreeMap<String, String>,
}

impl SpanDetails {
    pub fn apply(&mut self, fields: &FieldVisitor) {
        for (key, value) in &fields.fields {
            self.fields.insert(key.clone(), value.clone());
        }
    }
}

impl SpanDetails {
    pub fn from_attributes(attributes: &tracing::span::Attributes<'_>) -> Self {
        let mut visitor = FieldVisitor::default();
        attributes.record(&mut visitor);
        Self {
            name: attributes.metadata().name().to_owned(),
            fields: visitor.fields,
        }
    }
}

#[derive(Default)]
pub(super) struct FieldVisitor {
    pub message: Option<String>,
    pub fields: BTreeMap<String, String>,
}

impl FieldVisitor {
    pub fn insert(&mut self, field: &Field, value: String) {
        if field.name() == "message" {
            self.message = Some(value);
        } else {
            self.fields.insert(field.name().to_owned(), value);
        }
    }
}

impl Visit for FieldVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, value.to_owned());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert(field, value.to_string());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, value.to_string());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, value.to_string());
    }

    fn record_i128(&mut self, field: &Field, value: i128) {
        self.insert(field, value.to_string());
    }

    fn record_u128(&mut self, field: &Field, value: u128) {
        self.insert(field, value.to_string());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, value.to_string());
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.insert(field, value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.insert(field, format!("{value:?}"));
    }
}

pub(super) fn collect_event(event: &Event<'_>) -> FieldVisitor {
    let mut visitor = FieldVisitor::default();
    event.record(&mut visitor);
    visitor
}

pub(super) fn level_name(level: Level) -> &'static str {
    match level {
        Level::ERROR => "ERROR",
        Level::WARN => "WARN",
        Level::INFO => "INFO",
        Level::DEBUG => "DEBUG",
        Level::TRACE => "TRACE",
    }
}

pub(super) fn timestamp(record: &LogRecord) -> String {
    record
        .timestamp
        .strftime("%Y-%m-%dT%H:%M:%S%.3f%:z")
        .to_string()
}

/// Renders one deterministic, ANSI-free text line.
pub(super) fn text_line(record: &LogRecord, process: &str) -> String {
    let mut line = format!(
        "{} {} [{}] {} {}: {}",
        timestamp(record),
        level_name(record.level),
        record.target,
        record.module,
        process,
        escape_text(&record.message)
    );
    for (key, value) in &record.fields {
        let _ = write!(line, " {}={}", escape_text(key), escape_text(value));
    }
    if let Some(span) = &record.span {
        let _ = write!(line, " span={}", escape_text(&span.name));
        append_text_trace_fields(&mut line, span);
        append_text_span_fields(&mut line, span);
    }
    line.push('\n');
    line
}

/// Renders one JSON object with a stable key set.
pub(super) fn json_line(record: &LogRecord, config: &FileSinkConfig, pid: u32) -> String {
    let spans = record.span.as_ref().map(|span| {
        let fields = span
            .fields
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect();
        let mut object = Map::new();
        object.insert("name".to_owned(), Value::String(span.name.clone()));
        object.insert("fields".to_owned(), Value::Object(fields));
        Value::Object(object)
    });
    let mut object = Map::new();
    object.insert("timestamp".to_owned(), Value::String(timestamp(record)));
    object.insert(
        "level".to_owned(),
        Value::String(level_name(record.level).to_owned()),
    );
    object.insert("target".to_owned(), Value::String(record.target.clone()));
    object.insert("module".to_owned(), Value::String(record.module.to_owned()));
    object.insert("process".to_owned(), Value::String(config.process.prefix()));
    object.insert("pid".to_owned(), Value::Number(pid.into()));
    object.insert("message".to_owned(), Value::String(record.message.clone()));
    object.insert(
        "fields".to_owned(),
        Value::Object(
            record
                .fields
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
        ),
    );
    if let Some(span) = spans {
        object.insert("span".to_owned(), span);
    }
    if let Some(span) = &record.span {
        insert_json_trace_fields(&mut object, span);
    }
    let mut line = serde_json::to_string(&Value::Object(object))
        .unwrap_or_else(|_| "{\"error\":\"log record could not be encoded\"}".to_owned());
    line.push('\n');
    line
}

pub(super) fn render(record: &LogRecord, config: &FileSinkConfig, pid: u32) -> String {
    match config.format {
        LogFormat::Text => text_line(record, &config.process.prefix()),
        LogFormat::Json => json_line(record, config, pid),
    }
}

fn escape_text(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            control
                if control.is_control()
                    || matches!(control, '\u{0085}' | '\u{2028}' | '\u{2029}') =>
            {
                let _ = write!(escaped, "\\u{{{:04X}}}", control as u32);
            }
            other => escaped.push(other),
        }
    }
    escaped
}

fn append_text_trace_fields(line: &mut String, span: &SpanDetails) {
    for key in ["trace_id", "span_id", "parent_span_id"] {
        if let Some(value) = span.fields.get(key) {
            let _ = write!(line, " {key}={}", escape_text(value));
        }
    }
}

fn append_text_span_fields(line: &mut String, span: &SpanDetails) {
    for (key, value) in &span.fields {
        if ["trace_id", "span_id", "parent_span_id"].contains(&key.as_str()) {
            continue;
        }
        let _ = write!(line, " span.{key}={}", escape_text(value));
    }
}

fn insert_json_trace_fields(object: &mut Map<String, Value>, span: &SpanDetails) {
    for key in ["trace_id", "span_id", "parent_span_id"] {
        if let Some(value) = span.fields.get(key) {
            object.insert(key.to_owned(), Value::String(value.clone()));
        }
    }
}
