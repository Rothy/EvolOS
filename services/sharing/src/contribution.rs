//! What everybody will see: an issue with the view in it.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_views::check;
use serde_json::json;

/// GitHub allows more, but nobody reads more.
const MOST_TITLE: usize = 200;

const BEGIN: &str = "<!-- evolos:view:1 -->

Built with EvolOS and shared by the person who signed in.

```json
";
const END: &str = "
```

I may pass this on and share it under the GPL 3 or later, as the \
[Developer Certificate of Origin](https://developercertificate.org) says.";

/// A view that EvolOS can show, ready to be sent.
pub struct Contribution {
    title: String,
    view: String,
}

impl Contribution {
    /// Takes only a view with nothing around it. So no line of it can begin
    /// with the sign that ends the block it stands in: JSON has this sign only
    /// in texts, and a text in JSON has no line breaks.
    pub fn new(view: String) -> Option<Contribution> {
        // Some programs also break lines here, and JSON allows these in texts.
        let breaks = ['\u{85}', '\u{2028}', '\u{2029}'];
        if !view.starts_with('{') || !view.ends_with('}') || view.contains(breaks) {
            return None;
        }
        let title = check(&view).ok()?.title;
        let words: Vec<&str> = title
            .split(|letter: char| letter.is_whitespace() || letter.is_control())
            .filter(|word| !word.is_empty())
            .collect();
        let mut title = format!("View: {}", words.join(" "));
        title.truncate(title.floor_char_boundary(MOST_TITLE));
        Some(Contribution { title, view })
    }

    pub fn issue(&self) -> Vec<u8> {
        let body = [BEGIN, &self.view, END].concat();
        let issue = json!({"title": self.title, "body": body});
        issue.to_string().into_bytes()
    }
}
