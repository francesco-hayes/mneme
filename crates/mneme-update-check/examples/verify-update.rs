//! Checks an update archive the way the app will before installing it (issue
//! 047), for the release workflow: its minisign signature must verify with
//! the public key in `tauri.conf.json`, and the signature must be for the
//! release's version.
//!
//! ```text
//! cargo run -p mneme-update-check --example verify-update -- \
//!     <archive> <archive.sig> <tauri.conf.json> <version>
//! ```

use std::process::ExitCode;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [archive, signature, config, version] = args.as_slice() else {
        eprintln!("usage: verify-update <archive> <archive.sig> <tauri.conf.json> <version>");
        return ExitCode::from(2);
    };
    match verify(archive, signature, config, version) {
        Ok(()) => {
            println!("{archive} is signed with the app's update key, for version {version}.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("error: {why}");
            ExitCode::FAILURE
        }
    }
}

fn verify(archive: &str, signature: &str, config: &str, version: &str) -> Result<(), String> {
    let config: serde_json::Value = serde_json::from_slice(
        &std::fs::read(config).map_err(|e| format!("reading {config}: {e}"))?,
    )
    .map_err(|e| format!("{config} is not JSON: {e}"))?;
    let pubkey = config["plugins"]["updater"]["pubkey"]
        .as_str()
        .ok_or("tauri.conf.json has no plugins.updater.pubkey")?;
    let pubkey = decode(pubkey).map_err(|e| format!("the public key in tauri.conf.json: {e}"))?;
    let pubkey = PublicKey::decode(&pubkey)
        .map_err(|e| format!("the public key in tauri.conf.json: {e}"))?;

    let signature =
        std::fs::read_to_string(signature).map_err(|e| format!("reading {signature}: {e}"))?;
    let signature = decode(signature.trim()).map_err(|e| format!("the signature: {e}"))?;
    let signature = Signature::decode(&signature).map_err(|e| format!("the signature: {e}"))?;

    let bytes = std::fs::read(archive).map_err(|e| format!("reading {archive}: {e}"))?;
    pubkey
        .verify(&bytes, &signature, true)
        .map_err(|e| format!("the signature does not verify with the app's key: {e}"))?;

    // Verified above, so the trusted comment can be read now.
    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"));
    if signed != Some(version) {
        return Err(format!(
            "the signature is for version {}, not {version}",
            signed.unwrap_or("(none)")
        ));
    }
    Ok(())
}

fn decode(text: &str) -> Result<String, String> {
    let bytes = STANDARD.decode(text.trim()).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}
