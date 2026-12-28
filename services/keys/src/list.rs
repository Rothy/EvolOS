//! The list that a project in Foundry gives of its models.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use evolos_protocol::Cloud;
use serde::Deserialize;
use serde_json::Value;

use crate::entries::is_claude;

/// Most bytes in a list. A model takes about 400.
pub const MAX_LIST: usize = 256 << 10;

#[derive(Deserialize)]
struct List {
    value: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Deployment {
    name: String,
    model_name: Option<String>,
    model_publisher: Option<String>,
    capabilities: Option<BTreeMap<String, Value>>,
}

impl Deployment {
    fn is_claude(&self) -> bool {
        let has = |text: &Option<String>, fits: fn(&str) -> bool| text.as_deref().is_some_and(fits);
        has(&self.model_name, is_claude)
            || has(&self.model_publisher, |name| {
                name.eq_ignore_ascii_case("anthropic")
            })
    }

    /// Others make pictures or numbers of a text.
    fn can_chat(&self) -> bool {
        let Some(capabilities) = self.capabilities.as_ref().filter(|all| !all.is_empty()) else {
            return true;
        };
        capabilities.iter().any(|(name, value)| {
            let name = name.replace('_', "");
            let is_so = match value {
                Value::Bool(is_so) => *is_so,
                Value::String(text) => text.eq_ignore_ascii_case("true"),
                _ => false,
            };
            is_so && name.eq_ignore_ascii_case("chatcompletion")
        })
    }
}

/// Models that can chat, with the names under which they are asked. `None` if
/// this is no such list.
pub fn models(answer: &[u8]) -> Option<Vec<(Cloud, String)>> {
    let list: List = serde_json::from_slice(answer).ok()?;
    let mut models = Vec::new();
    for deployment in list.value {
        let Ok(deployment) = serde_json::from_value::<Deployment>(deployment) else {
            continue;
        };
        if deployment.is_claude() {
            models.push((Cloud::Claude, deployment.name));
        } else if deployment.can_chat() {
            models.push((Cloud::Foundry, deployment.name));
        }
    }
    Some(models)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// As in the documentation of Microsoft, with models of several companies.
    pub const ANSWER: &str = r#"{"value":[
        {"name":"gpt-5-mini","type":"ModelDeployment","modelName":"gpt-5-mini","modelVersion":"1",
         "modelPublisher":"openai","capabilities":{"chat_completion":"true"},
         "sku":{"name":"GlobalStandard","capacity":50},"connectionName":null},
        {"name":"my-opus","type":"ModelDeployment","modelName":"claude-opus-5-6","modelVersion":"1",
         "modelPublisher":"Anthropic","capabilities":{"messages":"true"}},
        {"name":"numbers","type":"ModelDeployment","modelName":"text-embedding-3-large",
         "modelPublisher":"openai","capabilities":{"embeddings":"true","chat_completion":"false"}}
    ],"nextLink":null}"#;

    #[test]
    fn models_that_chat_are_found() {
        let expected = [
            (Cloud::Foundry, "gpt-5-mini".into()),
            (Cloud::Claude, "my-opus".into()),
        ];
        assert_eq!(models(ANSWER.as_bytes()).unwrap(), expected);
        assert_eq!(models(br#"{"value":[]}"#), Some(Vec::new()));
    }

    #[test]
    fn a_strange_model_does_not_hide_the_others() {
        let answer = r#"{"value":[1, {}, {"name":2}, {"name":"a"},
            {"name":"b","capabilities":null,"modelPublisher":null},
            {"name":"c","capabilities":{"chatCompletion":true}},
            {"name":"d","capabilities":{"chat_completion":1}},
            {"name":"e","modelName":"Claude-x"}]}"#;
        let names = models(answer.as_bytes()).unwrap().into_iter();
        let names: Vec<String> = names.map(|(_, name)| name).collect();
        assert_eq!(names, ["a", "b", "c", "e"]);
        for other in [
            "",
            "<html>",
            "[]",
            "{}",
            r#"{"value":1}"#,
            r#"{"error":{}}"#,
        ] {
            assert_eq!(models(other.as_bytes()), None, "{other}");
        }
    }
}
