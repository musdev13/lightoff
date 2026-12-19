use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct AutocompleteResponse {
    pub ok: bool,
    #[serde(default)]
    pub items: Vec<AutocompleteItem>,
}

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct AutocompleteItem {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct SearchResponse {
    pub ok: bool,

    #[serde(rename = "type", default)]
    pub response_type: Option<String>,

    #[serde(default)]
    pub addresses: Vec<Value>,

    pub notification: Option<ApiMessage>,

    #[serde(default)]
    pub tables: Vec<ScheduleTable>,
}

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct ApiMessage {
    pub title: Option<String>,
    pub text: Option<String>,

    #[serde(rename = "type")]
    pub message_type: Option<i64>,
}

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct ScheduleTable {
    #[serde(default)]
    pub header: Vec<String>,

    pub listnum: Option<String>,
    pub message: Option<ApiMessage>,
    pub reserve: Option<Value>,

    #[serde(default)]
    pub rows: Vec<ScheduleRow>,
}

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct ScheduleRow {
    pub date: Option<String>,
    pub label: Option<String>,

    #[serde(rename = "class")]
    pub row_class: Option<String>,

    #[serde(default)]
    pub cells: Vec<ScheduleCell>,
}

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct ScheduleCell {
    pub hour: String,

    #[serde(rename = "class")]
    pub cell_class: Option<String>,

    #[serde(default)]
    pub segments: Vec<ScheduleSegment>,
}

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct ScheduleSegment {
    pub label: Option<String>,
    pub level: Option<i64>,
    pub size: Option<i64>,
    pub start: Option<i64>,

    #[serde(rename = "type")]
    pub segment_type: Option<String>,
}
