//! Where web pages may come from.

use alloc::{collections::VecDeque, string::String};
use evolos_protocol::{is_in_site, is_site};

/// The sites that a person agreed to, for the pages that are open.
#[derive(Default)]
pub struct Sites(VecDeque<String>);

impl Sites {
    const MOST: usize = 64;

    pub fn add(&mut self, site: String) {
        if is_site(&site) && !self.0.contains(&site) {
            if self.0.len() == Self::MOST {
                self.0.pop_front();
            }
            self.0.push_back(site);
        }
    }

    pub fn contains(&self, server: &str) -> bool {
        self.0.iter().any(|site| is_in_site(server, site))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_a_person_agreed_to_is_allowed() {
        let mut sites = Sites::default();
        assert!(!sites.contains("example.com"));
        sites.add("example.com".into());
        sites.add("router".into());
        sites.add("192.168.1.1".into());
        assert!(sites.contains("example.com") && sites.contains("img.example.com"));
        for server in ["router", "192.168.1.1", "example.org", "xexample.com"] {
            assert!(!sites.contains(server), "{server}");
        }
        for number in 0..100 {
            sites.add(alloc::format!("s{number}.test"));
        }
        assert_eq!(sites.0.len(), Sites::MOST);
        assert!(!sites.contains("example.com") && sites.contains("s99.test"));
    }
}
