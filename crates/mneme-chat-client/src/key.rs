//! The notes server's API key: bound to one host, kept in the Keychain,
//! never printed.

use std::fmt;

use crate::error::ChatError;
use crate::host::ServerUrl;

/// What a key is replaced with in any text that leaves this crate.
const REDACTED: &str = "[key removed]";

/// The Keychain item's service name; the account is the server's host.
/// Keychain Access lists the item under this name.
pub const KEYCHAIN_SERVICE: &str = "Mneme notes server";

/// An API key and the one host it may be sent to.
///
/// Requests refuse to send it anywhere else ([`ChatError::KeyForOtherHost`]).
/// `Debug` shows the host only, and there is no `Display` and no
/// serialization, so the key cannot end up in `settings.json` or a log by
/// accident.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey {
    host: String,
    secret: String,
}

impl ApiKey {
    /// A key for `server`'s host. Surrounding whitespace is removed.
    ///
    /// Fails with [`ChatError::InvalidKey`] if the key is empty or has
    /// anything other than printable ASCII without spaces, which a header
    /// cannot carry.
    pub fn new(server: &ServerUrl, secret: &str) -> Result<ApiKey, ChatError> {
        let secret = secret.trim();
        if secret.is_empty() || !secret.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(ChatError::InvalidKey);
        }
        Ok(ApiKey {
            host: server.host().to_owned(),
            secret: secret.to_owned(),
        })
    }

    /// The host this key is sent to.
    pub fn host(&self) -> &str {
        &self.host
    }

    pub(crate) fn secret(&self) -> &str {
        &self.secret
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiKey")
            .field("host", &self.host)
            .field("secret", &REDACTED)
            .finish()
    }
}

/// `text` with every occurrence of `secret` replaced.
///
/// Server messages are shortened to a few hundred characters (ending in
/// `…`) before they get here, so a server that echoes the key can have it
/// cut in two. The start of the key just before that `…` is replaced as
/// well.
pub(crate) fn redact(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_owned();
    }
    let text = text.replace(secret, REDACTED);
    let Some(before) = text.strip_suffix('…') else {
        return text;
    };
    // Shorter pieces could match ordinary words and give nothing away.
    const SHORTEST: usize = 4;
    for len in (SHORTEST..secret.len()).rev() {
        if !secret.is_char_boundary(len) {
            continue;
        }
        if let Some(kept) = before.strip_suffix(&secret[..len]) {
            return format!("{kept}{REDACTED}…");
        }
    }
    text
}

/// Where keys are kept, one per host. [`Keychain`] in the app; a map in
/// tests.
pub trait KeyStore {
    /// The key saved for `host`, if any.
    fn read(&self, host: &str) -> Result<Option<String>, ChatError>;
    /// Saves or replaces the key for `host`.
    fn write(&self, host: &str, secret: &str) -> Result<(), ChatError>;
    /// Removes the key for `host`. Succeeds if there was none.
    fn delete(&self, host: &str) -> Result<(), ChatError>;
}

/// Saves `secret` as the key for `base_url`'s host. A blank `secret` deletes
/// the saved key instead, so clearing the field in Settings clears it.
pub fn save_key(store: &dyn KeyStore, base_url: &str, secret: &str) -> Result<(), ChatError> {
    let url = ServerUrl::parse(base_url)?;
    if secret.trim().is_empty() {
        return store.delete(url.host());
    }
    let key = ApiKey::new(&url, secret)?;
    store
        .write(key.host(), key.secret())
        .map_err(|e| e.redact(key.secret()))
}

/// The key saved for `base_url`'s host, bound to that host.
pub fn load_key(store: &dyn KeyStore, base_url: &str) -> Result<Option<ApiKey>, ChatError> {
    let url = ServerUrl::parse(base_url)?;
    match store.read(url.host())? {
        // A stored value that cannot be sent is treated as no key rather
        // than an error that would have to describe it.
        Some(secret) => Ok(ApiKey::new(&url, &secret).ok()),
        None => Ok(None),
    }
}

/// Deletes the key saved for `base_url`'s host, if any.
pub fn delete_key(store: &dyn KeyStore, base_url: &str) -> Result<(), ChatError> {
    let url = ServerUrl::parse(base_url)?;
    store.delete(url.host())
}

/// The macOS Keychain: one generic password item per host, service
/// [`KEYCHAIN_SERVICE`], account the host.
#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Keychain;

#[cfg(target_os = "macos")]
mod keychain {
    use security_framework::base::Error as SecError;
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };

    use super::{KEYCHAIN_SERVICE, KeyStore, Keychain};
    use crate::error::ChatError;
    use crate::host::normalize_host;

    /// `errSecItemNotFound` from `Security/SecBase.h`.
    const ITEM_NOT_FOUND: i32 = -25300;

    fn keychain_error(error: SecError) -> ChatError {
        ChatError::Keychain {
            message: error
                .message()
                .unwrap_or_else(|| format!("error {}", error.code())),
        }
    }

    impl KeyStore for Keychain {
        fn read(&self, host: &str) -> Result<Option<String>, ChatError> {
            match get_generic_password(KEYCHAIN_SERVICE, &normalize_host(host)) {
                Ok(bytes) => String::from_utf8(bytes)
                    .map(Some)
                    .map_err(|_| ChatError::Keychain {
                        message: "the saved key is not text".to_owned(),
                    }),
                Err(error) if error.code() == ITEM_NOT_FOUND => Ok(None),
                Err(error) => Err(keychain_error(error)),
            }
        }

        fn write(&self, host: &str, secret: &str) -> Result<(), ChatError> {
            set_generic_password(KEYCHAIN_SERVICE, &normalize_host(host), secret.as_bytes())
                .map_err(keychain_error)
        }

        fn delete(&self, host: &str) -> Result<(), ChatError> {
            match delete_generic_password(KEYCHAIN_SERVICE, &normalize_host(host)) {
                Ok(()) => Ok(()),
                Err(error) if error.code() == ITEM_NOT_FOUND => Ok(()),
                Err(error) => Err(keychain_error(error)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    #[derive(Default)]
    struct FakeStore {
        items: RefCell<HashMap<String, String>>,
        fail_writes: bool,
    }

    impl KeyStore for FakeStore {
        fn read(&self, host: &str) -> Result<Option<String>, ChatError> {
            Ok(self.items.borrow().get(host).cloned())
        }
        fn write(&self, host: &str, secret: &str) -> Result<(), ChatError> {
            if self.fail_writes {
                // A store whose error repeats the value it was given.
                return Err(ChatError::Keychain {
                    message: format!("could not save {secret} for {host}"),
                });
            }
            self.items
                .borrow_mut()
                .insert(host.to_owned(), secret.to_owned());
            Ok(())
        }
        fn delete(&self, host: &str) -> Result<(), ChatError> {
            self.items.borrow_mut().remove(host);
            Ok(())
        }
    }

    const SECRET: &str = "sk-test-0123456789abcdef";

    #[test]
    fn keys_are_keyed_by_host() {
        let store = FakeStore::default();
        save_key(
            &store,
            "https://API.example.com/v1",
            &format!("  {SECRET}\n"),
        )
        .unwrap();
        assert_eq!(
            store
                .items
                .borrow()
                .get("api.example.com")
                .map(String::as_str),
            Some(SECRET)
        );

        // Same host, other port or path: same key.
        let key = load_key(&store, "https://api.example.com:8443/other")
            .unwrap()
            .unwrap();
        assert_eq!(key.host(), "api.example.com");
        assert_eq!(key.secret(), SECRET);

        // Another host gets nothing, however similar.
        for other in [
            "https://api.example.com.evil.test",
            "https://example.com",
            "http://localhost:1234",
        ] {
            assert_eq!(load_key(&store, other).unwrap(), None, "{other}");
        }
    }

    #[test]
    fn blank_key_clears_and_delete_is_idempotent() {
        let store = FakeStore::default();
        save_key(&store, "http://localhost:1234", SECRET).unwrap();
        save_key(&store, "http://localhost:1234", "   ").unwrap();
        assert!(store.items.borrow().is_empty());
        save_key(&store, "http://localhost:1234", SECRET).unwrap();
        delete_key(&store, "http://localhost:9999").unwrap();
        assert!(store.items.borrow().is_empty());
        delete_key(&store, "http://localhost:1234").unwrap();
    }

    #[test]
    fn keys_for_refused_urls_are_not_saved() {
        let store = FakeStore::default();
        assert!(matches!(
            save_key(&store, "http://api.example.com", SECRET),
            Err(ChatError::InsecureUrl { .. })
        ));
        assert!(store.items.borrow().is_empty());
    }

    #[test]
    fn keys_a_header_cannot_carry_are_refused_without_repeating_them() {
        let store = FakeStore::default();
        for bad in ["sk test", "sk-\u{e9}t\u{e9}", "sk-a\r\nX-Evil: 1"] {
            let error = save_key(&store, "http://localhost:1234", bad).unwrap_err();
            assert_eq!(error, ChatError::InvalidKey);
            assert!(!error.to_string().contains("sk"));
        }
        assert!(store.items.borrow().is_empty());
    }

    #[test]
    fn key_never_in_debug_or_store_errors() {
        let url = ServerUrl::parse("https://api.example.com").unwrap();
        let key = ApiKey::new(&url, SECRET).unwrap();
        let debug = format!("{key:?} {:?}", Some(&key));
        assert!(!debug.contains(SECRET), "{debug}");
        assert!(debug.contains("api.example.com"));

        let store = FakeStore {
            fail_writes: true,
            ..FakeStore::default()
        };
        let error = save_key(&store, "https://api.example.com", SECRET).unwrap_err();
        assert!(!error.to_string().contains(SECRET), "{error}");
        assert!(!format!("{error:?}").contains(SECRET), "{error:?}");
    }

    #[test]
    fn redaction_replaces_every_occurrence() {
        let text = format!("bad key {SECRET}; Bearer {SECRET}.");
        let clean = redact(&text, SECRET);
        assert!(!clean.contains(SECRET));
        assert_eq!(clean, "bad key [key removed]; Bearer [key removed].");
        assert_eq!(redact("nothing here", ""), "nothing here");
    }

    /// Writes, reads and deletes a real Keychain item. Ignored: it touches the
    /// login keychain, and macOS may ask for permission. Run with
    /// `cargo test -p mneme-chat-client -- --ignored real_keychain`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "touches the real login keychain"]
    fn real_keychain_round_trip() {
        let base = "https://mneme-keychain-test.invalid";
        let store = Keychain;
        delete_key(&store, base).unwrap();
        assert_eq!(load_key(&store, base).unwrap(), None);
        save_key(&store, base, SECRET).unwrap();
        assert_eq!(load_key(&store, base).unwrap().unwrap().secret(), SECRET);
        save_key(&store, base, "sk-replaced").unwrap();
        assert_eq!(
            load_key(&store, base).unwrap().unwrap().secret(),
            "sk-replaced"
        );
        delete_key(&store, base).unwrap();
        assert_eq!(load_key(&store, base).unwrap(), None);
    }
}
