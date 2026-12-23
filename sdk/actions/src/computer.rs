use core::{
    fmt,
    net::{Ipv4Addr, SocketAddrV4},
    str::FromStr,
};

/// A computer in the own network, with the port if somebody named it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteComputer {
    pub ip: Ipv4Addr,
    pub port: Option<u16>,
}

impl FromStr for RemoteComputer {
    type Err = ();

    /// Also understands the address of a server as programs show it, such as
    /// `http://192.168.1.30:11434/v1`.
    fn from_str(text: &str) -> Result<Self, ()> {
        let text = text.trim();
        let text = text.strip_prefix("http://").unwrap_or(text);
        let text = text.split('/').next().unwrap_or(text);
        let (ip, port) = match text.parse::<SocketAddrV4>() {
            Ok(server) => (*server.ip(), Some(server.port())),
            Err(_) => (text.parse().map_err(|_| ())?, None),
        };
        // Conversations never go to the internet without encryption.
        let is_fine = ip.is_private() && port != Some(0);
        is_fine.then_some(RemoteComputer { ip, port }).ok_or(())
    }
}

impl fmt::Display for RemoteComputer {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self.port {
            Some(port) => write!(formatter, "{}:{port}", self.ip),
            None => write!(formatter, "{}", self.ip),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_computers_in_the_own_network_are_understood() {
        for (text, expected) in [
            ("192.168.1.30", "192.168.1.30"),
            ("10.0.0.5:1234", "10.0.0.5:1234"),
            ("http://192.168.1.30:11434/v1", "192.168.1.30:11434"),
            ("http://192.168.1.30/", "192.168.1.30"),
        ] {
            let computer: RemoteComputer = text.parse().unwrap();
            assert_eq!(computer.to_string(), expected);
        }
        for text in [
            "",
            "ollama.com",
            "https://192.168.1.30",
            "203.0.113.7",
            "127.0.0.1:11434",
            "255.255.255.255",
            "192.168.1.30:0",
            "192.168.1.30:99999",
            "192.168.1.300",
        ] {
            assert_eq!(text.parse::<RemoteComputer>(), Err(()), "{text}");
        }
    }
}
