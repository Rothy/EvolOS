//! An encrypted connection. It only turns bytes into other bytes, somebody
//! else carries them.

use alloc::{sync::Arc, vec::Vec};
use evolos_protocol::FetchProblem;
use rustls::{
    AlertDescription, CertificateError, ClientConfig, RootCertStore,
    client::UnbufferedClientConnection,
    pki_types::{ServerName, UnixTime},
    time_provider::TimeProvider,
    unbuffered::{ConnectionState, EncodeError, EncryptError, UnbufferedStatus},
    version::TLS13,
};

/// More than the largest record of TLS.
const MOST_INCOMING: usize = 64 << 10;

fn problem(error: rustls::Error) -> FetchProblem {
    use CertificateError as Certificate;
    match error {
        rustls::Error::InvalidCertificate(
            Certificate::Expired
            | Certificate::ExpiredContext { .. }
            | Certificate::NotValidYet
            | Certificate::NotValidYetContext { .. },
        ) => FetchProblem::Date,
        rustls::Error::InvalidCertificate(_)
        | rustls::Error::AlertReceived(AlertDescription::UnrecognisedName) => {
            FetchProblem::Identity
        }
        rustls::Error::FailedToGetRandomBytes => FetchProblem::Random,
        _ => FetchProblem::Broken,
    }
}

/// The date when the settings were made, in seconds since 1970.
#[derive(Debug)]
struct Date(u64);

impl TimeProvider for Date {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(core::time::Duration::from_secs(
            self.0,
        )))
    }
}

pub fn settings(roots: RootCertStore, date: u64) -> Arc<ClientConfig> {
    let provider = Arc::new(rustls_rustcrypto::provider());
    let settings = ClientConfig::builder_with_details(provider, Arc::new(Date(date)))
        .with_protocol_versions(&[&TLS13])
        .expect("the provider knows TLS 1.3")
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(settings)
}

pub struct Tls {
    connection: UnbufferedClientConnection,
    incoming: Vec<u8>,
    outgoing: Vec<u8>,
    /// Waits for the end of the handshake.
    to_encrypt: Vec<u8>,
    received: Vec<u8>,
    has_ended: bool,
}

impl Tls {
    pub fn new(settings: Arc<ClientConfig>, server: &str) -> Result<Self, FetchProblem> {
        let name = ServerName::try_from(server)
            .map_err(|_| FetchProblem::Identity)?
            .to_owned();
        let mut tls = Tls {
            connection: UnbufferedClientConnection::new(settings, name).map_err(problem)?,
            incoming: Vec::new(),
            outgoing: Vec::new(),
            to_encrypt: Vec::new(),
            received: Vec::new(),
            has_ended: false,
        };
        tls.advance()?;
        Ok(tls)
    }

    pub fn write(&mut self, data: &[u8]) -> Result<(), FetchProblem> {
        self.to_encrypt.extend_from_slice(data);
        self.advance()
    }

    /// Takes what came from the server.
    pub fn arrived(&mut self, data: &[u8]) -> Result<(), FetchProblem> {
        for part in data.chunks(MOST_INCOMING / 2) {
            self.incoming.extend_from_slice(part);
            self.advance()?;
            if self.incoming.len() > MOST_INCOMING {
                return Err(FetchProblem::Broken);
            }
        }
        Ok(())
    }

    /// Whether the server has proved who it is and gets what was written.
    pub fn is_ready(&self) -> bool {
        self.to_encrypt.is_empty()
    }

    /// What has to go to the server.
    pub fn take_outgoing(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.outgoing)
    }

    pub fn take_received(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.received)
    }

    /// Whether the server said that nothing more comes. Without this, somebody
    /// on the way may have cut the connection.
    pub fn has_ended(&self) -> bool {
        self.has_ended
    }

    fn advance(&mut self) -> Result<(), FetchProblem> {
        loop {
            let UnbufferedStatus {
                mut discard, state, ..
            } = self.connection.process_tls_records(&mut self.incoming);
            let goes_on = match state.map_err(problem)? {
                ConnectionState::ReadTraffic(mut traffic) => {
                    while let Some(record) = traffic.next_record() {
                        let record = record.map_err(problem)?;
                        discard += record.discard;
                        self.received.extend_from_slice(record.payload);
                    }
                    true
                }
                ConnectionState::EncodeTlsData(mut data) => {
                    grow(&mut self.outgoing, |space| {
                        data.encode(space).map_err(|error| match error {
                            EncodeError::InsufficientSize(size) => Some(size.required_size),
                            EncodeError::AlreadyEncoded => None,
                        })
                    })?;
                    true
                }
                ConnectionState::TransmitTlsData(data) => {
                    data.done();
                    true
                }
                ConnectionState::WriteTraffic(mut traffic) => {
                    if !self.to_encrypt.is_empty() {
                        let data = &self.to_encrypt;
                        grow(&mut self.outgoing, |space| {
                            traffic.encrypt(data, space).map_err(|error| match error {
                                EncryptError::InsufficientSize(size) => Some(size.required_size),
                                EncryptError::EncryptExhausted => None,
                            })
                        })?;
                        self.to_encrypt.clear();
                    }
                    false
                }
                ConnectionState::PeerClosed | ConnectionState::Closed => {
                    self.has_ended = true;
                    false
                }
                ConnectionState::BlockedHandshake => false,
                _ => return Err(FetchProblem::Broken),
            };
            self.incoming.drain(..discard);
            if !goes_on {
                return Ok(());
            }
        }
    }
}

/// Appends what `write` puts into the space. It names the size it needs.
fn grow(
    target: &mut Vec<u8>,
    mut write: impl FnMut(&mut [u8]) -> Result<usize, Option<usize>>,
) -> Result<(), FetchProblem> {
    let start = target.len();
    let mut size = 1024;
    for _ in 0..2 {
        target.resize(start + size, 0);
        match write(&mut target[start..]) {
            Ok(written) => {
                target.truncate(start + written);
                return Ok(());
            }
            Err(Some(needed)) => size = needed,
            Err(None) => break,
        }
    }
    target.truncate(start);
    Err(FetchProblem::Broken)
}
