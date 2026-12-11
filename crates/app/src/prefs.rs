use serde_json::Value;

pub trait PrefsStore: Send + Sync {
    fn get(&self, user: i64) -> Result<Value, String>;
    fn set(&self, user: i64, key: &str, value: Value) -> Result<(), String>;
}
